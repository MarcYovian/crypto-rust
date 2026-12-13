use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::validation::Valid;

use crate::actions::risk::{self, RiskActionError};
use crate::http::handlers::risk::ResetCircuitBreakerRequest;
use crate::models::User;

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<ResetCircuitBreakerRequest>,
) -> laravel::Result<Redirect> {
    match risk::reset_circuit_breaker(&user, form.exchange_account_id, form.confirm, form.reason).await {
        Ok(_) => Ok(Redirect::back().with("success", "Circuit breaker reset successfully.")),
        Err(RiskActionError::DuplicateResetInProgress) => {
            Ok(Redirect::back().with("error", "A circuit breaker reset is already in progress. Please wait."))
        }
        Err(RiskActionError::CircuitBreakerActive) => {
            Ok(Redirect::back().with("error", "Trading is paused because the circuit breaker is active."))
        }
        Err(RiskActionError::BotPaused) => {
            Ok(Redirect::back().with("error", "Trading bot is currently paused in your profile settings."))
        }
        Err(RiskActionError::MaxConcurrentTradesReached { active, limit }) => Ok(Redirect::back().with(
            "error",
            format!("Maximum concurrent active trades limit ({limit}) reached ({active} active)."),
        )),
        Err(RiskActionError::Laravel(err)) => Err(err),
    }
}
