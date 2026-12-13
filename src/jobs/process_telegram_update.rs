use laravel::queue::{Queueable, job};

use crate::actions::telegram_bot;
use crate::services::crypto_vault::CryptoVault;

/// Handles a Telegram update off the HTTP request path using an encrypted envelope
/// so chat message text (including API onboarding secrets) never lands in plaintext
/// inside `jobs` or `failed_jobs`.
#[derive(Queueable)]
pub struct ProcessTelegramUpdate {
    pub sealed_update: String,
}

#[job]
impl ProcessTelegramUpdate {
    async fn handle(self) -> laravel::Result<()> {
        let payload = CryptoVault::from_env()
            .map_err(|err| laravel::Error::new(500, err))?
            .decrypt_system_json(&self.sealed_update)
            .map_err(|err| laravel::Error::new(500, err))?;
        telegram_bot::handle_update(payload).await
    }
}
