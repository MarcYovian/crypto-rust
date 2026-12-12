use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("SET LOCAL statement_timeout = '10s'").statement().await?;

    tx.query("SET LOCAL lock_timeout = '5s'").statement().await?;

    tx.query(
        "CREATE TABLE IF NOT EXISTS price_alerts (
            id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            instrument_id INTEGER NOT NULL REFERENCES instruments(id) ON DELETE CASCADE,
            condition VARCHAR(24) NOT NULL,
            target_price NUMERIC(24,10) NOT NULL,
            message VARCHAR(240) NOT NULL DEFAULT '',
            is_active BOOLEAN NOT NULL DEFAULT TRUE,
            is_repeating BOOLEAN NOT NULL DEFAULT FALSE,
            notify_telegram BOOLEAN NOT NULL DEFAULT TRUE,
            triggered_at TIMESTAMPTZ NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            CONSTRAINT chk_price_alerts_condition CHECK (
                condition IN ('crossing_up', 'crossing_down', 'crossing')
            )
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX IF NOT EXISTS idx_price_alerts_active_instrument
            ON price_alerts (instrument_id, target_price)
            WHERE is_active = TRUE",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX IF NOT EXISTS idx_price_alerts_user_created
            ON price_alerts (user_id, created_at DESC)",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE layout_indicators
            DROP CONSTRAINT IF EXISTS chk_layout_indicators_type,
            ADD CONSTRAINT chk_layout_indicators_type CHECK (
                indicator_type IN ('EMA', 'SMA', 'RSI', 'MACD', 'BB', 'VWAP', 'ATR', 'STOCH', 'SUPERTREND')
            )",
    )
    .statement()
    .await?;

    Ok(())
}
