use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE IF NOT EXISTS user_telegram_identities (
            user_id BIGINT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
            telegram_user_id BIGINT NOT NULL UNIQUE,
            telegram_chat_id BIGINT NOT NULL,
            telegram_username VARCHAR(64) NULL,
            is_active BOOLEAN NOT NULL DEFAULT TRUE,
            linked_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            CONSTRAINT chk_user_telegram_identities_telegram_user_id CHECK (telegram_user_id > 0)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX IF NOT EXISTS idx_user_telegram_identities_chat_id
            ON user_telegram_identities (telegram_chat_id)",
    )
    .statement()
    .await?;

    Ok(())
}
