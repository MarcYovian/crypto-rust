use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::Valid;
use serde_json::json;

use crate::actions::risk::{self, RiskActionError};
use crate::http::envelope::ApiResponse;
use crate::http::handlers::risk::ResetCircuitBreakerRequest;
use crate::http::middleware::TraceId;
use crate::models::User;

#[laravel::query]
pub struct RiskStatusQuery {
    pub exchange_account_id: Option<Uuid>,
}

pub async fn status(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Query(query): Query<RiskStatusQuery>,
) -> laravel::Result<Response> {
    let statuses = risk::get_risk_status_for_user(user.id, query.exchange_account_id).await?;

    Ok(ApiResponse::ok(
        json!({
            "risk_statuses": statuses,
        }),
        trace_id.0,
    ))
}

pub async fn reset_circuit_breaker(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Valid(form): Valid<ResetCircuitBreakerRequest>,
) -> laravel::Result<Response> {
    match risk::reset_circuit_breaker(&user, form.exchange_account_id, form.confirm, form.reason).await {
        Ok(status) => Ok(ApiResponse::ok(
            json!({
                "risk_status": status,
                "message": "Circuit breaker reset successfully.",
            }),
            trace_id.0,
        )),
        Err(RiskActionError::DuplicateResetInProgress) => Ok(ApiResponse::error(
            StatusCode::CONFLICT,
            "DUPLICATE_ACTION_IN_PROGRESS",
            "A circuit breaker reset is already in progress for this exchange account.",
            vec![],
            trace_id.0,
        )),
        Err(RiskActionError::CircuitBreakerActive) => Ok(ApiResponse::error(
            StatusCode::FORBIDDEN,
            "CIRCUIT_BREAKER_ACTIVE",
            "Trading is paused because the circuit breaker is active.",
            vec![],
            trace_id.0,
        )),
        Err(RiskActionError::BotPaused) => Ok(ApiResponse::error(
            StatusCode::CONFLICT,
            "BOT_PAUSED",
            "Trading bot is currently paused in your profile settings.",
            vec![],
            trace_id.0,
        )),
        Err(RiskActionError::MaxConcurrentTradesReached { active, limit }) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "MAX_CONCURRENT_TRADES_REACHED",
            format!("Maximum concurrent active trades limit ({limit}) reached ({active} active)."),
            vec![],
            trace_id.0,
        )),
        Err(RiskActionError::Laravel(err)) => Err(err),
    }
}
