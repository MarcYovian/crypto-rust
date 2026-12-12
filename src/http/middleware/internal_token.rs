use hmac::{Hmac, Mac};
use laravel::http::{Middleware, Next};
use laravel::prelude::*;
use sha2::Sha256;
use uuid::Uuid;

use crate::config::services::Internal as InternalConfig;
use crate::http::envelope::ApiResponse;
use crate::http::middleware::TraceId;

pub const INTERNAL_TOKEN_HEADER: &str = "x-internal-token";
const HMAC_DOMAIN_KEY: &[u8] = b"crypto-rust:internal-api-token-v1";

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Copy, Default)]
pub struct InternalTokenMiddleware;

impl Middleware for InternalTokenMiddleware {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let trace_id = request
            .extension::<TraceId>()
            .map(|id| id.0.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string());

        let config = laravel::config();
        let expected_token = config
            .section::<InternalConfig>()
            .api_token
            .as_deref()
            .map(str::trim)
            .filter(|token| !token.is_empty());

        let Some(expected) = expected_token else {
            return Ok(ApiResponse::error(
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "Internal API token is not configured.",
                vec![],
                trace_id,
            ));
        };

        let Some(provided) = request.header(INTERNAL_TOKEN_HEADER) else {
            return Ok(ApiResponse::error(
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "Missing internal API token header.",
                vec![],
                trace_id,
            ));
        };

        if !constant_time_eq(expected.as_bytes(), provided.as_bytes()) {
            return Ok(ApiResponse::error(
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "Invalid internal API token header.",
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
        assert!(constant_time_eq(b"internal-token-123", b"internal-token-123"));
        assert!(!constant_time_eq(b"internal-token-123", b"internal-token-124"));
        assert!(!constant_time_eq(b"internal-token-123", b"internal-token"));
        assert!(!constant_time_eq(b"internal-token-123", b""));
    }
}
