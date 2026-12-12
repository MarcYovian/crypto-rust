use hmac::{Hmac, Mac};
use laravel::http::{Middleware, Next};
use laravel::prelude::*;
use sha2::Sha256;
use uuid::Uuid;

use crate::config::services::Telegram as TelegramConfig;
use crate::http::envelope::ApiResponse;
use crate::http::middleware::TraceId;

pub const TELEGRAM_SECRET_HEADER: &str = "x-telegram-bot-api-secret-token";
const HMAC_DOMAIN_KEY: &[u8] = b"crypto-rust:telegram-webhook-secret-v1";

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Copy, Default)]
pub struct TelegramSecretMiddleware;

impl Middleware for TelegramSecretMiddleware {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let trace_id = request
            .extension::<TraceId>()
            .map(|id| id.0.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string());

        let config = laravel::config();
        let expected_secret = config
            .section::<TelegramConfig>()
            .webhook_secret
            .as_deref()
            .map(str::trim)
            .filter(|secret| !secret.is_empty());

        let Some(expected) = expected_secret else {
            return Ok(ApiResponse::error(
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "Telegram webhook secret is not configured.",
                vec![],
                trace_id,
            ));
        };

        let Some(provided) = request.header(TELEGRAM_SECRET_HEADER) else {
            return Ok(ApiResponse::error(
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "Missing Telegram webhook secret header.",
                vec![],
                trace_id,
            ));
        };

        if !constant_time_eq(expected.as_bytes(), provided.as_bytes()) {
            return Ok(ApiResponse::error(
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "Invalid Telegram webhook secret header.",
                vec![],
                trace_id,
            ));
        }

        Ok(next.run(request).await)
    }
}

fn constant_time_eq(expected: &[u8], provided: &[u8]) -> bool {
    let mut provided_mac = HmacSha256::new_from_slice(HMAC_DOMAIN_KEY).expect("HMAC accepts arbitrary key lengths");
    provided_mac.update(provided);
    let provided_tag = provided_mac.finalize().into_bytes();

    let mut expected_mac = HmacSha256::new_from_slice(HMAC_DOMAIN_KEY).expect("HMAC accepts arbitrary key lengths");
    expected_mac.update(expected);
    expected_mac.verify_slice(&provided_tag).is_ok()
}

#[cfg(test)]
mod tests {
    use super::constant_time_eq;

    #[test]
    fn constant_time_eq_compares_bytes_accurately() {
        assert!(constant_time_eq(b"secret-token-123", b"secret-token-123"));
        assert!(!constant_time_eq(b"secret-token-123", b"secret-token-124"));
        assert!(!constant_time_eq(b"secret-token-123", b"secret-token"));
        assert!(!constant_time_eq(b"secret-token-123", b""));
    }
}
