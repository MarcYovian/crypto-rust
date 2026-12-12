use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::Valid;
use serde_json::json;

use crate::actions::drawings::{self, CreateDrawingRequest, UpdateDrawingRequest};
use crate::http::envelope::ApiResponse;
use crate::http::middleware::TraceId;
use crate::models::{ChartDrawing, ChartDrawingPolicy, User};

#[laravel::query]
pub struct DrawingsQuery {
    pub instrument_id: i32,
    pub layout_id: Option<Uuid>,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Query(query): Query<DrawingsQuery>,
) -> laravel::Result<Response> {
    let list = drawings::list_drawings(user.id, query.instrument_id, query.layout_id).await?;

    Ok(ApiResponse::ok(list, trace_id.0))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Valid(form): Valid<CreateDrawingRequest>,
) -> laravel::Result<Response> {
    let drawing = drawings::create_drawing(&user, form).await?;

    Ok(ApiResponse::created(drawing, trace_id.0))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
    Valid(form): Valid<UpdateDrawingRequest>,
) -> laravel::Result<Response> {
    let drawing = ChartDrawing::find_or_fail(id).await?;
    user.authorize(ChartDrawingPolicy::update, &drawing).await?;

    let updated = drawings::update_drawing(drawing, form).await?;

    Ok(ApiResponse::ok(updated, trace_id.0))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    let drawing = ChartDrawing::find_or_fail(id).await?;
    user.authorize(ChartDrawingPolicy::delete, &drawing).await?;

    drawings::delete_drawing(drawing).await?;

    Ok(ApiResponse::ok(json!({ "deleted": true }), trace_id.0))
}

pub async fn clear(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Query(query): Query<DrawingsQuery>,
) -> laravel::Result<Response> {
    let deleted_count = drawings::clear_drawings(user.id, query.instrument_id, query.layout_id).await?;

    Ok(ApiResponse::ok(json!({ "deleted_count": deleted_count }), trace_id.0))
}
