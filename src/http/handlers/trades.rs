use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::json;

use crate::actions::credentials;
use crate::actions::execution::{self, ExecutionError};
use crate::actions::lifecycle::{self, LifecycleError};
use crate::actions::risk::RiskActionError;
use crate::actions::trades;
use crate::exchange::errors::sanitize_upstream_message;
use crate::exchange::registry::ConnectorRegistry;
use crate::models::User;
use crate::services::position_sizer::PositionSizerError;

#[laravel::query]
pub struct TradesQuery {
    pub status: Option<String>,
    #[default = 1]
    #[validate(min_value(1))]
    pub page: u64,
    #[default = 20]
    #[validate(between(1, 100))]
    pub limit: u64,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<TradesQuery>,
) -> laravel::Result<Page> {
    let normalized_status = query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL"))
        .map(str::to_ascii_uppercase);

    let (trades, pagination) = trades::list_for_user(
        user.id,
        normalized_status.as_deref(),
        None,
        false,
        query.page,
        query.limit,
    )
    .await?;
    let exchange_accounts = credentials::list_for_user(user.id).await?;

    Ok(inertia::render(
        "Trades/Index",
        props! {
            trades => trades,
            pagination => pagination,
            exchange_accounts => exchange_accounts,
            filters => json!({ "status": normalized_status }),
        },
    ))
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Page> {
    let trade = trades::find_detail_for_user(&user, id).await?;
    let exchange_account = credentials::find_summary_for_user(user.id, trade.exchange_account_id)
        .await?
        .or_abort(404)?;

    Ok(inertia::render(
        "Trades/Show",
        props! {
            trade => trade,
            exchange_account => exchange_account,
        },
    ))
}

pub async fn approve(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Redirect> {
    match execution::approve_and_execute_trade(&user, id, &ConnectorRegistry::new()).await {
        Ok(_) => Ok(Redirect::back().with("success", "Trade approved and executed.")),
        Err(err) => Ok(Redirect::back().with("error", execution_error_message(err)?)),
    }
}

pub async fn reject(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Redirect> {
    match execution::reject_trade(&user, id).await {
        Ok(_) => Ok(Redirect::back().with("success", "Trade rejected.")),
        Err(err) => Ok(Redirect::back().with("error", execution_error_message(err)?)),
    }
}

pub async fn emergency_close(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
) -> laravel::Result<Redirect> {
    match lifecycle::emergency_close_trade(&user, id, &ConnectorRegistry::new()).await {
        Ok(_) => Ok(Redirect::back().with("success", "Trade emergency closed.")),
        Err(err) => Ok(Redirect::back().with("error", lifecycle_error_message(err)?)),
    }
}

fn execution_error_message(err: ExecutionError) -> laravel::Result<String> {
    match err {
        ExecutionError::Laravel(inner) | ExecutionError::Risk(RiskActionError::Laravel(inner)) => Err(inner),
        ExecutionError::Vault(_) => Ok("Failed decrypting exchange account credentials.".to_owned()),
        ExecutionError::Exchange(ex) | ExecutionError::PositionSizer(PositionSizerError::Exchange(ex)) => {
            Ok(ex.user_summary())
        }
        ExecutionError::BracketDeploymentFailed(msg) => Ok(format!(
            "Bracket order deployment failed: {}",
            sanitize_upstream_message(&msg)
        )),
        ExecutionError::InvalidInput(msg) => {
            Ok(format!("Invalid execution input: {}", sanitize_upstream_message(&msg)))
        }
        other => Ok(sanitize_upstream_message(&other.to_string())),
    }
}

fn lifecycle_error_message(err: LifecycleError) -> laravel::Result<String> {
    match err {
        LifecycleError::Laravel(inner) | LifecycleError::Risk(RiskActionError::Laravel(inner)) => Err(inner),
        LifecycleError::Execution(exec_err) => execution_error_message(exec_err),
        LifecycleError::Exchange(ex) => Ok(ex.user_summary()),
        LifecycleError::BracketDeploymentFailed(msg) => Ok(format!(
            "Bracket order deployment failed: {}",
            sanitize_upstream_message(&msg)
        )),
        other => Ok(sanitize_upstream_message(&other.to_string())),
    }
}
