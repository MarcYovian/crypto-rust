use laravel::db::AnyConnection;

pub async fn migrate(db: &AnyConnection) -> laravel::Result<()> {
    db.query(
        "ALTER TABLE instruments
            ADD COLUMN IF NOT EXISTS is_streaming BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN IF NOT EXISTS tick_size NUMERIC(24, 10),
            ADD COLUMN IF NOT EXISTS step_size NUMERIC(24, 10),
            ADD COLUMN IF NOT EXISTS onboard_date TIMESTAMPTZ",
    )
    .statement()
    .await?;

    db.query(
        "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_instruments_streaming
            ON instruments (exchange_id, id)
            WHERE is_active = TRUE AND is_streaming = TRUE",
    )
    .statement()
    .await?;

    db.query(
        "UPDATE instruments
            SET is_streaming = TRUE
            WHERE ticker IN ('BTCUSDT', 'ETHUSDT', 'SOLUSDT', 'BNBUSDT', 'XRPUSDT', '1000PEPEUSDT')
              AND is_streaming = FALSE",
    )
    .update()
    .await?;

    Ok(())
}
