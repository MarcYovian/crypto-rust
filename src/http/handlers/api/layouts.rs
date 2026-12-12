use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::Valid;
use serde_json::json;

use crate::actions::layouts::{self, SaveLayoutRequest};
use crate::http::envelope::ApiResponse;
use crate::http::middleware::TraceId;
use crate::models::{ChartLayout, ChartLayoutPolicy, User};

pub async fn index(Authenticated(user): Authenticated<User>, trace_id: TraceId) -> laravel::Result<Response> {
    let layouts = layouts::list_for_user(user.id).await?;

    Ok(ApiResponse::ok(
        json!({
            "layouts": layouts,
        }),
        trace_id.0,
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Valid(form): Valid<SaveLayoutRequest>,
) -> laravel::Result<Response> {
    let layout = layouts::create(&user, form).await?;

    Ok(ApiResponse::created(
        json!({
            "layout": layout,
        }),
        trace_id.0,
    ))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    let layout = ChartLayout::find_or_fail(id).await?;
    user.authorize(ChartLayoutPolicy::view, &layout).await?;

    let layout = layouts::find_with_indicators(id).await?.or_abort(404)?;

    Ok(ApiResponse::ok(
        json!({
            "layout": layout,
        }),
        trace_id.0,
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
    Valid(form): Valid<SaveLayoutRequest>,
) -> laravel::Result<Response> {
    let layout = ChartLayout::find_or_fail(id).await?;
    user.authorize(ChartLayoutPolicy::update, &layout).await?;

    let layout = layouts::update(layout, form).await?;

    Ok(ApiResponse::ok(
        json!({
            "layout": layout,
        }),
        trace_id.0,
    ))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    let layout = ChartLayout::find_or_fail(id).await?;
    user.authorize(ChartLayoutPolicy::delete, &layout).await?;

    layouts::delete(layout).await?;

    Ok(ApiResponse::ok(
        json!({
            "deleted": true,
            "id": id,
        }),
        trace_id.0,
    ))
}
