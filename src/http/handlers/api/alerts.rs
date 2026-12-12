use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::Valid;
use serde_json::json;

use crate::actions::alerts::{self, CreatePriceAlertRequest, UpdatePriceAlertRequest};
use crate::http::envelope::ApiResponse;
use crate::http::middleware::TraceId;
use crate::models::{PriceAlert, PriceAlertPolicy, User};

#[laravel::query]
pub struct AlertsQuery {
    pub instrument_id: Option<i32>,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Query(query): Query<AlertsQuery>,
) -> laravel::Result<Response> {
    let list = alerts::list_alerts(user.id, query.instrument_id).await?;

    Ok(ApiResponse::ok(list, trace_id.0))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Valid(form): Valid<CreatePriceAlertRequest>,
) -> laravel::Result<Response> {
    let alert = alerts::create_alert(&user, form).await?;

    Ok(ApiResponse::created(alert, trace_id.0))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
    Valid(form): Valid<UpdatePriceAlertRequest>,
) -> laravel::Result<Response> {
    let alert = PriceAlert::find_or_fail(id).await?;
    user.authorize(PriceAlertPolicy::update, &alert).await?;

    let updated = alerts::update_alert(alert, form).await?;

    Ok(ApiResponse::ok(updated, trace_id.0))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    let alert = PriceAlert::find_or_fail(id).await?;
    user.authorize(PriceAlertPolicy::delete, &alert).await?;

    alerts::delete_alert(alert).await?;

    Ok(ApiResponse::ok(json!({ "deleted": true }), trace_id.0))
}
