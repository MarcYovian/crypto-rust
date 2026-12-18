use laravel::axum::http::{HeaderName, HeaderValue, header};
use laravel::http::{Middleware, Next};
use laravel::prelude::*;

const PERMISSIONS_POLICY_HEADER: HeaderName = HeaderName::from_static("permissions-policy");

#[derive(Debug, Clone, Copy, Default)]
pub struct SecurityHeadersMiddleware;

impl SecurityHeadersMiddleware {
    pub const PRODUCTION_CSP: &'static str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self' data:; connect-src 'self' wss:; frame-ancestors 'none'; object-src 'none'; base-uri 'self'";
    pub const PRODUCTION_HSTS: &'static str = "max-age=63072000; includeSubDomains";
    pub(crate) fn apply(headers: &mut laravel::axum::http::HeaderMap) {
        if laravel::context::Context::current().is_some() {
            let config = laravel::config();
            Self::apply_for_env(headers, config.app.env.as_str(), &config.app.url);
        } else {
            Self::apply_base(headers);
        }
    }

    pub fn apply_for_env(headers: &mut laravel::axum::http::HeaderMap, app_env: &str, app_url: &str) {
        Self::apply_base(headers);

        if app_env.trim().eq_ignore_ascii_case("production") {
            headers.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(Self::PRODUCTION_CSP),
            );
            if app_url.trim().to_ascii_lowercase().starts_with("https://") {
                headers.insert(
                    header::STRICT_TRANSPORT_SECURITY,
                    HeaderValue::from_static(Self::PRODUCTION_HSTS),
                );
            }
        }
    }

    fn apply_base(headers: &mut laravel::axum::http::HeaderMap) {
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

#[cfg(test)]
mod tests {
    use laravel::axum::http::{HeaderMap, header};

    use super::SecurityHeadersMiddleware;

    #[test]
    fn non_production_omits_csp_and_hsts() {
        let mut headers = HeaderMap::new();
        SecurityHeadersMiddleware::apply_for_env(&mut headers, "local", "http://127.0.0.1:8095");
        assert_eq!(headers.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(), "nosniff");
        assert_eq!(headers.get(header::X_FRAME_OPTIONS).unwrap(), "DENY");
        assert!(headers.get(header::CONTENT_SECURITY_POLICY).is_none());
        assert!(headers.get(header::STRICT_TRANSPORT_SECURITY).is_none());
    }

    #[test]
    fn production_emits_csp_and_gates_hsts_on_https_app_url() {
        let mut https_headers = HeaderMap::new();
        SecurityHeadersMiddleware::apply_for_env(&mut https_headers, "production", "https://trade.example.com");
        assert_eq!(
            https_headers.get(header::CONTENT_SECURITY_POLICY).unwrap(),
            SecurityHeadersMiddleware::PRODUCTION_CSP
        );
        assert_eq!(
            https_headers.get(header::STRICT_TRANSPORT_SECURITY).unwrap(),
            SecurityHeadersMiddleware::PRODUCTION_HSTS
        );

        let mut http_headers = HeaderMap::new();
        SecurityHeadersMiddleware::apply_for_env(&mut http_headers, "production", "http://127.0.0.1:8095");
        assert_eq!(
            http_headers.get(header::CONTENT_SECURITY_POLICY).unwrap(),
            SecurityHeadersMiddleware::PRODUCTION_CSP
        );
        assert!(http_headers.get(header::STRICT_TRANSPORT_SECURITY).is_none());
    }
}
