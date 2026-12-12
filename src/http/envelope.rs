use laravel::http::IntoStatusCode;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct PaginationMeta {
    pub total: u64,
    pub page: u64,
    pub limit: u64,
    pub pages: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ApiMeta {
    pub timestamp: Timestamp,
    pub trace_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pagination: Option<PaginationMeta>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ApiSuccessEnvelope<T> {
    pub success: bool,
    pub data: T,
    pub meta: ApiMeta,
}

#[derive(Clone, Debug, Serialize)]
pub struct ApiErrorDetail {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
    pub message: String,
}

impl ApiErrorDetail {
    pub fn new(field: Option<impl Into<String>>, issue: Option<impl Into<String>>, message: impl Into<String>) -> Self {
        Self {
            field: field.map(Into::into),
            issue: issue.map(Into::into),
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ApiErrorBody {
    pub code: String,
    pub message: String,
    pub details: Vec<ApiErrorDetail>,
    pub trace_id: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ApiErrorEnvelope {
    pub success: bool,
    pub error: ApiErrorBody,
}

pub struct ApiResponse;

impl ApiResponse {
    pub fn ok<T: Serialize>(data: T, trace_id: impl Into<String>) -> Response {
        Self::with_status(StatusCode::OK, data, trace_id)
    }

    pub fn created<T: Serialize>(data: T, trace_id: impl Into<String>) -> Response {
        Self::with_status(StatusCode::CREATED, data, trace_id)
    }

    pub fn with_status<T: Serialize>(status: impl IntoStatusCode, data: T, trace_id: impl Into<String>) -> Response {
        let trace_id = trace_id.into();
        let body = ApiSuccessEnvelope {
            success: true,
            data,
            meta: ApiMeta {
                timestamp: laravel::now().timestamp(),
                trace_id: trace_id.clone(),
                pagination: None,
            },
        };

        (status.into_status_code(), Json(body))
            .into_response()
            .with_header("x-trace-id", trace_id)
    }

    pub fn ok_paginated<T: Serialize>(data: T, pagination: PaginationMeta, trace_id: impl Into<String>) -> Response {
        let trace_id = trace_id.into();
        let body = ApiSuccessEnvelope {
            success: true,
            data,
            meta: ApiMeta {
                timestamp: laravel::now().timestamp(),
                trace_id: trace_id.clone(),
                pagination: Some(pagination),
            },
        };

        (StatusCode::OK, Json(body))
            .into_response()
            .with_header("x-trace-id", trace_id)
    }

    pub fn error(
        status: impl IntoStatusCode,
        code: impl Into<String>,
        message: impl Into<String>,
        details: Vec<ApiErrorDetail>,
        trace_id: impl Into<String>,
    ) -> Response {
        let trace_id = trace_id.into();
        let body = ApiErrorEnvelope {
            success: false,
            error: ApiErrorBody {
                code: code.into(),
                message: message.into(),
                details,
                trace_id: trace_id.clone(),
            },
        };

        (status.into_status_code(), Json(body))
            .into_response()
            .with_header("x-trace-id", trace_id)
    }
}
