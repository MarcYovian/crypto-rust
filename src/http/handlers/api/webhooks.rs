use laravel::prelude::*;
use laravel::redis;
use serde_json::json;

use crate::http::envelope::ApiResponse;
use crate::http::middleware::TraceId;
use crate::jobs::ProcessTelegramUpdate;
use crate::services::crypto_vault::CryptoVault;
use crate::services::redis_ns;

const WEBHOOK_REPLAY_TTL_SECS: u64 = 86_400;

/// Fast Telegram webhook: validates the secret (middleware), guards against
/// replays, enqueues the raw update, and acknowledges immediately.
pub async fn telegram(trace_id: TraceId, request: Request) -> laravel::Result<Response> {
    let payload: serde_json::Value = request.parse()?;

    let Some(update_id) = payload.get("update_id").and_then(serde_json::Value::as_i64) else {
        return Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_TELEGRAM_UPDATE",
            "Telegram update_id is required.",
            vec![],
            trace_id.0,
        ));
    };

    let replay_key = redis_ns::key(&format!("telegram:webhook:update:{update_id}"));
    let acquired: Option<String> = redis::default_connection()?
        .command("SET")
        .arg(&replay_key)
        .arg("1")
        .arg("NX")
        .arg("EX")
        .arg(WEBHOOK_REPLAY_TTL_SECS)
        .await?;

    if acquired.is_none() {
        return Ok(ApiResponse::ok(json!({ "status": "DUPLICATE_IGNORED" }), trace_id.0));
    }

    let has_message = payload.get("message").is_some();
    let has_callback = payload.get("callback_query").is_some();
    if !has_message && !has_callback {
        return Ok(ApiResponse::ok(json!({ "status": "IGNORED" }), trace_id.0));
    }

    let vault = CryptoVault::from_env().map_err(|err| laravel::Error::new(500, err))?;
    let sealed_update = vault
        .encrypt_system_json(&payload)
        .map_err(|err| laravel::Error::new(500, err))?;

    ProcessTelegramUpdate { sealed_update }.dispatch().await?;

    Ok(ApiResponse::ok(json!({ "status": "QUEUED" }), trace_id.0))
}
