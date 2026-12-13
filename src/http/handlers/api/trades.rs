use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::str::Uuid;

use crate::actions::execution::{self, ExecutionError};
use crate::actions::lifecycle::{self, LifecycleError};
use crate::actions::risk::RiskActionError;
use crate::actions::trades;
use crate::exchange::errors::{ExchangeError, sanitize_upstream_message};
use crate::exchange::registry::ConnectorRegistry;
use crate::http::envelope::{ApiErrorDetail, ApiResponse};
use crate::http::middleware::TraceId;
use crate::models::User;
use crate::services::position_sizer::PositionSizerError;

#[laravel::query]
pub struct TradeListQuery {
    pub status: Option<String>,
    pub instrument_id: Option<i32>,
    #[default = false]
    pub include_targets: bool,
    #[default = 1]
    #[validate(min_value(1))]
    pub page: u64,
    #[default = 20]
    #[validate(between(1, 100))]
    pub limit: u64,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Query(query): Query<TradeListQuery>,
) -> laravel::Result<Response> {
    let (items, pagination) = trades::list_for_user(
        user.id,
        query.status.as_deref(),
        query.instrument_id,
        query.include_targets,
        query.page,
        query.limit,
    )
    .await?;

    Ok(ApiResponse::ok_paginated(items, pagination, trace_id.0))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    let dto = trades::find_detail_for_user(&user, id).await?;

    Ok(ApiResponse::ok(dto, trace_id.0))
}

pub async fn approve(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    match execution::approve_and_execute_trade(&user, id, &ConnectorRegistry::new()).await {
        Ok(trade) => Ok(ApiResponse::ok(
            trades::find_detail_for_user(&user, trade.id).await?,
            trace_id.0,
        )),
        Err(err) => map_execution_error(err, &trace_id.0),
    }
}

pub async fn reject(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    match execution::reject_trade(&user, id).await {
        Ok(trade) => Ok(ApiResponse::ok(
            trades::find_detail_for_user(&user, trade.id).await?,
            trace_id.0,
        )),
        Err(err) => map_execution_error(err, &trace_id.0),
    }
}

pub async fn emergency_close(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    match lifecycle::emergency_close_trade(&user, id, &ConnectorRegistry::new()).await {
        Ok(trade) => Ok(ApiResponse::ok(
            trades::find_detail_for_user(&user, trade.id).await?,
            trace_id.0,
        )),
        Err(err) => map_lifecycle_error(err, &trace_id.0),
    }
}

pub(crate) fn map_execution_error(err: ExecutionError, trace_id: &str) -> laravel::Result<Response> {
    match err {
        ExecutionError::Risk(RiskActionError::CircuitBreakerActive) => Ok(ApiResponse::error(
            StatusCode::FORBIDDEN,
            "CIRCUIT_BREAKER_ACTIVE",
            "Trading is paused because the circuit breaker is active.",
            vec![],
            trace_id,
        )),
        ExecutionError::Risk(RiskActionError::BotPaused) => Ok(ApiResponse::error(
            StatusCode::FORBIDDEN,
            "BOT_PAUSED",
            "Trading bot is currently paused in your profile settings.",
            vec![],
            trace_id,
        )),
        ExecutionError::Risk(RiskActionError::MaxConcurrentTradesReached { active, limit }) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "MAX_CONCURRENT_TRADES_REACHED",
            format!("Maximum concurrent active trades limit ({limit}) reached ({active} active)."),
            vec![],
            trace_id,
        )),
        ExecutionError::Risk(RiskActionError::DuplicateResetInProgress) | ExecutionError::DuplicateActionInProgress => {
            Ok(ApiResponse::error(
                StatusCode::CONFLICT,
                "DUPLICATE_ACTION_IN_PROGRESS",
                "A trade approval or rejection action is already in progress.",
                vec![],
                trace_id,
            ))
        }
        ExecutionError::Risk(RiskActionError::Laravel(inner)) | ExecutionError::Laravel(inner) => Err(inner),
        ExecutionError::Exchange(ExchangeError::PositionModeConflict { message, .. })
        | ExecutionError::PositionSizer(PositionSizerError::Exchange(ExchangeError::PositionModeConflict {
            message,
            ..
        })) => Ok(ApiResponse::error(
            StatusCode::CONFLICT,
            "POSITION_MODE_CONFLICT",
            sanitize_upstream_message(&message),
            vec![],
            trace_id,
        )),
        ExecutionError::AntiFomoTriggered {
            reason,
            adverse_deviation_pct,
        } => {
            let msg = format!("Anti-FOMO guard aborted execution ({reason:?}, deviation {adverse_deviation_pct}%).");
            let detail = ApiErrorDetail::new(Some("adverse_deviation_pct"), Some("ANTI_FOMO_TRIGGERED"), msg.clone());
            Ok(ApiResponse::error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "ANTI_FOMO_TRIGGERED",
                msg,
                vec![detail],
                trace_id,
            ))
        }
        ExecutionError::PositionSizer(PositionSizerError::InsufficientMargin { .. })
        | ExecutionError::Exchange(ExchangeError::InsufficientMargin { .. }) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INSUFFICIENT_MARGIN",
            sanitize_upstream_message(&err.to_string()),
            vec![],
            trace_id,
        )),
        ExecutionError::PositionSizer(
            PositionSizerError::FilterViolation { .. } | PositionSizerError::ZeroLotSize { .. },
        )
        | ExecutionError::Exchange(ExchangeError::FilterViolation { .. }) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "EXCHANGE_FILTER_VIOLATION",
            sanitize_upstream_message(&err.to_string()),
            vec![],
            trace_id,
        )),
        ExecutionError::Exchange(ExchangeError::ImmediateTriggerRejected { .. }) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "IMMEDIATE_TRIGGER_WOULD_EXECUTE",
            sanitize_upstream_message(&err.to_string()),
            vec![],
            trace_id,
        )),
        ExecutionError::Exchange(ExchangeError::AlgoOrderRejected { .. }) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "EXCHANGE_ALGO_REJECTED",
            sanitize_upstream_message(&err.to_string()),
            vec![],
            trace_id,
        )),
        ExecutionError::BracketDeploymentFailed(msg) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "BRACKET_DEPLOYMENT_FAILED",
            sanitize_upstream_message(&msg),
            vec![],
            trace_id,
        )),
        ExecutionError::ApprovalExpired => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "APPROVAL_EXPIRED",
            "Trade approval window has expired.",
            vec![],
            trace_id,
        )),
        ExecutionError::InvalidTradeState { .. } => Ok(ApiResponse::error(
            StatusCode::CONFLICT,
            "INVALID_TRADE_STATE",
            err.to_string(),
            vec![],
            trace_id,
        )),
        ExecutionError::MissingCredentials(_) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "MISSING_CREDENTIALS",
            err.to_string(),
            vec![],
            trace_id,
        )),
        ExecutionError::InvalidInput(_)
        | ExecutionError::AntiFomo(_)
        | ExecutionError::Deviation(_)
        | ExecutionError::PositionSizer(PositionSizerError::InvalidInput(_)) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_EXECUTION_INPUT",
            err.to_string(),
            vec![],
            trace_id,
        )),
        ExecutionError::Exchange(ref ex) | ExecutionError::PositionSizer(PositionSizerError::Exchange(ref ex)) => {
            map_exchange_error(ex, trace_id)
        }
        ExecutionError::Vault(_) => Ok(ApiResponse::error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "CREDENTIAL_VAULT_ERROR",
            "Failed decrypting exchange account credentials.",
            vec![],
            trace_id,
        )),
    }
}

pub(crate) fn map_lifecycle_error(err: LifecycleError, trace_id: &str) -> laravel::Result<Response> {
    match err {
        LifecycleError::LockBusy => Ok(ApiResponse::error(
            StatusCode::CONFLICT,
            "DUPLICATE_ACTION_IN_PROGRESS",
            "Trade lifecycle lock is currently busy.",
            vec![],
            trace_id,
        )),
        LifecycleError::InvalidTradeState { .. } => Ok(ApiResponse::error(
            StatusCode::CONFLICT,
            "INVALID_TRADE_STATE",
            err.to_string(),
            vec![],
            trace_id,
        )),
        LifecycleError::TargetNotFound { .. } => Ok(ApiResponse::error(
            StatusCode::NOT_FOUND,
            "TARGET_NOT_FOUND",
            err.to_string(),
            vec![],
            trace_id,
        )),
        LifecycleError::BracketDeploymentFailed(msg) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "BRACKET_DEPLOYMENT_FAILED",
            sanitize_upstream_message(&msg),
            vec![],
            trace_id,
        )),
        LifecycleError::Execution(exec_err) => map_execution_error(exec_err, trace_id),
        LifecycleError::Exchange(ref ex) => map_exchange_error(ex, trace_id),
        LifecycleError::Risk(RiskActionError::CircuitBreakerActive) => Ok(ApiResponse::error(
            StatusCode::FORBIDDEN,
            "CIRCUIT_BREAKER_ACTIVE",
            "Trading is paused because the circuit breaker is active.",
            vec![],
            trace_id,
        )),
        LifecycleError::Risk(RiskActionError::BotPaused) => Ok(ApiResponse::error(
            StatusCode::FORBIDDEN,
            "BOT_PAUSED",
            "Trading bot is currently paused in your profile settings.",
            vec![],
            trace_id,
        )),
        LifecycleError::Risk(RiskActionError::MaxConcurrentTradesReached { active, limit }) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "MAX_CONCURRENT_TRADES_REACHED",
            format!("Maximum concurrent active trades limit ({limit}) reached ({active} active)."),
            vec![],
            trace_id,
        )),
        LifecycleError::Risk(RiskActionError::DuplicateResetInProgress) => Ok(ApiResponse::error(
            StatusCode::CONFLICT,
            "DUPLICATE_ACTION_IN_PROGRESS",
            "A risk reset action is already in progress.",
            vec![],
            trace_id,
        )),
        LifecycleError::Risk(RiskActionError::Laravel(inner)) | LifecycleError::Laravel(inner) => Err(inner),
    }
}

fn map_exchange_error(err: &ExchangeError, trace_id: &str) -> laravel::Result<Response> {
    let message = err.user_summary();
    match err {
        ExchangeError::AuthenticationFailed
        | ExchangeError::WithdrawalPermissionForbidden
        | ExchangeError::TradingPermissionMissing => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "EXCHANGE_AUTHENTICATION_FAILED",
            message,
            vec![],
            trace_id,
        )),
        ExchangeError::UnsupportedProvider(_) => Ok(ApiResponse::error(
            StatusCode::BAD_REQUEST,
            "EXCHANGE_PROVIDER_UNSUPPORTED",
            message,
            vec![],
            trace_id,
        )),
        ExchangeError::SymbolNotFound(_) | ExchangeError::OrderNotFound => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "EXCHANGE_RESOURCE_NOT_FOUND",
            message,
            vec![],
            trace_id,
        )),
        ExchangeError::RateLimited { .. } => Ok(ApiResponse::error(
            StatusCode::TOO_MANY_REQUESTS,
            "EXCHANGE_RATE_LIMITED",
            message,
            vec![],
            trace_id,
        )),
        _ => Ok(ApiResponse::error(
            StatusCode::BAD_GATEWAY,
            "EXCHANGE_UPSTREAM_ERROR",
            message,
            vec![],
            trace_id,
        )),
    }
}
