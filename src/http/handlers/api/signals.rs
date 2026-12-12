use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::Valid;

use crate::actions::signals::{self, ParseSignalInput};
use crate::exchange::registry::ConnectorRegistry;
use crate::http::envelope::{ApiErrorDetail, ApiResponse};
use crate::http::middleware::TraceId;
use crate::models::User;

#[laravel::input]
#[derive(Debug)]
#[validate(authenticated)]
pub struct ParseSignalRequest {
    #[validate(required, max_length(8192))]
    pub raw_message: String,
    pub exchange_account_id: Option<Uuid>,
    #[validate(max_length(128))]
    pub channel_source: Option<String>,
    pub create_trade: Option<bool>,
}

#[laravel::query]
pub struct SignalListQuery {
    pub validation_status: Option<String>,
    #[default = 1]
    #[validate(min_value(1))]
    pub page: u64,
    #[default = 20]
    #[validate(between(1, 100))]
    pub limit: u64,
}

pub async fn parse(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Valid(form): Valid<ParseSignalRequest>,
) -> laravel::Result<Response> {
    let input = ParseSignalInput {
        raw_message: form.raw_message,
        exchange_account_id: form.exchange_account_id,
        channel_source: form.channel_source,
        create_trade: form.create_trade,
    };

    match signals::parse_and_persist_signal(&user, input, &ConnectorRegistry::new()).await? {
        Ok(dto) => Ok(ApiResponse::created(dto, trace_id.0)),
        Err(failure) => {
            let details = vec![ApiErrorDetail::new(
                failure.detail_field,
                Some(failure.code),
                failure.message.clone(),
            )];
            Ok(ApiResponse::error(
                StatusCode::UNPROCESSABLE_ENTITY,
                failure.code,
                failure.message,
                details,
                trace_id.0,
            ))
        }
    }
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Query(query): Query<SignalListQuery>,
) -> laravel::Result<Response> {
    let (items, pagination) =
        signals::list_for_user(user.id, query.validation_status.as_deref(), query.page, query.limit).await?;

    Ok(ApiResponse::ok_paginated(items, pagination, trace_id.0))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    let dto = signals::find_detail_for_user(&user, id).await?;

    Ok(ApiResponse::ok(dto, trace_id.0))
}
