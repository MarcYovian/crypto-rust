use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE IF NOT EXISTS chart_drawings (
            id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            layout_id UUID NULL REFERENCES chart_layouts(id) ON DELETE CASCADE,
            instrument_id INTEGER NOT NULL REFERENCES instruments(id) ON DELETE CASCADE,
            tool_type VARCHAR(32) NOT NULL,
            points JSONB NOT NULL,
            style JSONB NOT NULL DEFAULT '{}'::jsonb,
            is_locked BOOLEAN NOT NULL DEFAULT FALSE,
            is_visible BOOLEAN NOT NULL DEFAULT TRUE,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            CONSTRAINT chk_chart_drawings_tool_type CHECK (
                tool_type IN ('trendline', 'ray', 'hline', 'vline', 'fib_retracement', 'rectangle', 'long_position', 'short_position', 'text')
            )
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX IF NOT EXISTS idx_chart_drawings_user_instrument
            ON chart_drawings (user_id, instrument_id)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX IF NOT EXISTS idx_chart_drawings_layout_id
            ON chart_drawings (layout_id)",
    )
    .statement()
    .await?;

    Ok(())
}
