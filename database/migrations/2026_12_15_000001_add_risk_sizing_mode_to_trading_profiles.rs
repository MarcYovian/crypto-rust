use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("SET LOCAL statement_timeout = '15s'").statement().await?;
    tx.query("SET LOCAL lock_timeout = '5s'").statement().await?;

    tx.query(
        "ALTER TABLE user_trading_profiles
            ADD COLUMN IF NOT EXISTS risk_sizing_mode VARCHAR(16) NOT NULL DEFAULT 'PERCENT',
            ADD COLUMN IF NOT EXISTS risk_balance_step NUMERIC(18,2) NULL",
    )
    .statement()
    .await?;

    tx.query("ALTER TABLE user_trading_profiles DROP CONSTRAINT IF EXISTS chk_utp_risk_sizing_mode")
        .statement()
        .await?;
    tx.query(
        "ALTER TABLE user_trading_profiles
            ADD CONSTRAINT chk_utp_risk_sizing_mode CHECK (risk_sizing_mode IN ('PERCENT', 'STEP'))",
    )
    .statement()
    .await?;

    tx.query("ALTER TABLE user_trading_profiles DROP CONSTRAINT IF EXISTS chk_utp_risk_balance_step")
        .statement()
        .await?;
    tx.query(
        "ALTER TABLE user_trading_profiles
            ADD CONSTRAINT chk_utp_risk_balance_step CHECK (
                risk_balance_step IS NULL OR (risk_balance_step >= 1.00 AND risk_balance_step <= 1000000.00)
            )",
    )
    .statement()
    .await?;

    tx.query("ALTER TABLE user_trading_profiles DROP CONSTRAINT IF EXISTS chk_utp_step_required")
        .statement()
        .await?;
    tx.query(
        "ALTER TABLE user_trading_profiles
            ADD CONSTRAINT chk_utp_step_required CHECK (risk_sizing_mode <> 'STEP' OR risk_balance_step IS NOT NULL)",
    )
    .statement()
    .await?;

    Ok(())
}
