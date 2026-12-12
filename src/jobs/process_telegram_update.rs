use laravel::queue::{Queueable, job};

use crate::actions::telegram_bot;

/// Handles a Telegram update off the HTTP request path. The webhook only
/// validates the secret, guards against replays, and enqueues this job.
#[derive(Queueable)]
pub struct ProcessTelegramUpdate {
    pub update: serde_json::Value,
}

#[job]
impl ProcessTelegramUpdate {
    async fn handle(self) -> laravel::Result<()> {
        telegram_bot::handle_update(self.update).await
    }
}
