use std::sync::Arc;

use laravel::console::{Console, command};
use laravel::db;
use laravel::str::Uuid;

use crate::services::crypto_vault::{CryptoVault, EncryptedCredentials};

const DEFAULT_BATCH_SIZE: usize = 50;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VaultRotateReport {
    pub rotated: usize,
    pub already_current: usize,
    pub failed: usize,
}

#[derive(Debug, db::FromRow)]
struct SecretRow {
    exchange_account_id: Uuid,
    user_id: i64,
    api_key_masked: String,
    encrypted_api_key: String,
    encrypted_api_secret: String,
    encrypted_passphrase: Option<String>,
    api_key_iv: String,
    api_secret_iv: String,
    passphrase_iv: Option<String>,
    api_key_auth_tag: String,
    api_secret_auth_tag: String,
    passphrase_auth_tag: Option<String>,
    key_salt: String,
    encryption_version: i16,
}

impl SecretRow {
    fn into_parts(self) -> (Uuid, i64, EncryptedCredentials) {
        (
            self.exchange_account_id,
            self.user_id,
            EncryptedCredentials {
                api_key_masked: self.api_key_masked,
                encrypted_api_key: self.encrypted_api_key,
                encrypted_api_secret: self.encrypted_api_secret,
                encrypted_passphrase: self.encrypted_passphrase,
                api_key_iv: self.api_key_iv,
                api_secret_iv: self.api_secret_iv,
                passphrase_iv: self.passphrase_iv,
                api_key_auth_tag: self.api_key_auth_tag,
                api_secret_auth_tag: self.api_secret_auth_tag,
                passphrase_auth_tag: self.passphrase_auth_tag,
                key_salt: self.key_salt,
                encryption_version: self.encryption_version,
            },
        )
    }
}

/// Re-encrypts `exchange_credential_secrets` in batches inside DB transactions using the active
/// `VAULT_MASTER_KEY`, decrypting older rows via `VAULT_PREVIOUS_MASTER_KEY` when configured.
pub async fn rotate_vault_secrets(vault: Arc<CryptoVault>, batch_size: usize) -> laravel::Result<VaultRotateReport> {
    let limit = i64::try_from(batch_size.max(1)).unwrap_or(DEFAULT_BATCH_SIZE as i64);
    let only_previous = vault.has_previous_master_key();
    let mut last_id: Option<Uuid> = None;
    let mut report = VaultRotateReport::default();

    loop {
        let rows = match last_id {
            Some(cursor) => {
                db::query!(
                    "SELECT
                        ecs.exchange_account_id,
                        ea.user_id,
                        ecs.api_key_masked,
                        ecs.encrypted_api_key,
                        ecs.encrypted_api_secret,
                        ecs.encrypted_passphrase,
                        ecs.api_key_iv,
                        ecs.api_secret_iv,
                        ecs.passphrase_iv,
                        ecs.api_key_auth_tag,
                        ecs.api_secret_auth_tag,
                        ecs.passphrase_auth_tag,
                        ecs.key_salt,
                        ecs.encryption_version
                    FROM exchange_credential_secrets ecs
                    JOIN exchange_accounts ea ON ea.id = ecs.exchange_account_id
                    WHERE ecs.exchange_account_id > {cursor}
                    ORDER BY ecs.exchange_account_id ASC
                    LIMIT {limit}"
                )
                .select_as::<SecretRow>()
                .await?
            }
            None => {
                db::query!(
                    "SELECT
                        ecs.exchange_account_id,
                        ea.user_id,
                        ecs.api_key_masked,
                        ecs.encrypted_api_key,
                        ecs.encrypted_api_secret,
                        ecs.encrypted_passphrase,
                        ecs.api_key_iv,
                        ecs.api_secret_iv,
                        ecs.passphrase_iv,
                        ecs.api_key_auth_tag,
                        ecs.api_secret_auth_tag,
                        ecs.passphrase_auth_tag,
                        ecs.key_salt,
                        ecs.encryption_version
                    FROM exchange_credential_secrets ecs
                    JOIN exchange_accounts ea ON ea.id = ecs.exchange_account_id
                    ORDER BY ecs.exchange_account_id ASC
                    LIMIT {limit}"
                )
                .select_as::<SecretRow>()
                .await?
            }
        };

        if rows.is_empty() {
            break;
        }
        last_id = rows.last().map(|row| row.exchange_account_id);

        let vault_for_batch = Arc::clone(&vault);
        let (reencrypted_batch, batch_already_current, batch_failed) = laravel::task::spawn_blocking(move || {
            let mut updates: Vec<(Uuid, EncryptedCredentials)> = Vec::new();
            let mut already_current = 0usize;
            let mut failed = 0usize;

            for row in rows {
                let (account_id, raw_user_id, encrypted) = row.into_parts();
                let Ok(user_id) = u64::try_from(raw_user_id) else {
                    failed += 1;
                    tracing::error!(
                        exchange_account_id = %account_id,
                        "Vault rotation skipped row with invalid user_id"
                    );
                    continue;
                };

                let (decrypted, used_previous_key) =
                    match vault_for_batch.decrypt_for_user_with_key_source(user_id, &encrypted) {
                        Ok(result) => result,
                        Err(err) => {
                            failed += 1;
                            tracing::error!(
                                exchange_account_id = %account_id,
                                user_id,
                                error = %err,
                                "Vault rotation failed decrypting credential secret"
                            );
                            continue;
                        }
                    };

                if only_previous && !used_previous_key {
                    already_current += 1;
                    continue;
                }

                match vault_for_batch.encrypt_for_user(
                    user_id,
                    &decrypted.api_key,
                    &decrypted.api_secret,
                    decrypted.passphrase.as_ref(),
                ) {
                    Ok(reencrypted) => updates.push((account_id, reencrypted)),
                    Err(err) => {
                        failed += 1;
                        tracing::error!(
                            exchange_account_id = %account_id,
                            user_id,
                            error = %err,
                            "Vault rotation failed re-encrypting credential secret"
                        );
                    }
                }
            }

            (updates, already_current, failed)
        })
        .await
        .map_err(|err| laravel::Error::msg(format!("vault rotation worker panicked: {err}")))?;

        report.already_current += batch_already_current;
        report.failed += batch_failed;

        if !reencrypted_batch.is_empty() {
            let batch_len = reencrypted_batch.len();
            db::transaction(async move |tx| {
                for (account_id, enc) in reencrypted_batch {
                    db::query!(
                        tx,
                        "UPDATE exchange_credential_secrets
                        SET
                            api_key_masked = {enc.api_key_masked},
                            encrypted_api_key = {enc.encrypted_api_key},
                            encrypted_api_secret = {enc.encrypted_api_secret},
                            encrypted_passphrase = {enc.encrypted_passphrase},
                            api_key_iv = {enc.api_key_iv},
                            api_secret_iv = {enc.api_secret_iv},
                            passphrase_iv = {enc.passphrase_iv},
                            api_key_auth_tag = {enc.api_key_auth_tag},
                            api_secret_auth_tag = {enc.api_secret_auth_tag},
                            passphrase_auth_tag = {enc.passphrase_auth_tag},
                            key_salt = {enc.key_salt},
                            encryption_version = {enc.encryption_version},
                            updated_at = NOW()
                        WHERE exchange_account_id = {account_id}"
                    )
                    .update()
                    .await?;
                }
                Ok::<_, laravel::Error>(())
            })
            .await?;

            report.rotated += batch_len;
        }
    }

    Ok(report)
}

/// Re-encrypts stored exchange API credentials under the active `VAULT_MASTER_KEY`
/// using `VAULT_PREVIOUS_MASTER_KEY` as fallback decryption key (RSK-SC-01).
#[command("vault:rotate")]
pub async fn vault_rotate(console: &mut Console) -> laravel::Result<()> {
    let vault = Arc::new(
        CryptoVault::from_env()
            .map_err(|err| laravel::Error::msg(format!("Failed to initialize CryptoVault: {err}")))?,
    );

    let report = rotate_vault_secrets(vault, DEFAULT_BATCH_SIZE).await?;
    console.success(format!(
        "Vault rotation complete: {} rotated, {} already current, {} failed.",
        report.rotated, report.already_current, report.failed
    ));

    if report.failed > 0 {
        return Err(laravel::Error::msg(format!(
            "Vault rotation finished with {} failed credential row(s).",
            report.failed
        )));
    }

    Ok(())
}
