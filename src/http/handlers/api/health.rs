use std::time::Duration;

use laravel::db;
use laravel::prelude::*;
use laravel::redis;
use serde_json::json;

use crate::http::envelope::{ApiErrorDetail, ApiResponse};
use crate::http::middleware::TraceId;

const HEALTH_CHECK_TIMEOUT: Duration = Duration::from_secs(2);

pub async fn live(trace_id: TraceId) -> Response {
    ApiResponse::ok(
        json!({
            "status": "ok",
            "service": laravel::config().app.name,
        }),
        trace_id.0,
    )
}

pub async fn ready(trace_id: TraceId) -> Response {
    let (postgres_ok, redis_ok) = tokio::join!(check_postgres(), check_redis());

    if postgres_ok && redis_ok {
        return ApiResponse::ok(
            json!({
                "status": "ready",
                "checks": {
                    "postgres": "ok",
                    "redis": "ok",
                },
            }),
            trace_id.0,
        );
    }

    let mut details = Vec::new();
    if !postgres_ok {
        details.push(ApiErrorDetail::new(
            Some("postgres"),
            Some("dependency_unavailable"),
            "PostgreSQL readiness check failed",
        ));
    }
    if !redis_ok {
        details.push(ApiErrorDetail::new(
            Some("redis"),
            Some("dependency_unavailable"),
            "Redis readiness check failed",
        ));
    }

    ApiResponse::error(
        StatusCode::SERVICE_UNAVAILABLE,
        "SERVICE_UNAVAILABLE",
        "One or more backing services are unavailable",
        details,
        trace_id.0,
    )
}

async fn check_postgres() -> bool {
    tokio::time::timeout(HEALTH_CHECK_TIMEOUT, async { db::query!("SELECT 1").statement().await })
        .await
        .is_ok_and(|res| res.is_ok())
}

async fn check_redis() -> bool {
    tokio::time::timeout(HEALTH_CHECK_TIMEOUT, async {
        let conn = redis::default_connection()?;
        conn.command::<String>("PING").await
    })
    .await
    .is_ok_and(|res| res.is_ok())
}
