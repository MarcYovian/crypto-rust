use std::sync::OnceLock;

use regex::Regex;

const MAX_SAFE_UPSTREAM_CHARS: usize = 160;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExchangeError {
    #[error("Exchange API authentication failed")]
    AuthenticationFailed,

    #[error("Exchange request timestamp is outside receive window (-1021)")]
    TimestampOutOfWindow,

    #[error("Withdrawal permission must be disabled on exchange API keys")]
    WithdrawalPermissionForbidden,

    #[error("Trading and futures permissions must be enabled on exchange API keys")]
    TradingPermissionMissing,

    #[error("Exchange rate limit exceeded; retry after {retry_after_ms} ms")]
    RateLimited { retry_after_ms: u64 },

    #[error("Insufficient margin ({code}): {message}")]
    InsufficientMargin { code: i64, message: String },

    #[error("Exchange filter validation failed on `{field}`: {message}")]
    FilterViolation { field: String, message: String },

    #[error("Order would immediately trigger ({code}): {message}")]
    ImmediateTriggerRejected { code: i64, message: String },

    #[error("Position mode conflict ({code}): {message}")]
    PositionModeConflict { code: i64, message: String },

    #[error("Algo conditional order rejected ({code}): {message}")]
    AlgoOrderRejected { code: i64, message: String },

    #[error("Order not found on exchange")]
    OrderNotFound,

    #[error("Symbol not found on exchange: {0}")]
    SymbolNotFound(String),

    #[error("Exchange network timeout or transport error: {0}")]
    NetworkTimeoutOrTransport(String),

    #[error("Exchange service unavailable (HTTP {0}): {1}")]
    UpstreamUnavailable(u16, String),

    #[error("Unsupported exchange provider: {0}")]
    UnsupportedProvider(String),

    #[error("Upstream exchange API error: {0}")]
    UpstreamError(String),
}

impl ExchangeError {
    #[must_use]
    pub const fn is_retryable(&self) -> bool {
        matches!(
            self,
            Self::TimestampOutOfWindow
                | Self::RateLimited { .. }
                | Self::NetworkTimeoutOrTransport(_)
                | Self::UpstreamUnavailable(_, _)
        )
    }

    #[must_use]
    pub fn user_summary(&self) -> String {
        match self {
            Self::AuthenticationFailed => "Exchange API authentication failed".to_owned(),
            Self::TimestampOutOfWindow => "Exchange request timestamp is outside receive window (-1021)".to_owned(),
            Self::WithdrawalPermissionForbidden => {
                "Withdrawal permission must be disabled on exchange API keys".to_owned()
            }
            Self::TradingPermissionMissing => {
                "Trading and futures permissions must be enabled on exchange API keys".to_owned()
            }
            Self::RateLimited { retry_after_ms } => {
                format!("Exchange rate limit exceeded; retry after {retry_after_ms} ms")
            }
            Self::InsufficientMargin { code, message } => {
                format!("Insufficient margin ({code}): {}", sanitize_upstream_message(message))
            }
            Self::FilterViolation { field, message } => {
                format!(
                    "Exchange filter validation failed on `{field}`: {}",
                    sanitize_upstream_message(message)
                )
            }
            Self::ImmediateTriggerRejected { code, message } => {
                format!(
                    "Order would immediately trigger ({code}): {}",
                    sanitize_upstream_message(message)
                )
            }
            Self::PositionModeConflict { code, message } => {
                format!(
                    "Position mode conflict ({code}): {}",
                    sanitize_upstream_message(message)
                )
            }
            Self::AlgoOrderRejected { code, message } => {
                format!(
                    "Algo conditional order rejected ({code}): {}",
                    sanitize_upstream_message(message)
                )
            }
            Self::OrderNotFound => "Order not found on exchange".to_owned(),
            Self::SymbolNotFound(symbol) => {
                format!("Symbol not found on exchange: {}", sanitize_upstream_message(symbol))
            }
            Self::NetworkTimeoutOrTransport(_) => "Exchange network timeout or transport error".to_owned(),
            Self::UpstreamUnavailable(status, _) => {
                format!("Exchange service unavailable (HTTP {status})")
            }
            Self::UnsupportedProvider(provider) => {
                format!("Unsupported exchange provider: {}", sanitize_upstream_message(provider))
            }
            Self::UpstreamError(message) => {
                format!("Upstream exchange API error: {}", sanitize_upstream_message(message))
            }
        }
    }
}

#[must_use]
pub fn sanitize_upstream_message(raw: &str) -> String {
    static URL_RE: OnceLock<Regex> = OnceLock::new();
    static SECRET_RE: OnceLock<Regex> = OnceLock::new();

    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Upstream exchange error".to_owned();
    }

    let lower = trimmed.to_ascii_lowercase();
    if trimmed.starts_with('<') || lower.contains("<html") || lower.contains("<!doctype") {
        return "Unexpected upstream response".to_owned();
    }

    let url_re = URL_RE.get_or_init(|| Regex::new(r#"(?i)\b(?:https?|wss?)://[^\s"'<>]+"#).expect("valid URL regex"));
    let secret_re = SECRET_RE.get_or_init(|| {
        Regex::new(
            r#"(?i)\b(?:x-mbx-apikey|authorization|api[-_]?key|api[-_]?secret|signature|listen[-_]?key|passphrase|secret|token)\s*[:=]\s*[^\s,;\"']+"#,
        )
        .expect("valid credential regex")
    });

    let without_urls = url_re.replace_all(trimmed, "[redacted-url]");
    let without_secrets = secret_re.replace_all(&without_urls, "[redacted]");

    let collapsed = without_secrets
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    if collapsed.is_empty() {
        return "Upstream exchange error".to_owned();
    }

    let mut truncated: String = collapsed.chars().take(MAX_SAFE_UPSTREAM_CHARS).collect();
    if collapsed.chars().count() > MAX_SAFE_UPSTREAM_CHARS {
        truncated.push_str("...");
    }
    truncated
}

#[cfg(test)]
mod tests {
    use super::{ExchangeError, sanitize_upstream_message};

    #[test]
    fn sanitize_upstream_message_strips_urls_headers_credentials_and_html() {
        let raw = "Upstream failed at https://fapi.binance.com/fapi/v1/order?signature=deadbeef with X-MBX-APIKEY: secret123 and api_secret=xyz";
        let safe = sanitize_upstream_message(raw);
        assert!(!safe.contains("fapi.binance.com"));
        assert!(!safe.contains("deadbeef"));
        assert!(!safe.contains("secret123"));
        assert!(!safe.contains("xyz"));
        assert!(safe.contains("[redacted-url]"));
        assert!(safe.contains("[redacted]"));

        assert_eq!(
            sanitize_upstream_message("<html><body><h1>502 Bad Gateway</h1></body></html>"),
            "Unexpected upstream response"
        );
    }

    #[test]
    fn user_summary_hides_raw_transport_and_unavailable_bodies() {
        let err = ExchangeError::UpstreamUnavailable(502, "https://internal.proxy:8443 secret=abc".to_owned());
        assert_eq!(err.user_summary(), "Exchange service unavailable (HTTP 502)");

        let net = ExchangeError::NetworkTimeoutOrTransport("connect https://10.0.0.5:8080 failed".to_owned());
        assert_eq!(net.user_summary(), "Exchange network timeout or transport error");
    }
}
