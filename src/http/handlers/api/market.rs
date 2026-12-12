use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::market_data;
use crate::http::envelope::ApiResponse;
use crate::http::middleware::TraceId;
use crate::models::User;

#[laravel::query]
pub struct MarketFilters {
    pub instrument_id: Option<i32>,
    #[validate(max_length(64))]
    pub symbol: Option<String>,
    pub limit: Option<i64>,
}

pub async fn funding_rates(
    _auth: Authenticated<User>,
    trace_id: TraceId,
    Query(query): Query<MarketFilters>,
) -> laravel::Result<Response> {
    let rates = market_data::list_funding_rates(query.instrument_id, query.symbol.as_deref(), query.limit).await?;

    Ok(ApiResponse::ok(json!({ "funding_rates": rates }), trace_id.0))
}

pub async fn open_interest(
    _auth: Authenticated<User>,
    trace_id: TraceId,
    Query(query): Query<MarketFilters>,
) -> laravel::Result<Response> {
    let points = market_data::list_open_interest(query.instrument_id, query.symbol.as_deref(), query.limit).await?;

    Ok(ApiResponse::ok(json!({ "open_interest": points }), trace_id.0))
}

pub async fn issues(
    _auth: Authenticated<User>,
    trace_id: TraceId,
    Query(query): Query<MarketFilters>,
) -> laravel::Result<Response> {
    let issues = market_data::list_issues(query.instrument_id, query.limit).await?;

    Ok(ApiResponse::ok(json!({ "issues": issues }), trace_id.0))
}
