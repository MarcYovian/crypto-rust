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
}
