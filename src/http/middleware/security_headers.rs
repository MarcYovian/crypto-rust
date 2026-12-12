use laravel::axum::http::{HeaderName, HeaderValue, header};
use laravel::http::{Middleware, Next};
use laravel::prelude::*;

const PERMISSIONS_POLICY_HEADER: HeaderName = HeaderName::from_static("permissions-policy");

#[derive(Debug, Clone, Copy, Default)]
pub struct SecurityHeadersMiddleware;

impl SecurityHeadersMiddleware {
    pub(crate) fn apply(headers: &mut laravel::axum::http::HeaderMap) {
        headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
        headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
        headers.insert(
            header::REFERRER_POLICY,
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        );
        headers.insert(
            PERMISSIONS_POLICY_HEADER,
            HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
        );
    }
}

impl Middleware for SecurityHeadersMiddleware {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let mut response = next.run(request).await;
        Self::apply(response.headers_mut());

        Ok(response)
    }
}
