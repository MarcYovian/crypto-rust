use laravel::db::AnyConnection;

macro_rules! create_continuous_aggregate {
    ($db:expr, $view:literal, $source:literal, $bucket:literal, $start_offset:literal, $end_offset:literal, $schedule:literal) => {{
        $db.query(concat!(
            "CREATE MATERIALIZED VIEW IF NOT EXISTS ",
            $view,
            " WITH (timescaledb.continuous) AS
            SELECT
                time_bucket('",
            $bucket,
            "', time) AS time,
                instrument_id,
                first(open, time) AS open,
                max(high) AS high,
                min(low) AS low,
                last(close, time) AS close,
                sum(volume) AS volume
            FROM ",
            $source,
            "
            GROUP BY time_bucket('",
            $bucket,
            "', time), instrument_id
            WITH NO DATA",
        ))
        .unprepared()
        .await?;

        $db.query(concat!(
            "ALTER MATERIALIZED VIEW ",
            $view,
            " SET (timescaledb.materialized_only = false)",
        ))
        .unprepared()
        .await?;

        $db.query(concat!(
            "SELECT add_continuous_aggregate_policy('",
            $view,
            "', start_offset => INTERVAL '",
            $start_offset,
            "', end_offset => INTERVAL '",
            $end_offset,
            "', schedule_interval => INTERVAL '",
            $schedule,
            "', if_not_exists => TRUE)",
        ))
        .unprepared()
        .await?;
    }};
}

pub async fn migrate(db: &AnyConnection) -> laravel::Result<()> {
    create_continuous_aggregate!(db, "candles_3m", "candles_1m", "3 minutes", "1 day", "3 minutes", "3 minutes");
    create_continuous_aggregate!(db, "candles_30m", "candles_15m", "30 minutes", "5 days", "30 minutes", "30 minutes");
    create_continuous_aggregate!(db, "candles_2h", "candles_1h", "2 hours", "14 days", "2 hours", "2 hours");
    create_continuous_aggregate!(db, "candles_4h", "candles_1h", "4 hours", "14 days", "4 hours", "4 hours");
    create_continuous_aggregate!(db, "candles_1w", "candles_1d", "1 week", "90 days", "1 week", "1 day");

    db.query(
        "ALTER TABLE chart_layouts
            DROP CONSTRAINT IF EXISTS chk_chart_layouts_timeframe,
            ADD CONSTRAINT chk_chart_layouts_timeframe CHECK (
                timeframe IN ('1m', '3m', '5m', '15m', '30m', '1h', '2h', '4h', '1d', '1w')
            )",
    )
    .unprepared()
    .await?;

    db.query(
        "CREATE TABLE IF NOT EXISTS watchlists (
            id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            name VARCHAR(80) NOT NULL,
            color VARCHAR(20) NOT NULL DEFAULT 'violet',
            is_default BOOLEAN NOT NULL DEFAULT FALSE,
            sort_order SMALLINT NOT NULL DEFAULT 0,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )",
    )
    .unprepared()
    .await?;

    db.query("CREATE INDEX IF NOT EXISTS idx_watchlists_user_sort ON watchlists (user_id, sort_order)")
        .unprepared()
        .await?;

    db.query(
        "CREATE TABLE IF NOT EXISTS watchlist_items (
            id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            watchlist_id UUID NOT NULL REFERENCES watchlists(id) ON DELETE CASCADE,
            instrument_id INTEGER NOT NULL REFERENCES instruments(id) ON DELETE CASCADE,
            sort_order INTEGER NOT NULL DEFAULT 0,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            CONSTRAINT uq_watchlist_items_watchlist_instrument UNIQUE (watchlist_id, instrument_id)
        )",
    )
    .unprepared()
    .await?;

    db.query("CREATE INDEX IF NOT EXISTS idx_watchlist_items_watchlist_sort ON watchlist_items (watchlist_id, sort_order)")
        .unprepared()
        .await?;

    db.query("CREATE INDEX IF NOT EXISTS idx_watchlist_items_instrument_id ON watchlist_items (instrument_id)")
        .unprepared()
        .await?;

    Ok(())
}
