use laravel::prelude::*;
use laravel::redis;
use serde_json::json;

use crate::http::envelope::ApiResponse;
use crate::http::middleware::TraceId;
use crate::jobs::ProcessTelegramUpdate;
use crate::services::crypto_vault::CryptoVault;
use crate::services::redis_ns;

const WEBHOOK_INFLIGHT_TTL_SECS: u64 = 15;
const WEBHOOK_REPLAY_TTL_SECS: u64 = 86_400;

/// Fast Telegram webhook: validates the secret (middleware), acquires a short
/// in-flight lock, enqueues the encrypted update, and promotes the replay key
/// to 24h only after dispatch succeeds so transient failures remain retryable.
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
        .arg(WEBHOOK_INFLIGHT_TTL_SECS)
        .await?;

    if acquired.is_none() {
        return Ok(ApiResponse::ok(json!({ "status": "DUPLICATE_IGNORED" }), trace_id.0));
    }

    let has_message = payload.get("message").is_some();
    let has_callback = payload.get("callback_query").is_some();
    if !has_message && !has_callback {
        promote_replay_key(&replay_key, update_id).await;
        return Ok(ApiResponse::ok(json!({ "status": "IGNORED" }), trace_id.0));
    }

    if let Err(err) = encrypt_and_dispatch_update(&payload).await {
        release_inflight_key(&replay_key, update_id).await;
        return Err(err);
    }

    promote_replay_key(&replay_key, update_id).await;

    Ok(ApiResponse::ok(json!({ "status": "QUEUED" }), trace_id.0))
}

async fn encrypt_and_dispatch_update(payload: &serde_json::Value) -> laravel::Result<()> {
    let vault = CryptoVault::from_env().map_err(|err| laravel::Error::new(500, err))?;
    let sealed_update = vault
        .encrypt_system_json(payload)
        .map_err(|err| laravel::Error::new(500, err))?;

    ProcessTelegramUpdate { sealed_update }.dispatch().await?;
    Ok(())
}

async fn promote_replay_key(replay_key: &str, update_id: i64) {
    let Ok(conn) = redis::default_connection() else {
        tracing::warn!(
            update_id,
            "Failed opening Redis connection to promote webhook replay TTL"
        );
        return;
    };
    let result: laravel::Result<i64> = conn
        .command("EXPIRE")
        .arg(replay_key)
        .arg(WEBHOOK_REPLAY_TTL_SECS)
        .await;
    if let Err(err) = result {
        tracing::warn!(update_id, error = %err, "Failed promoting webhook replay key TTL to 24h");
    }
}

async fn release_inflight_key(replay_key: &str, update_id: i64) {
    let Ok(conn) = redis::default_connection() else {
        tracing::warn!(
            update_id,
            "Failed opening Redis connection to release in-flight webhook key"
        );
        return;
    };
    let result: laravel::Result<i64> = conn.command("DEL").arg(replay_key).await;
    if let Err(err) = result {
        tracing::warn!(update_id, error = %err, "Failed deleting in-flight webhook replay key after error");
    }
}
