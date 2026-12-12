use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

#[derive(Debug, Clone, Section)]
pub struct Vault {
    #[env("VAULT_MASTER_KEY")]
    pub master_key: Option<String>,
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
}

#[derive(Debug, Clone, Section)]
pub struct Internal {
    #[env("INTERNAL_API_TOKEN")]
    pub api_token: Option<String>,
}

pub fn validate_production_config(
    app_env: &str,
    connector_driver: Option<&str>,
    vault_master_key: Option<&str>,
) -> laravel::Result<()> {
    if !app_env.trim().eq_ignore_ascii_case("production") {
        return Ok(());
    }

    if connector_driver
        .map(str::trim)
        .is_some_and(|driver| driver.eq_ignore_ascii_case("mock"))
    {
        return Err(laravel::Error::msg(
            "Startup aborted: EXCHANGE_CONNECTOR_DRIVER=mock is forbidden when APP_ENV=production.",
        ));
    }

    if vault_master_key.map(str::trim).filter(|key| !key.is_empty()).is_none() {
        return Err(laravel::Error::msg(
            "Startup aborted: VAULT_MASTER_KEY must be configured when APP_ENV=production.",
        ));
    }

    Ok(())
}

pub fn validate_runtime_config(config: &laravel::config::Config) -> laravel::Result<()> {
    let binance = config.section::<Binance>();
    let vault = config.section::<Vault>();

    validate_production_config(
        config.app.env.as_str(),
        binance.connector_driver.as_deref(),
        vault.master_key.as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::validate_production_config;

    #[test]
    fn non_production_environments_allow_mock_driver_and_empty_vault_key() {
        assert!(validate_production_config("local", Some("mock"), None).is_ok());
        assert!(validate_production_config("testing", Some("mock"), Some("")).is_ok());
        assert!(validate_production_config("staging", Some("binance"), Some("secret")).is_ok());
    }

    #[test]
    fn production_rejects_mock_driver_and_missing_vault_master_key() {
        assert!(validate_production_config("production", Some("mock"), Some("valid-key")).is_err());
        assert!(validate_production_config("PRODUCTION", Some("MOCK"), Some("valid-key")).is_err());
        assert!(validate_production_config("Production", Some("binance"), None).is_err());
        assert!(validate_production_config("production", Some("binance"), Some("   ")).is_err());
        assert!(validate_production_config("production", Some("binance"), Some("valid-key")).is_ok());
        assert!(validate_production_config("Production", None, Some("valid-key")).is_ok());
    }
}
