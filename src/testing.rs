use laravel::Application;
use laravel::foundation::ApplicationBuilder;

pub const TEST_TELEGRAM_WEBHOOK_SECRET: &str = "crypto-rust-test-telegram-webhook-secret";
pub const TEST_INTERNAL_API_TOKEN: &str = "crypto-rust-test-internal-api-token";
pub const TEST_VAULT_MASTER_KEY: &str = "crypto-rust-test-vault-master-key-v2-32bytes";

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BINANCE_FAPI_URL", ""),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("INTERNAL_API_TOKEN", TEST_INTERNAL_API_TOKEN),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("TELEGRAM_BOT_TOKEN", ""),
            ("TELEGRAM_WEBHOOK_SECRET", TEST_TELEGRAM_WEBHOOK_SECRET),
            ("VAULT_MASTER_KEY", TEST_VAULT_MASTER_KEY),
            ("VAULT_PBKDF2_ITERATIONS", "600000"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .refresh_database()
}
