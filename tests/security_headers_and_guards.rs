use app::actions::autopilot;
use app::config::services::{ProductionConfigInput, validate_production_config};
use app::http::middleware::SecurityHeadersMiddleware;
use app::models::{User, UserTradingProfile};
use app::services::binance_market_stream::{
    MARK_PRICE_HEARTBEAT_KEY, clear_mark_price_heartbeat, write_mark_price_heartbeat,
};
use app::services::redis_ns;
use laravel::axum::http::{HeaderMap, Method, header};
use laravel::redis;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

fn assert_security_headers(res: &TestResponse) {
    res.assert_header("x-content-type-options", "nosniff")
        .assert_header("x-frame-options", "DENY")
        .assert_header("referrer-policy", "strict-origin-when-cross-origin")
        .assert_header("permissions-policy", "camera=(), microphone=(), geolocation=()")
        .assert_header_missing("content-security-policy")
        .assert_header_missing("strict-transport-security");
}

fn dashboard_isolated_redis_app() -> Application {
    app::testing::configure().with_env("REDIS_DB", "14").create()
}

#[laravel::test]
async fn security_headers_are_present_on_web_and_api_responses(app: Application) -> laravel::Result<()> {
    let login_res = app.get("/login").await;
    login_res.assert_status(200);
    assert_security_headers(&login_res);

    let redirect_res = app.get("/dashboard").await;
    redirect_res.assert_redirect_to("/login");
    assert_security_headers(&redirect_res);

    let health_res = app.get("/api/v1/health/live").await;
    health_res.assert_status(200);
    assert_security_headers(&health_res);

    let unauth_api_res = app.get("/api/v1/trades").await;
    unauth_api_res.assert_status(401);
    assert_security_headers(&unauth_api_res);

    let unauth_balance_res = app.get("/api/v1/exchanges/balance").await;
    unauth_balance_res.assert_status(401);
    assert_security_headers(&unauth_balance_res);

    let not_found_res = app.get("/nonexistent-route-check").await;
    not_found_res.assert_status(404);
    assert_security_headers(&not_found_res);

    Ok(())
}

#[laravel::test]
async fn cors_rejects_cross_origin_requests_and_never_emits_wildcard(app: Application) -> laravel::Result<()> {
    let api_get = app
        .get("/api/v1/health/live")
        .header("origin", "https://evil.example.com")
        .await;
    api_get
        .assert_status(200)
        .assert_header_missing("access-control-allow-origin")
        .assert_header_missing("access-control-allow-credentials");

    let preflight = app
        .request(Method::OPTIONS, "/api/v1/trades")
        .header("origin", "https://evil.example.com")
        .header("access-control-request-method", "POST")
        .await;
    preflight
        .assert_header_missing("access-control-allow-origin")
        .assert_header_missing("access-control-allow-credentials");

    let balance_cors = app
        .get("/api/v1/exchanges/balance")
        .header("origin", "https://evil.example.com")
        .await;
    balance_cors
        .assert_status(401)
        .assert_header_missing("access-control-allow-origin")
        .assert_header_missing("access-control-allow-credentials");

    Ok(())
}

#[test]
fn production_startup_guard_enforces_hardened_boot_invariants() {
    let valid_hex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let base = || ProductionConfigInput {
        app_env: "production",
        app_debug: false,
        session_secure_cookie: Some(true),
        session_encrypt: true,
        connector_driver: Some("binance"),
        vault_master_key: Some(valid_hex),
        vault_previous_master_key: None,
        telegram_webhook_secret: Some("prod-telegram-webhook-secret-1234"),
        internal_api_token: Some("prod-internal-api-token-123456"),
        binance_fapi_url: Some("https://fapi.binance.com"),
        binance_sapi_url: Some("https://api.binance.com"),
        binance_testnet_fapi_url: Some("https://testnet.binancefuture.com"),
    };

    assert!(validate_production_config(&base()).is_ok());

    let mut mock_driver = base();
    mock_driver.connector_driver = Some("mock");
    assert!(validate_production_config(&mock_driver).is_err());

    let mut short_key = base();
    short_key.vault_master_key = Some("too-short-key");
    assert!(validate_production_config(&short_key).is_err());

    let mut debug_enabled = base();
    debug_enabled.app_debug = true;
    assert!(validate_production_config(&debug_enabled).is_err());

    let mut insecure_cookie = base();
    insecure_cookie.session_secure_cookie = None;
    assert!(validate_production_config(&insecure_cookie).is_err());

    let mut unencrypted_session = base();
    unencrypted_session.session_encrypt = false;
    assert!(validate_production_config(&unencrypted_session).is_err());

    let mut short_webhook = base();
    short_webhook.telegram_webhook_secret = Some("short");
    assert!(validate_production_config(&short_webhook).is_err());

    let mut short_internal = base();
    short_internal.internal_api_token = Some("short");
    assert!(validate_production_config(&short_internal).is_err());

    let mut http_fapi = base();
    http_fapi.binance_fapi_url = Some("http://fapi.binance.com");
    assert!(validate_production_config(&http_fapi).is_err());

    let mut mainnet_testnet = base();
    mainnet_testnet.binance_testnet_fapi_url = Some("https://fapi.binance.com");
    assert!(validate_production_config(&mainnet_testnet).is_err());

    let mut local_env = base();
    local_env.app_env = "local";
    local_env.app_debug = true;
    local_env.connector_driver = Some("mock");
    local_env.vault_master_key = None;
    assert!(validate_production_config(&local_env).is_ok());
}

#[test]
fn security_headers_emit_csp_and_https_only_hsts_in_production() {
    let mut prod_https = HeaderMap::new();
    SecurityHeadersMiddleware::apply_for_env(&mut prod_https, "production", "https://trade.example.com");
    assert_eq!(
        prod_https.get(header::CONTENT_SECURITY_POLICY).unwrap(),
        SecurityHeadersMiddleware::PRODUCTION_CSP
    );
    assert_eq!(
        prod_https.get(header::STRICT_TRANSPORT_SECURITY).unwrap(),
        SecurityHeadersMiddleware::PRODUCTION_HSTS
    );

    let mut prod_http = HeaderMap::new();
    SecurityHeadersMiddleware::apply_for_env(&mut prod_http, "production", "http://127.0.0.1:8095");
    assert_eq!(
        prod_http.get(header::CONTENT_SECURITY_POLICY).unwrap(),
        SecurityHeadersMiddleware::PRODUCTION_CSP
    );
    assert!(prod_http.get(header::STRICT_TRANSPORT_SECURITY).is_none());

    let mut dev_http = HeaderMap::new();
    SecurityHeadersMiddleware::apply_for_env(&mut dev_http, "local", "http://127.0.0.1:8095");
    assert!(dev_http.get(header::CONTENT_SECURITY_POLICY).is_none());
    assert!(dev_http.get(header::STRICT_TRANSPORT_SECURITY).is_none());
}

#[laravel::test]
async fn login_secondary_per_email_throttle_blocks_distributed_ip_brute_force(app: Application) -> laravel::Result<()> {
    let email = "distributed-lockout@example.com";

    // Rotate X-Forwarded-For across trusted loopback proxy hops so per-IP limit (5/min) never trips first.
    for attempt in 0..20 {
        let fake_ip = format!("203.0.113.{}", attempt + 1);
        let res = app
            .post("/login")
            .header("x-forwarded-for", &fake_ip)
            .json(json!({
                "email": email,
                "password": "wrong-password-1234",
            }))
            .await;
        assert_ne!(
            res.status(),
            429,
            "attempt {attempt} should not be rate-limited before 20 per-email failures"
        );
    }

    let blocked = app
        .post("/login")
        .header("x-forwarded-for", "203.0.113.200")
        .json(json!({
            "email": email,
            "password": "wrong-password-1234",
        }))
        .await;
    blocked.assert_status(429);

    Ok(())
}

#[laravel::test(app = dashboard_isolated_redis_app)]
async fn dashboard_downgrades_stale_heartbeats_beyond_sixty_seconds(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let _ = autopilot::clear_heartbeat("autopilot").await;
    let _ = clear_mark_price_heartbeat().await;

    let now_secs = laravel::now().timestamp().as_second();
    let stale_secs = now_secs - 61;

    redis::set_ex(
        redis_ns::key("worker:heartbeat"),
        json!({ "worker": "autopilot", "timestamp": stale_secs }).to_string(),
        2.minutes(),
    )
    .await?;
    redis::set_ex(
        redis_ns::key("worker:heartbeat:autopilot"),
        json!({ "worker": "autopilot", "timestamp": stale_secs }).to_string(),
        2.minutes(),
    )
    .await?;
    redis::set_ex(
        redis_ns::key(MARK_PRICE_HEARTBEAT_KEY),
        stale_secs.to_string(),
        2.minutes(),
    )
    .await?;

    let stale_page = app
        .get("/dashboard")
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_inertia();
    stale_page
        .component("Dashboard/Index")
        .equals("worker_health.autopilot.online", false)
        .equals("worker_health.market_ingest.online", false)
        .equals("worker_health.autopilot.last_seen_at", stale_secs)
        .equals("worker_health.market_ingest.last_seen_at", stale_secs)
        .satisfies("worker_health.autopilot.age_seconds", |v: serde_json::Value| {
            v.as_i64().is_some_and(|age| age > 60)
        })
        .satisfies("worker_health.market_ingest.age_seconds", |v: serde_json::Value| {
            v.as_i64().is_some_and(|age| age > 60)
        });

    autopilot::write_heartbeat("autopilot").await?;
    write_mark_price_heartbeat().await?;

    let healthy_page = app
        .get("/dashboard")
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_inertia();
    healthy_page
        .component("Dashboard/Index")
        .equals("worker_health.autopilot.online", true)
        .equals("worker_health.market_ingest.online", true);

    let _ = autopilot::clear_heartbeat("autopilot").await;
    let _ = clear_mark_price_heartbeat().await;

    Ok(())
}
