use std::str::FromStr;

use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::json;

use crate::actions::lifecycle;
use crate::exchange::registry::ConnectorRegistry;
use crate::exchange::types::NormalizedStreamEvent;
use crate::http::envelope::{ApiErrorDetail, ApiResponse};
use crate::http::handlers::api::trades;
use crate::http::middleware::TraceId;

pub async fn stream_events(trace_id: TraceId, request: Request) -> laravel::Result<Response> {
    let header_account_id = request.header("x-exchange-account-id").map(str::to_owned);
    let Some(bytes) = request.content().filter(|b| !b.is_empty()) else {
        return Ok(ApiResponse::error(
            StatusCode::BAD_REQUEST,
            "INVALID_STREAM_EVENT",
            "Request body is empty or missing.",
            vec![],
            trace_id.0,
        ));
    };

    let mut payload: serde_json::Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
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

    let mut exchange_account_id: Option<Uuid> = None;
    if let Some(obj) = payload.as_object_mut()
        && let Some(raw_id) = obj.remove("exchange_account_id")
        && !raw_id.is_null()
    {
        let Some(raw_str) = raw_id.as_str() else {
            return Ok(invalid_account_id_response(
                trace_id.0,
                "exchange_account_id must be a UUID string.",
            ));
        };
        match Uuid::from_str(raw_str.trim()) {
            Ok(id) => exchange_account_id = Some(id),
            Err(err) => return Ok(invalid_account_id_response(trace_id.0, err.to_string())),
        }
    }

    if exchange_account_id.is_none()
        && let Some(raw_header) = header_account_id.as_deref().map(str::trim).filter(|s| !s.is_empty())
    {
        match Uuid::from_str(raw_header) {
            Ok(id) => exchange_account_id = Some(id),
            Err(err) => return Ok(invalid_account_id_response(trace_id.0, err.to_string())),
        }
    }

    let event_value = if let Some(obj) = payload.as_object_mut()
        && let Some(inner) = obj.remove("event")
    {
        inner
    } else {
        payload
    };

    let event = match serde_json::from_value::<NormalizedStreamEvent>(event_value) {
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

    if matches!(event, NormalizedStreamEvent::OrderUpdate { .. })
        && exchange_account_id.is_none()
        && is_production_env()
    {
        let detail = ApiErrorDetail::new(
            Some("exchange_account_id"),
            Some("EXCHANGE_ACCOUNT_ID_REQUIRED"),
            "exchange_account_id is required for OrderUpdate events in production.",
        );
        return Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "EXCHANGE_ACCOUNT_ID_REQUIRED",
            "exchange_account_id is required for OrderUpdate events in production.",
            vec![detail],
            trace_id.0,
        ));
    }

    match lifecycle::handle_stream_event_for_account(exchange_account_id, event, &ConnectorRegistry::new()).await {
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

fn invalid_account_id_response(trace_id: String, msg: impl Into<String>) -> Response {
    let msg = msg.into();
    let detail = ApiErrorDetail::new(
        Some("exchange_account_id"),
        Some("INVALID_EXCHANGE_ACCOUNT_ID"),
        msg.clone(),
    );
    ApiResponse::error(
        StatusCode::UNPROCESSABLE_ENTITY,
        "INVALID_EXCHANGE_ACCOUNT_ID",
        msg,
        vec![detail],
        trace_id,
    )
}

fn is_production_env() -> bool {
    std::env::var("APP_ENV").is_ok_and(|value| value.eq_ignore_ascii_case("production"))
}
