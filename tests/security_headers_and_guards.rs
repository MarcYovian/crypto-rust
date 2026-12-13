use app::actions::autopilot;
use app::config::services::validate_production_config;
use app::models::{User, UserTradingProfile};
use app::services::binance_market_stream::{
    MARK_PRICE_HEARTBEAT_KEY, clear_mark_price_heartbeat, write_mark_price_heartbeat,
};
use app::services::redis_ns;
use laravel::axum::http::Method;
use laravel::redis;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

fn assert_security_headers(res: &TestResponse) {
    res.assert_header("x-content-type-options", "nosniff")
        .assert_header("x-frame-options", "DENY")
        .assert_header("referrer-policy", "strict-origin-when-cross-origin")
        .assert_header("permissions-policy", "camera=(), microphone=(), geolocation=()");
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
fn production_startup_guard_enforces_driver_and_vault_master_key() {
    assert!(validate_production_config("production", Some("mock"), Some("master-key-value")).is_err());
    assert!(validate_production_config("Production", Some("MOCK"), Some("master-key-value")).is_err());
    assert!(validate_production_config("production", Some("binance"), None).is_err());
    assert!(validate_production_config("production", Some("binance"), Some("")).is_err());
    assert!(validate_production_config("production", Some("binance"), Some("   ")).is_err());

    assert!(validate_production_config("production", Some("binance"), Some("master-key-value")).is_ok());
    assert!(validate_production_config("local", Some("mock"), None).is_ok());
    assert!(validate_production_config("testing", Some("mock"), None).is_ok());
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
