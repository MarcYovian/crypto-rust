use std::str::FromStr;

use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::{candles, instruments};
use crate::http::envelope::{ApiErrorDetail, ApiResponse};
use crate::http::middleware::TraceId;
use crate::models::User;
use crate::services::kline_aggregator::ChartTimeframe;

#[laravel::query]
pub struct CandlesQuery {
    pub instrument_id: i32,
    pub tf: String,
    pub to: Option<i64>,
    pub limit: Option<i64>,
}

pub async fn index(
    _auth: Authenticated<User>,
    trace_id: TraceId,
    Query(query): Query<CandlesQuery>,
) -> laravel::Result<Response> {
    let Ok(tf) = ChartTimeframe::from_str(query.tf.trim()) else {
        return Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_TIMEFRAME",
            format!("Unsupported timeframe `{}`.", query.tf),
            vec![ApiErrorDetail::new(
                Some("tf"),
                Some("INVALID_TIMEFRAME"),
                "Timeframe must be one of: 1m, 3m, 5m, 15m, 30m, 1h, 2h, 4h, 1d, 1w.",
            )],
            trace_id.0,
        ));
    };

    let Some(instrument) = instruments::find_active_by_id(query.instrument_id).await? else {
        return Ok(ApiResponse::error(
            StatusCode::NOT_FOUND,
            "INSTRUMENT_NOT_FOUND",
            "Instrument not found or inactive.",
            vec![],
            trace_id.0,
        ));
    };

    let limit = query.limit.unwrap_or(500).clamp(1, 1000);
    let bars = candles::load_bars(&instrument, tf, query.to, limit).await?;

    Ok(ApiResponse::ok(
        json!({
            "instrument_id": instrument.id,
            "ticker": instrument.ticker,
            "tf": tf.as_str(),
            "candles": bars,
        }),
        trace_id.0,
    ))
}
