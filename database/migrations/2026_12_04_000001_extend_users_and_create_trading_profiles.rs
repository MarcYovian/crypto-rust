use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE users
            ALTER COLUMN email DROP NOT NULL,
            ALTER COLUMN password DROP NOT NULL",
    )
    .statement()
    .await?;

    tx.query("ALTER TABLE users DROP CONSTRAINT IF EXISTS users_email_unique")
        .statement()
        .await?;

    tx.query("DROP INDEX IF EXISTS users_email_unique")
        .statement()
        .await?;

    tx.query(
        "CREATE UNIQUE INDEX IF NOT EXISTS uq_users_email_not_null
            ON users (email)
            WHERE email IS NOT NULL",
    )
    .statement()
    .await?;

    tx.query("ALTER TABLE users ADD COLUMN IF NOT EXISTS is_active BOOLEAN NOT NULL DEFAULT TRUE")
        .statement()
        .await?;

    tx.query(
        "CREATE TABLE IF NOT EXISTS user_trading_profiles (
            user_id BIGINT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
            risk_per_trade_pct NUMERIC(5,2) NOT NULL DEFAULT 2.00,
            daily_loss_limit_pct NUMERIC(5,2) NOT NULL DEFAULT 5.00,
            default_leverage INTEGER NOT NULL DEFAULT 10,
            max_concurrent_trades INTEGER NOT NULL DEFAULT 3,
            max_fomo_deviation_pct NUMERIC(5,2) NOT NULL DEFAULT 1.50,
            default_tp_allocations JSONB NOT NULL DEFAULT '[50.00, 30.00, 20.00]'::jsonb,
            is_bot_paused BOOLEAN NOT NULL DEFAULT FALSE,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            CONSTRAINT chk_utp_risk_per_trade_pct CHECK (risk_per_trade_pct >= 0.10 AND risk_per_trade_pct <= 10.00),
            CONSTRAINT chk_utp_daily_loss_limit_pct CHECK (daily_loss_limit_pct >= 0.50 AND daily_loss_limit_pct <= 50.00),
            CONSTRAINT chk_utp_risk_lt_daily_loss CHECK (risk_per_trade_pct < daily_loss_limit_pct),
            CONSTRAINT chk_utp_default_leverage CHECK (default_leverage BETWEEN 1 AND 125),
            CONSTRAINT chk_utp_max_concurrent_trades CHECK (max_concurrent_trades BETWEEN 1 AND 20),
            CONSTRAINT chk_utp_max_fomo_deviation_pct CHECK (max_fomo_deviation_pct >= 0.10 AND max_fomo_deviation_pct <= 5.00)
        )",
    )
    .statement()
    .await?;

    Ok(())
}
