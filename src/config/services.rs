use laravel::config::Section;
use reqwest::Url;

use crate::services::crypto_vault::CryptoVault;

pub const DEFAULT_TRUSTED_PROXIES: [&str; 3] = ["127.0.0.0/8", "::1/128", "172.16.0.0/12"];
pub const MIN_PRODUCTION_SECRET_LEN: usize = 16;
const MAINNET_BINANCE_HOSTS: [&str; 2] = ["fapi.binance.com", "api.binance.com"];

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

#[derive(Debug, Clone, Section)]
pub struct Proxy {
    #[env("TRUSTED_PROXIES")]
    pub trusted_proxies: Option<String>,
}

#[derive(Debug, Clone, Section)]
pub struct Vault {
    #[env("VAULT_MASTER_KEY")]
    pub master_key: Option<String>,
    #[env("VAULT_PREVIOUS_MASTER_KEY")]
    pub previous_master_key: Option<String>,
    #[env("VAULT_PBKDF2_ITERATIONS", default = 600_000)]
    pub pbkdf2_iterations: u32,
}

#[derive(Debug, Clone, Section)]
pub struct Telegram {
    #[env("TELEGRAM_WEBHOOK_SECRET")]
    pub webhook_secret: Option<String>,
    #[env("TELEGRAM_BOT_TOKEN")]
    pub bot_token: Option<String>,
    #[env("TELEGRAM_BOT_USERNAME")]
    pub bot_username: Option<String>,
    #[env("TELEGRAM_API_BASE_URL")]
    pub api_base_url: Option<String>,
}

#[derive(Debug, Clone, Section)]
pub struct Binance {
    #[env("BINANCE_FAPI_URL")]
    pub fapi_url: Option<String>,
    #[env("BINANCE_SAPI_URL")]
    pub sapi_url: Option<String>,
    #[env("BINANCE_TESTNET_FAPI_URL")]
    pub testnet_fapi_url: Option<String>,
    #[env("BINANCE_WS_URL")]
    pub ws_url: Option<String>,
    #[env("BINANCE_TESTNET_WS_URL")]
    pub testnet_ws_url: Option<String>,
    #[env("EXCHANGE_CONNECTOR_DRIVER")]
    pub connector_driver: Option<String>,
    #[env("MAX_STREAMING_INSTRUMENTS")]
    pub max_streaming_instruments: Option<i64>,
}

#[derive(Debug, Clone, Section)]
pub struct Internal {
    #[env("INTERNAL_API_TOKEN")]
    pub api_token: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ProductionConfigInput<'a> {
    pub app_env: &'a str,
    pub app_debug: bool,
    pub session_secure_cookie: Option<bool>,
    pub session_encrypt: bool,
    pub connector_driver: Option<&'a str>,
    pub vault_master_key: Option<&'a str>,
    pub vault_previous_master_key: Option<&'a str>,
    pub telegram_webhook_secret: Option<&'a str>,
    pub internal_api_token: Option<&'a str>,
    pub binance_fapi_url: Option<&'a str>,
    pub binance_sapi_url: Option<&'a str>,
    pub binance_testnet_fapi_url: Option<&'a str>,
}

#[must_use]
pub fn parse_trusted_proxies(raw: Option<&str>) -> Vec<String> {
    let parsed: Vec<String> = raw
        .into_iter()
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(ToOwned::to_owned)
        .collect();

    if parsed.is_empty() {
        DEFAULT_TRUSTED_PROXIES.iter().map(|cidr| (*cidr).to_owned()).collect()
    } else {
        parsed
    }
}

pub fn validate_production_config(input: &ProductionConfigInput<'_>) -> laravel::Result<()> {
    if !input.app_env.trim().eq_ignore_ascii_case("production") {
        return Ok(());
    }

    if input.app_debug {
        return Err(laravel::Error::msg(
            "Startup aborted: APP_DEBUG=true is forbidden when APP_ENV=production.",
        ));
    }

    if input.session_secure_cookie != Some(true) {
        return Err(laravel::Error::msg(
            "Startup aborted: SESSION_SECURE_COOKIE=true is required when APP_ENV=production.",
        ));
    }

    if !input.session_encrypt {
        return Err(laravel::Error::msg(
            "Startup aborted: SESSION_ENCRYPT=true is required when APP_ENV=production.",
        ));
    }

    if input
        .connector_driver
        .map(str::trim)
        .is_some_and(|driver| driver.eq_ignore_ascii_case("mock"))
    {
        return Err(laravel::Error::msg(
            "Startup aborted: EXCHANGE_CONNECTOR_DRIVER=mock is forbidden when APP_ENV=production.",
        ));
    }

    let Some(master_key) = non_empty(input.vault_master_key) else {
        return Err(laravel::Error::msg(
            "Startup aborted: VAULT_MASTER_KEY must be configured when APP_ENV=production.",
        ));
    };
    CryptoVault::validate_raw_key(master_key).map_err(|err| {
        laravel::Error::msg(format!(
            "Startup aborted: invalid VAULT_MASTER_KEY when APP_ENV=production: {err}"
        ))
    })?;

    if let Some(prev_key) = non_empty(input.vault_previous_master_key) {
        CryptoVault::validate_raw_key(prev_key).map_err(|err| {
            laravel::Error::msg(format!(
                "Startup aborted: invalid VAULT_PREVIOUS_MASTER_KEY when APP_ENV=production: {err}"
            ))
        })?;
    }

    validate_min_secret("TELEGRAM_WEBHOOK_SECRET", input.telegram_webhook_secret)?;
    validate_min_secret("INTERNAL_API_TOKEN", input.internal_api_token)?;

    validate_https_url("BINANCE_FAPI_URL", input.binance_fapi_url)?;
    validate_https_url("BINANCE_SAPI_URL", input.binance_sapi_url)?;
    validate_testnet_fapi_url(input.binance_testnet_fapi_url)?;

    Ok(())
}

pub fn validate_runtime_config(config: &laravel::config::Config) -> laravel::Result<()> {
    let binance = config.section::<Binance>();
    let vault = config.section::<Vault>();
    let telegram = config.section::<Telegram>();
    let internal = config.section::<Internal>();

    let input = ProductionConfigInput {
        app_env: config.app.env.as_str(),
        app_debug: config.app.debug,
        session_secure_cookie: config.session.secure,
        session_encrypt: config.session.encrypt,
        connector_driver: binance.connector_driver.as_deref(),
        vault_master_key: vault.master_key.as_deref(),
        vault_previous_master_key: vault.previous_master_key.as_deref(),
        telegram_webhook_secret: telegram.webhook_secret.as_deref(),
        internal_api_token: internal.api_token.as_deref(),
        binance_fapi_url: binance.fapi_url.as_deref(),
        binance_sapi_url: binance.sapi_url.as_deref(),
        binance_testnet_fapi_url: binance.testnet_fapi_url.as_deref(),
    };

    validate_production_config(&input)?;

    if config.app.env.as_str().trim().eq_ignore_ascii_case("production") {
        CryptoVault::from_env().map_err(|err| {
            laravel::Error::msg(format!(
                "Startup aborted: CryptoVault initialization failed in production: {err}"
            ))
        })?;
    }

    Ok(())
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

fn validate_min_secret(name: &str, value: Option<&str>) -> laravel::Result<()> {
    let Some(secret) = non_empty(value) else {
        return Err(laravel::Error::msg(format!(
            "Startup aborted: {name} must be configured when APP_ENV=production."
        )));
    };
    if secret.len() < MIN_PRODUCTION_SECRET_LEN {
        return Err(laravel::Error::msg(format!(
            "Startup aborted: {name} must be at least {MIN_PRODUCTION_SECRET_LEN} characters when APP_ENV=production."
        )));
    }
    Ok(())
}

fn validate_https_url(name: &str, value: Option<&str>) -> laravel::Result<Option<Url>> {
    let Some(raw) = non_empty(value) else {
        return Ok(None);
    };
    let parsed = Url::parse(raw).map_err(|err| {
        laravel::Error::msg(format!(
            "Startup aborted: {name} is not a valid URL when APP_ENV=production: {err}"
        ))
    })?;
    if parsed.scheme() != "https" {
        return Err(laravel::Error::msg(format!(
            "Startup aborted: {name} must use https:// when APP_ENV=production."
        )));
    }
    Ok(Some(parsed))
}

fn validate_testnet_fapi_url(value: Option<&str>) -> laravel::Result<()> {
    let Some(parsed) = validate_https_url("BINANCE_TESTNET_FAPI_URL", value)? else {
        return Ok(());
    };
    if let Some(host) = parsed.host_str()
        && MAINNET_BINANCE_HOSTS
            .iter()
            .any(|mainnet| host.eq_ignore_ascii_case(mainnet))
    {
        return Err(laravel::Error::msg(
            "Startup aborted: BINANCE_TESTNET_FAPI_URL must not point to a mainnet Binance host.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as BASE64;

    use super::{ProductionConfigInput, parse_trusted_proxies, validate_production_config};

    const VALID_HEX_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn valid_prod_input<'a>() -> ProductionConfigInput<'a> {
        ProductionConfigInput {
            app_env: "production",
            app_debug: false,
            session_secure_cookie: Some(true),
            session_encrypt: true,
            connector_driver: Some("binance"),
            vault_master_key: Some(VALID_HEX_KEY),
            vault_previous_master_key: None,
            telegram_webhook_secret: Some("super-secret-webhook-token-1234"),
            internal_api_token: Some("super-secret-internal-token-1234"),
            binance_fapi_url: Some("https://fapi.binance.com"),
            binance_sapi_url: Some("https://api.binance.com"),
            binance_testnet_fapi_url: Some("https://testnet.binancefuture.com"),
        }
    }

    #[test]
    fn non_production_environments_skip_production_guards() {
        let mut input = valid_prod_input();
        input.app_env = "local";
        input.app_debug = true;
        input.session_secure_cookie = None;
        input.session_encrypt = false;
        input.connector_driver = Some("mock");
        input.vault_master_key = None;
        input.telegram_webhook_secret = None;
        input.internal_api_token = None;
        input.binance_fapi_url = Some("http://127.0.0.1:9999");
        assert!(validate_production_config(&input).is_ok());

        input.app_env = "testing";
        assert!(validate_production_config(&input).is_ok());
    }

    #[test]
    fn production_accepts_valid_hex_and_base64_vault_keys() {
        let input = valid_prod_input();
        assert!(validate_production_config(&input).is_ok());

        let base64_key = format!("base64:{}", BASE64.encode([7u8; 32]));
        let mut b64_input = valid_prod_input();
        b64_input.vault_master_key = Some(&base64_key);
        assert!(validate_production_config(&b64_input).is_ok());
    }

    #[test]
    fn production_rejects_short_vault_keys_debug_cookies_and_secrets() {
        let mut input = valid_prod_input();
        input.vault_master_key = Some("too-short-key");
        assert!(validate_production_config(&input).is_err());

        let short_b64 = format!("base64:{}", BASE64.encode([7u8; 16]));
        let mut input = valid_prod_input();
        input.vault_master_key = Some(&short_b64);
        assert!(validate_production_config(&input).is_err());

        let mut input = valid_prod_input();
        input.app_debug = true;
        assert!(validate_production_config(&input).is_err());

        let mut input = valid_prod_input();
        input.session_secure_cookie = None;
        assert!(validate_production_config(&input).is_err());

        let mut input = valid_prod_input();
        input.session_secure_cookie = Some(false);
        assert!(validate_production_config(&input).is_err());

        let mut input = valid_prod_input();
        input.session_encrypt = false;
        assert!(validate_production_config(&input).is_err());

        let mut input = valid_prod_input();
        input.telegram_webhook_secret = Some("short-secret");
        assert!(validate_production_config(&input).is_err());

        let mut input = valid_prod_input();
        input.internal_api_token = Some("short-token");
        assert!(validate_production_config(&input).is_err());

        let mut input = valid_prod_input();
        input.connector_driver = Some("mock");
        assert!(validate_production_config(&input).is_err());
    }

    #[test]
    fn production_enforces_https_binance_urls_and_rejects_mainnet_in_testnet() {
        let mut input = valid_prod_input();
        input.binance_fapi_url = Some("http://fapi.binance.com");
        assert!(validate_production_config(&input).is_err());

        let mut input = valid_prod_input();
        input.binance_sapi_url = Some("http://api.binance.com");
        assert!(validate_production_config(&input).is_err());

        let mut input = valid_prod_input();
        input.binance_testnet_fapi_url = Some("http://testnet.binancefuture.com");
        assert!(validate_production_config(&input).is_err());

        let mut input = valid_prod_input();
        input.binance_testnet_fapi_url = Some("https://fapi.binance.com");
        assert!(validate_production_config(&input).is_err());

        let mut input = valid_prod_input();
        input.binance_testnet_fapi_url = Some("https://api.binance.com");
        assert!(validate_production_config(&input).is_err());
    }

    #[test]
    fn parse_trusted_proxies_defaults_without_broad_lan_and_honors_csv_override() {
        let default_proxies = parse_trusted_proxies(None);
        assert_eq!(default_proxies, vec!["127.0.0.0/8", "::1/128", "172.16.0.0/12"]);
        assert!(!default_proxies.iter().any(|cidr| cidr == "10.0.0.0/8"));
        assert!(!default_proxies.iter().any(|cidr| cidr == "192.168.0.0/16"));

        let custom = parse_trusted_proxies(Some(" 127.0.0.1/32, ::1/128 , 172.22.0.0/16 "));
        assert_eq!(custom, vec!["127.0.0.1/32", "::1/128", "172.22.0.0/16"]);
    }
}
