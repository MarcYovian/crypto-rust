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
