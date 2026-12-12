use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::{instrument_stats, instruments};
use crate::http::envelope::ApiResponse;
use crate::http::middleware::TraceId;
use crate::models::User;

#[laravel::query]
pub struct InstrumentFilters {
    #[validate(max_length(64))]
    pub q: Option<String>,
    #[default]
    pub all: bool,
}

pub async fn index(
    _auth: Authenticated<User>,
    trace_id: TraceId,
    Query(query): Query<InstrumentFilters>,
) -> laravel::Result<Response> {
    let instruments = instruments::list_instruments(query.q.as_deref(), query.all).await?;

    Ok(ApiResponse::ok(
        json!({
            "instruments": instruments,
        }),
        trace_id.0,
    ))
}

pub async fn stats(
    _auth: Authenticated<User>,
    Params(id): Params<i32>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    let Some(instrument) = instruments::find_active_by_id(id).await? else {
        return Ok(ApiResponse::error(
            StatusCode::NOT_FOUND,
            "INSTRUMENT_NOT_FOUND",
            "Instrument not found or inactive.",
            vec![],
            trace_id.0,
        ));
    };

    let stats = instrument_stats::load_stats(&instrument).await?;
    Ok(ApiResponse::ok(stats, trace_id.0))
}
