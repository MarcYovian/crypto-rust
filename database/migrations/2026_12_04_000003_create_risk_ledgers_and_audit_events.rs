use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE IF NOT EXISTS daily_risk_ledgers (
            id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            exchange_account_id UUID NOT NULL,
            trade_date DATE NOT NULL,
            starting_equity NUMERIC(18, 8) NOT NULL,
            current_equity NUMERIC(18, 8) NOT NULL,
            cumulative_realized_loss NUMERIC(18, 8) NOT NULL DEFAULT 0,
            circuit_breaker_triggered BOOLEAN NOT NULL DEFAULT FALSE,
            triggered_at TIMESTAMPTZ NULL,
            reset_at TIMESTAMPTZ NULL,
            reset_reason TEXT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            CONSTRAINT uq_daily_risk_ledgers_acct_date UNIQUE (exchange_account_id, trade_date),
            CONSTRAINT fk_daily_risk_ledgers_account_user FOREIGN KEY (exchange_account_id, user_id)
                REFERENCES exchange_accounts(id, user_id) ON DELETE CASCADE,
            CONSTRAINT chk_daily_risk_ledgers_non_negative CHECK (
                starting_equity >= 0 AND current_equity >= 0 AND cumulative_realized_loss >= 0
            )
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX IF NOT EXISTS idx_daily_risk_ledgers_user_date
            ON daily_risk_ledgers (user_id, trade_date DESC)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TABLE IF NOT EXISTS trade_events (
            id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            exchange_account_id UUID NULL,
            trade_id UUID NULL,
            event_type VARCHAR(64) NOT NULL,
            payload JSONB NOT NULL DEFAULT '{}'::jsonb,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            CONSTRAINT fk_trade_events_account_user FOREIGN KEY (exchange_account_id, user_id)
                REFERENCES exchange_accounts(id, user_id) ON DELETE SET NULL (exchange_account_id)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX IF NOT EXISTS idx_trade_events_user_created
            ON trade_events (user_id, created_at DESC)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX IF NOT EXISTS idx_trade_events_account_created
            ON trade_events (exchange_account_id, created_at DESC)
            WHERE exchange_account_id IS NOT NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX IF NOT EXISTS idx_trade_events_payload_gin
            ON trade_events USING GIN (payload jsonb_path_ops)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE OR REPLACE VIEW audit_logs AS
        SELECT
            te.id,
            te.user_id,
            u.name AS user_name,
            u.email AS user_email,
            te.exchange_account_id,
            ea.label AS exchange_account_label,
            e.code AS exchange_code,
            te.trade_id,
            te.event_type,
            te.payload,
            te.created_at
        FROM trade_events te
        JOIN users u ON u.id = te.user_id
        LEFT JOIN exchange_accounts ea ON ea.id = te.exchange_account_id
        LEFT JOIN exchanges e ON e.id = ea.exchange_id",
    )
    .statement()
    .await?;

    Ok(())
}
