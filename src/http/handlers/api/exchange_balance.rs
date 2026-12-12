use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::actions::exchange_balance::{self, ExchangeBalanceError, ExchangeBalanceRequest};
use crate::exchange::{ConnectorRegistry, ExchangeError};
use crate::http::envelope::{ApiErrorDetail, ApiResponse};
use crate::http::middleware::TraceId;
use crate::models::User;

#[laravel::query]
pub struct ExchangeBalanceQuery {
    pub exchange_account_id: Option<String>,
    pub period: Option<String>,
    pub refresh: Option<bool>,
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    registry: Inject<ConnectorRegistry>,
    Query(query): Query<ExchangeBalanceQuery>,
) -> laravel::Result<Response> {
    let request = ExchangeBalanceRequest {
        exchange_account_id: query.exchange_account_id,
        period: query.period,
        refresh: query.refresh.unwrap_or(false),
    };

    match exchange_balance::get_balance_with_registry(user.id, request, &registry).await {
        Ok(dto) => Ok(ApiResponse::ok(dto, trace_id.0)),
        Err(err) => map_balance_error(err, user.id, &trace_id.0),
    }
}

fn map_balance_error(err: ExchangeBalanceError, user_id: u64, trace_id: &str) -> laravel::Result<Response> {
    match err {
        ExchangeBalanceError::InvalidAccountId => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_EXCHANGE_ACCOUNT_ID",
            "exchange_account_id must be a valid UUID.",
            vec![ApiErrorDetail::new(
                Some("exchange_account_id"),
                Some("INVALID_UUID"),
                "Invalid UUID format.",
            )],
            trace_id,
        )),
        ExchangeBalanceError::InvalidPeriod => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_PERIOD",
            "period must be one of: 24h, 7d, 30d.",
            vec![ApiErrorDetail::new(
                Some("period"),
                Some("INVALID_PERIOD"),
                "Allowed periods: 24h, 7d, 30d.",
            )],
            trace_id,
        )),
        ExchangeBalanceError::AccountNotFound => Ok(ApiResponse::error(
            StatusCode::NOT_FOUND,
            "EXCHANGE_ACCOUNT_NOT_FOUND",
            "Exchange account not found or inactive.",
            vec![],
            trace_id,
        )),
        ExchangeBalanceError::MissingCredentials(_) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "MISSING_CREDENTIALS",
            "Exchange account credentials are missing.",
            vec![],
            trace_id,
        )),
        ExchangeBalanceError::Exchange(
            ExchangeError::AuthenticationFailed
            | ExchangeError::WithdrawalPermissionForbidden
            | ExchangeError::TradingPermissionMissing,
        ) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "EXCHANGE_AUTHENTICATION_FAILED",
            "Exchange API authentication failed. Please verify your exchange credentials.",
            vec![],
            trace_id,
        )),
        ExchangeBalanceError::Exchange(ExchangeError::RateLimited { .. }) => Ok(ApiResponse::error(
            StatusCode::TOO_MANY_REQUESTS,
            "EXCHANGE_RATE_LIMITED",
            "Exchange API rate limit reached. Please retry shortly.",
            vec![],
            trace_id,
        )),
        ExchangeBalanceError::Exchange(ExchangeError::UnsupportedProvider(_)) => Ok(ApiResponse::error(
            StatusCode::BAD_REQUEST,
            "EXCHANGE_PROVIDER_UNSUPPORTED",
            "Unsupported exchange provider.",
            vec![],
            trace_id,
        )),
        ExchangeBalanceError::Exchange(upstream) => {
            tracing::warn!(user_id, trace_id, error = %upstream, "Upstream exchange error fetching balance");
            Ok(ApiResponse::error(
                StatusCode::BAD_GATEWAY,
                "EXCHANGE_UPSTREAM_ERROR",
                "Failed to fetch live balance from upstream exchange.",
                vec![],
                trace_id,
            ))
        }
        ExchangeBalanceError::Vault(_) => {
            tracing::error!(user_id, trace_id, "Vault decryption failed fetching exchange balance");
            Ok(ApiResponse::error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "CREDENTIAL_VAULT_ERROR",
                "Failed decrypting exchange account credentials.",
                vec![],
                trace_id,
            ))
        }
        ExchangeBalanceError::Laravel(inner) => Err(inner),
    }
}
