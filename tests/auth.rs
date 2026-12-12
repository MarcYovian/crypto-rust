use std::net::IpAddr;

use app::models::{User, UserTradingProfile, UserTradingProfilePolicy};
use laravel::auth::Access;
use laravel::testing::prelude::*;
use uuid::Uuid;

#[laravel::test]
async fn register_creates_user_with_default_trading_profile_and_logs_in(app: Application) -> laravel::Result<()> {
    let response = app
        .post("/register")
        .form(json!({
            "name": "  Alice Trader  ",
            "email": "  Alice@Example.COM  ",
            "password": "StrongPassword123!",
            "password_confirmation": "StrongPassword123!",
        }))
        .await;

    response
        .assert_redirect_to("/dashboard")
        .assert_authenticated()
        .assert_header_present("x-trace-id");

    let trace_id = response.header("x-trace-id").expect("x-trace-id header should exist");
    assert!(
        Uuid::parse_str(trace_id).is_ok(),
        "generated x-trace-id should be a UUIDv4"
    );

    let user = User::query()
        .filter(User::email.eq("alice@example.com"))
        .first()
        .await?
        .expect("registered user should exist in PostgreSQL");

    assert_eq!(user.name, "Alice Trader");
    assert!(user.is_active);
    let stored_hash = user.password.as_ref().expect("user should have password hash");
    assert!(laravel::hash::check("StrongPassword123!", stored_hash).await);
    response.assert_authenticated_as(&user);

    let profile = UserTradingProfile::find(user.id)
        .await?
        .expect("default trading profile should be created in same transaction");

    assert_eq!(profile.risk_per_trade_pct.to_string(), "2.00");
    assert_eq!(profile.daily_loss_limit_pct.to_string(), "5.00");
    assert_eq!(profile.default_leverage, 10);
    assert_eq!(profile.max_concurrent_trades, 3);
    assert_eq!(profile.max_fomo_deviation_pct.to_string(), "1.50");
    assert_eq!(
        profile.default_tp_allocations,
        serde_json::from_str::<serde_json::Value>("[50.0, 30.0, 20.0]")?
    );
    assert!(!profile.is_bot_paused);

    Ok(())
}

#[laravel::test]
async fn register_rejects_invalid_inputs_and_duplicate_email(app: Application) -> laravel::Result<()> {
    User::factory()
        .create()
        .email("taken@example.com")
        .password("Password123!")
        .await?;

    // Invalid email
    app.post("/register")
        .header("accept", "application/json")
        .json(json!({
            "name": "Bob",
            "email": "not-an-email",
            "password": "Password123!",
            "password_confirmation": "Password123!",
        }))
        .await
        .assert_status(422)
        .assert_invalid(&["email"])
        .assert_guest();

    // Password shorter than 8 characters
    app.post("/register")
        .header("accept", "application/json")
        .json(json!({
            "name": "Bob",
            "email": "bob@example.com",
            "password": "short7",
            "password_confirmation": "short7",
        }))
        .await
        .assert_status(422)
        .assert_invalid(&["password"])
        .assert_guest();

    // Mismatched password confirmation
    app.post("/register")
        .header("accept", "application/json")
        .json(json!({
            "name": "Bob",
            "email": "bob@example.com",
            "password": "Password123!",
            "password_confirmation": "Different123!",
        }))
        .await
        .assert_status(422)
        .assert_invalid(&["password"])
        .assert_guest();

    // Duplicate email (including uppercase variation)
    app.post("/register")
        .header("accept", "application/json")
        .json(json!({
            "name": "Bob",
            "email": "TAKEN@example.com",
            "password": "Password123!",
            "password_confirmation": "Password123!",
        }))
        .await
        .assert_status(422)
        .assert_invalid(&["email"])
        .assert_guest();

    assert!(
        User::query()
            .filter(User::email.eq("bob@example.com"))
            .first()
            .await?
            .is_none()
    );

    Ok(())
}

#[laravel::test]
async fn login_succeeds_regenerates_session_and_loads_dashboard(app: Application) -> laravel::Result<()> {
    let user = User::factory()
        .create()
        .name("Bob Trader")
        .email("bob@example.com")
        .password("SecretPass123!")
        .await?;

    let profile = UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let login_page = app.get("/login").await;
    login_page.assert_status(200).assert_inertia().component("Auth/Login");

    let initial_session_cookie = login_page
        .cookie("crypto_rust_session")
        .or_else(|| login_page.cookie("laravel_session"));

    let login_res = app
        .post("/login")
        .with_cookies_from(&login_page)
        .form(json!({
            "email": "  BOB@Example.COM  ",
            "password": "SecretPass123!",
            "remember": true,
        }))
        .await;

    login_res
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user)
        .assert_header_present("x-trace-id");

    if let Some(old_cookie) = initial_session_cookie {
        let new_cookie = login_res
            .cookie("crypto_rust_session")
            .or_else(|| login_res.cookie("laravel_session"));
        assert_ne!(new_cookie.as_deref(), Some(old_cookie.as_str()));
    }

    let dashboard_res = app.get("/dashboard").with_cookies_from(&login_res).await;
    dashboard_res
        .assert_status(200)
        .assert_inertia()
        .component("Dashboard/Index")
        .equals("auth.user.email", "bob@example.com")
        .equals("auth.user.is_active", true)
        .missing("auth.user.password")
        .missing("auth.user.remember_token")
        .equals("trading_profile.user_id", profile.user_id)
        .equals("trading_profile.default_leverage", 10);

    Ok(())
}

#[laravel::test]
async fn login_rejects_inactive_user_with_403(app: Application) -> laravel::Result<()> {
    let user = User::factory()
        .inactive()
        .create()
        .email("disabled@example.com")
        .password("SecretPass123!")
        .await?;

    app.post("/login")
        .form(json!({
            "email": user.email,
            "password": "SecretPass123!",
        }))
        .await
        .assert_status(403)
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn login_fails_on_invalid_password_and_rate_limits_repeated_attempts(app: Application) -> laravel::Result<()> {
    User::factory()
        .create()
        .email("victim@example.com")
        .password("CorrectPass123!")
        .await?;

    let attacker_ip: IpAddr = [203, 0, 113, 55].into();
    let other_ip: IpAddr = [203, 0, 113, 56].into();

    for _ in 0..5 {
        app.post("/login")
            .with_ip(attacker_ip)
            .header("accept", "application/json")
            .json(json!({
                "email": "victim@example.com",
                "password": "WrongPassword!",
            }))
            .await
            .assert_status(422)
            .assert_invalid(&["email"])
            .assert_guest();
    }

    // 6th attempt within 1 minute from same IP + email hits 429 rate limit even with valid password
    app.post("/login")
        .with_ip(attacker_ip)
        .header("accept", "application/json")
        .json(json!({
            "email": "victim@example.com",
            "password": "CorrectPass123!",
        }))
        .await
        .assert_status(429)
        .assert_guest();

    // Independent IP is not blocked
    app.post("/login")
        .with_ip(other_ip)
        .form(json!({
            "email": "victim@example.com",
            "password": "CorrectPass123!",
        }))
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated();

    Ok(())
}

#[laravel::test]
async fn logout_invalidates_session_and_redirects_to_login(app: Application) -> laravel::Result<()> {
    let user = User::factory()
        .create()
        .email("logout@example.com")
        .password("SecretPass123!")
        .await?;

    let login_res = app
        .post("/login")
        .form(json!({
            "email": "logout@example.com",
            "password": "SecretPass123!",
        }))
        .await;
    login_res.assert_redirect_to("/dashboard");

    let logout_res = app.post("/logout").with_cookies_from(&login_res).await;
    logout_res.assert_redirect_to("/login").assert_guest();

    app.get("/dashboard")
        .with_cookies_from(&logout_res)
        .await
        .assert_redirect_to("/login");

    // Re-verifying acting_as logout works cleanly too
    app.post("/logout")
        .acting_as(&user)
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn guest_and_auth_route_guards_redirect_appropriately(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    app.get("/dashboard").await.assert_redirect_to("/login");

    app.get("/").acting_as(&user).await.assert_redirect_to("/dashboard");

    app.get("/login")
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard");

    app.get("/register")
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard");

    app.get("/dashboard")
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_inertia()
        .component("Dashboard/Index");

    Ok(())
}

#[laravel::test]
async fn api_health_live_and_ready_return_standard_envelope_and_trace_id(app: Application) -> laravel::Result<()> {
    let live_res = app
        .get("/api/v1/health/live")
        .header("x-request-id", "req-live-001")
        .await;

    live_res
        .assert_status(200)
        .assert_header("x-trace-id", "req-live-001")
        .assert_json_path("success", true)
        .assert_json_path("data.status", "ok")
        .assert_json_path("meta.trace_id", "req-live-001");

    let ready_res = app.get("/api/v1/health/ready").await;
    ready_res
        .assert_status(200)
        .assert_header_present("x-trace-id")
        .assert_json_path("success", true)
        .assert_json_path("data.status", "ready")
        .assert_json_path("data.checks.postgres", "ok")
        .assert_json_path("data.checks.redis", "ok");

    let generated_trace = ready_res.header("x-trace-id").expect("x-trace-id must exist");
    assert!(Uuid::parse_str(generated_trace).is_ok());

    Ok(())
}

#[laravel::test]
async fn api_users_me_requires_auth_and_returns_safe_profile_envelope(app: Application) -> laravel::Result<()> {
    app.get("/api/v1/users/me").await.assert_status(401);

    let user = User::factory()
        .create()
        .name("Carol Trader")
        .email("carol@example.com")
        .password("SecretPass123!")
        .await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let login_res = app
        .post("/login")
        .form(json!({
            "email": "carol@example.com",
            "password": "SecretPass123!",
        }))
        .await;
    login_res.assert_redirect_to("/dashboard");

    let cookie_res = app
        .get("/api/v1/users/me")
        .with_cookies_from(&login_res)
        .header("x-trace-id", "trace-cookie-42")
        .await;

    cookie_res
        .assert_status(200)
        .assert_header("x-trace-id", "trace-cookie-42")
        .assert_json_path("success", true)
        .assert_json_path("data.user.email", "carol@example.com")
        .assert_json_missing_path("data.user.password")
        .assert_json_missing_path("data.user.remember_token");

    let res = app
        .get("/api/v1/users/me")
        .acting_as(&user)
        .header("x-trace-id", "trace-me-42")
        .await;

    res.assert_status(200)
        .assert_header("x-trace-id", "trace-me-42")
        .assert_json_path("success", true)
        .assert_json_path("meta.trace_id", "trace-me-42")
        .assert_json_path("data.user.id", user.id)
        .assert_json_path("data.user.name", "Carol Trader")
        .assert_json_path("data.user.email", "carol@example.com")
        .assert_json_path("data.user.is_active", true)
        .assert_json_missing_path("data.user.password")
        .assert_json_missing_path("data.user.remember_token")
        .assert_json_path("data.trading_profile.user_id", user.id)
        .assert_json_path("data.trading_profile.default_leverage", 10)
        .assert_json_path("data.telegram_identity", serde_json::Value::Null)
        .assert_json_path("data.exchange_accounts", json!([]));

    Ok(())
}

#[laravel::test]
async fn trading_profile_policy_enforces_tenant_isolation_with_404(app: Application) -> laravel::Result<()> {
    let _app = app;
    let owner = User::factory().create().await?;
    let intruder = User::factory().create().await?;
    let profile = UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &owner)
        .create()
        .await?;

    assert_eq!(UserTradingProfilePolicy::view(&owner, &profile), Access::allow());
    assert_eq!(UserTradingProfilePolicy::update(&owner, &profile), Access::allow());
    assert_eq!(UserTradingProfilePolicy::delete(&owner, &profile), Access::allow());

    assert_eq!(
        UserTradingProfilePolicy::view(&intruder, &profile),
        Access::deny_as_not_found()
    );
    assert_eq!(
        UserTradingProfilePolicy::update(&intruder, &profile),
        Access::deny_as_not_found()
    );
    assert_eq!(
        UserTradingProfilePolicy::delete(&intruder, &profile),
        Access::deny_as_not_found()
    );

    Ok(())
}

#[laravel::test]
async fn auth_redirects_preserve_https_behind_trusted_proxy_and_keep_direct_http_intact(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory()
        .create()
        .email("proxy@example.com")
        .password("SecretPass123!")
        .await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let tunnel_proxy_ip: IpAddr = [172, 21, 0, 5].into();
    let untrusted_ip: IpAddr = [203, 0, 113, 99].into();

    // Cloudflare Tunnel sends plain HTTP internally with X-Forwarded-Proto: https
    let login_https = app
        .post("http://crypto-rust.marcellinusyovian.com/login")
        .with_ip(tunnel_proxy_ip)
        .header("host", "crypto-rust.marcellinusyovian.com")
        .header("x-forwarded-proto", "https")
        .header("x-forwarded-for", "198.51.100.10")
        .form(json!({
            "email": "proxy@example.com",
            "password": "SecretPass123!",
        }))
        .await;

    login_https
        .assert_redirect_to("https://crypto-rust.marcellinusyovian.com/dashboard")
        .assert_authenticated_as(&user);
    let login_location = login_https.header("location").expect("Location header should exist");
    assert!(
        login_location.starts_with("https://"),
        "expected https:// Location behind trusted proxy, got {login_location}"
    );

    let register_https = app
        .post("http://crypto-rust.marcellinusyovian.com/register")
        .with_ip(tunnel_proxy_ip)
        .header("host", "crypto-rust.marcellinusyovian.com")
        .header("x-forwarded-proto", "https")
        .header("x-forwarded-for", "198.51.100.11")
        .form(json!({
            "name": "Proxy Register",
            "email": "proxy-register@example.com",
            "password": "StrongPassword123!",
            "password_confirmation": "StrongPassword123!",
        }))
        .await;

    register_https
        .assert_redirect_to("https://crypto-rust.marcellinusyovian.com/dashboard")
        .assert_authenticated();
    let register_location = register_https.header("location").expect("Location header should exist");
    assert!(
        register_location.starts_with("https://"),
        "expected https:// Location on register behind trusted proxy, got {register_location}"
    );

    // Direct local HTTP access without X-Forwarded-Proto still redirects with http://
    let local_http = app
        .post("http://127.0.0.1:8095/login")
        .header("host", "127.0.0.1:8095")
        .form(json!({
            "email": "proxy@example.com",
            "password": "SecretPass123!",
        }))
        .await;

    local_http.assert_redirect_to("http://127.0.0.1:8095/dashboard");
    assert_eq!(local_http.header("location"), Some("http://127.0.0.1:8095/dashboard"));

    // Untrusted public peer cannot spoof X-Forwarded-Proto
    let untrusted_res = app
        .post("http://crypto-rust.marcellinusyovian.com/login")
        .with_ip(untrusted_ip)
        .header("host", "crypto-rust.marcellinusyovian.com")
        .header("x-forwarded-proto", "https")
        .form(json!({
            "email": "proxy@example.com",
            "password": "SecretPass123!",
        }))
        .await;

    untrusted_res.assert_redirect_to("http://crypto-rust.marcellinusyovian.com/dashboard");
    assert_eq!(
        untrusted_res.header("location"),
        Some("http://crypto-rust.marcellinusyovian.com/dashboard")
    );

    Ok(())
}

#[laravel::test]
async fn register_rate_limits_repeated_attempts_with_429(app: Application) -> laravel::Result<()> {
    let attacker_ip: IpAddr = [203, 0, 113, 88].into();

    for idx in 0..5 {
        app.post("/register")
            .with_ip(attacker_ip)
            .header("accept", "application/json")
            .json(json!({
                "name": "Spam",
                "email": format!("spam{idx}@example.com"),
                "password": "short",
                "password_confirmation": "short",
            }))
            .await
            .assert_status(422);
    }

    app.post("/register")
        .with_ip(attacker_ip)
        .header("accept", "application/json")
        .json(json!({
            "name": "Valid After Limit",
            "email": "valid_after_limit@example.com",
            "password": "StrongPassword123!",
            "password_confirmation": "StrongPassword123!",
        }))
        .await
        .assert_status(429);

    Ok(())
}
