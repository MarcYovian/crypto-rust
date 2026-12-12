use laravel::prelude::*;
use serde_json::json;

use crate::actions::lifecycle;
use crate::exchange::registry::ConnectorRegistry;
use crate::exchange::types::NormalizedStreamEvent;
use crate::http::envelope::{ApiErrorDetail, ApiResponse};
use crate::http::handlers::api::trades;
use crate::http::middleware::TraceId;

pub async fn stream_events(trace_id: TraceId, request: Request) -> laravel::Result<Response> {
    let Some(bytes) = request.content().filter(|b| !b.is_empty()) else {
        return Ok(ApiResponse::error(
            StatusCode::BAD_REQUEST,
            "INVALID_STREAM_EVENT",
            "Request body is empty or missing.",
            vec![],
            trace_id.0,
        ));
    };

    let event = match serde_json::from_slice::<NormalizedStreamEvent>(bytes) {
        Ok(event) => event,
        Err(err) => {
            let detail = ApiErrorDetail::new(None::<String>, Some("INVALID_STREAM_EVENT"), err.to_string());
            return Ok(ApiResponse::error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "INVALID_STREAM_EVENT",
                "Failed to deserialize normalized stream event payload.",
                vec![detail],
                trace_id.0,
            ));
        }
    };

    match lifecycle::handle_stream_event(event, &ConnectorRegistry::new()).await {
        Ok(trade) => Ok(ApiResponse::ok(
            json!({
                "processed": true,
                "trade_id": trade.as_ref().map(|t| t.id),
                "trade_status": trade.as_ref().map(|t| t.status.as_str()),
            }),
            trace_id.0,
        )),
        Err(err) => trades::map_lifecycle_error(err, &trace_id.0),
    }
}
