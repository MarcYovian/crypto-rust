use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::Valid;
use serde_json::json;

use crate::actions::credentials;
use crate::actions::signals::{self, ParseSignalInput};
use crate::exchange::registry::ConnectorRegistry;
use crate::models::User;

#[laravel::query]
pub struct SignalsQuery {
    pub validation_status: Option<String>,
    #[default = 1]
    #[validate(min_value(1))]
    pub page: u64,
    #[default = 20]
    #[validate(between(1, 100))]
    pub limit: u64,
}

#[laravel::input]
#[derive(Debug)]
#[validate(authenticated)]
pub struct StoreSignalRequest {
    #[validate(required_without(raw_message), max_length(8192))]
    pub raw_text: Option<String>,
    #[validate(required_without(raw_text), max_length(8192))]
    pub raw_message: Option<String>,
    pub exchange_account_id: Option<Uuid>,
    #[validate(max_length(128))]
    pub channel_source: Option<String>,
    pub create_trade: Option<bool>,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<SignalsQuery>,
) -> laravel::Result<Page> {
    let normalized_status = query
        .validation_status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL"))
        .map(str::to_ascii_uppercase);

    let (signals, pagination) =
        signals::list_for_user(user.id, normalized_status.as_deref(), query.page, query.limit).await?;
    let exchange_accounts = credentials::list_for_user(user.id).await?;

    Ok(inertia::render(
        "Signals/Index",
        props! {
            signals => signals,
            pagination => pagination,
            exchange_accounts => exchange_accounts,
            filters => json!({ "validation_status": normalized_status }),
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StoreSignalRequest>,
) -> laravel::Result<Redirect> {
    let raw_message = form
        .raw_text
        .filter(|s| !s.trim().is_empty())
        .or(form.raw_message)
        .unwrap_or_default();

    let input = ParseSignalInput {
        raw_message,
        exchange_account_id: form.exchange_account_id,
        channel_source: form.channel_source,
        create_trade: form.create_trade,
    };

    match signals::parse_and_persist_signal(&user, input, &ConnectorRegistry::new()).await? {
        Ok(dto) => {
            let msg = if dto.trade_id.is_some() {
                "Signal parsed and trade queued for approval."
            } else {
                "Signal parsed successfully."
            };
            Ok(Redirect::back().with("success", msg))
        }
        Err(failure) => Ok(Redirect::back().with("error", failure.message)),
    }
}
