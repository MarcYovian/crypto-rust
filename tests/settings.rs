use app::models::{User, UserTradingProfile};
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;

fn valid_settings_payload() -> serde_json::Value {
    json!({
        "risk_per_trade_pct": "1.25",
        "daily_loss_limit_pct": "6.50",
        "default_leverage": 20,
        "max_concurrent_trades": 5,
        "max_fomo_deviation_pct": "2.25",
        "default_tp_allocations": ["40.00", "35.00", "25.00"],
        "is_bot_paused": true,
    })
}

#[laravel::test]
async fn settings_routes_require_authentication(app: Application) -> laravel::Result<()> {
    app.get("/risk").await.assert_redirect_to("/login");
    app.put("/risk/settings")
        .form([
            ("risk_per_trade_pct", "1.25"),
            ("daily_loss_limit_pct", "6.50"),
            ("default_leverage", "20"),
            ("max_concurrent_trades", "5"),
            ("max_fomo_deviation_pct", "2.25"),
            ("default_tp_allocations[0]", "40.00"),
            ("default_tp_allocations[1]", "35.00"),
            ("default_tp_allocations[2]", "25.00"),
            ("is_bot_paused", "true"),
        ])
        .await
        .assert_redirect_to("/login");
    app.get("/profile").await.assert_redirect_to("/login");
    app.put("/profile")
        .form(json!({ "name": "Test User", "email": "test@example.com" }))
        .await
        .assert_redirect_to("/login");
    app.put("/profile/password")
        .form(json!({
            "current_password": "Password123!",
            "password": "NewPassword123!",
            "password_confirmation": "NewPassword123!",
        }))
        .await
        .assert_redirect_to("/login");

    app.put("/api/v1/users/settings")
        .json(valid_settings_payload())
        .await
        .assert_status(401);
    app.put("/api/v1/users/profile")
        .json(json!({ "name": "Test User", "email": "test@example.com" }))
        .await
        .assert_status(401);
    app.put("/api/v1/users/password")
        .json(json!({
            "current_password": "Password123!",
            "password": "NewPassword123!",
            "password_confirmation": "NewPassword123!",
        }))
        .await
        .assert_status(401);

    Ok(())
}

#[laravel::test]
async fn api_users_settings_updates_trading_profile_and_persists_to_db(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let res = app
        .put("/api/v1/users/settings")
        .acting_as(&user)
        .header("x-trace-id", "trace-settings-001")
        .json(json!({
            "risk_per_trade_pct": "1.25",
            "daily_loss_limit_pct": "6.50",
            "default_leverage": 20,
            "max_concurrent_trades": 5,
            "max_fomo_deviation_pct": "2.25",
            "default_tp_allocations": ["33.33", "33.33", "33.34"],
            "is_bot_paused": true,
        }))
        .await;

    res.assert_status(200)
        .assert_header("x-trace-id", "trace-settings-001")
        .assert_json_path("success", true)
        .assert_json_path("meta.trace_id", "trace-settings-001")
        .assert_json_path("data.trading_profile.user_id", user.id)
        .assert_json_path("data.trading_profile.risk_per_trade_pct", "1.25")
        .assert_json_path("data.trading_profile.daily_loss_limit_pct", "6.50")
        .assert_json_path("data.trading_profile.default_leverage", 20)
        .assert_json_path("data.trading_profile.max_concurrent_trades", 5)
        .assert_json_path("data.trading_profile.max_fomo_deviation_pct", "2.25")
        .assert_json_path(
            "data.trading_profile.default_tp_allocations",
            json!(["33.33", "33.33", "33.34"]),
        )
        .assert_json_path("data.trading_profile.is_bot_paused", true);

    let profile = UserTradingProfile::find_or_fail(user.id).await?;
    assert_eq!(profile.risk_per_trade_pct, "1.25".parse::<Decimal>()?);
    assert_eq!(profile.daily_loss_limit_pct, "6.50".parse::<Decimal>()?);
    assert_eq!(profile.default_leverage, 20);
    assert_eq!(profile.max_concurrent_trades, 5);
    assert_eq!(profile.max_fomo_deviation_pct, "2.25".parse::<Decimal>()?);
    assert_eq!(profile.default_tp_allocations, json!(["33.33", "33.33", "33.34"]));
    assert!(profile.is_bot_paused);

    Ok(())
}

#[laravel::test]
async fn api_users_settings_rejects_invalid_risk_rules_and_bounds(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    // risk_per_trade_pct == daily_loss_limit_pct
    app.put("/api/v1/users/settings")
        .acting_as(&user)
        .json(json!({
            "risk_per_trade_pct": "5.00",
            "daily_loss_limit_pct": "5.00",
            "default_leverage": 10,
            "max_concurrent_trades": 3,
            "max_fomo_deviation_pct": "1.50",
            "default_tp_allocations": [50, 30, 20],
            "is_bot_paused": false,
        }))
        .await
        .assert_status(422)
        .assert_invalid(&["risk_per_trade_pct"]);

    // risk_per_trade_pct > daily_loss_limit_pct
    app.put("/api/v1/users/settings")
        .acting_as(&user)
        .json(json!({
            "risk_per_trade_pct": "6.00",
            "daily_loss_limit_pct": "5.00",
            "default_leverage": 10,
            "max_concurrent_trades": 3,
            "max_fomo_deviation_pct": "1.50",
            "default_tp_allocations": [50, 30, 20],
            "is_bot_paused": false,
        }))
        .await
        .assert_status(422)
        .assert_invalid(&["risk_per_trade_pct"]);

    // sum(default_tp_allocations) != 100
    app.put("/api/v1/users/settings")
        .acting_as(&user)
        .json(json!({
            "risk_per_trade_pct": "2.00",
            "daily_loss_limit_pct": "5.00",
            "default_leverage": 10,
            "max_concurrent_trades": 3,
            "max_fomo_deviation_pct": "1.50",
            "default_tp_allocations": ["50.00", "30.00"],
            "is_bot_paused": false,
        }))
        .await
        .assert_status(422)
        .assert_invalid(&["default_tp_allocations"]);

    // TP allocation <= 0 (zero and negative)
    for bad_tps in [json!([0, 100]), json!(["-10.00", "110.00"]), json!([])] {
        app.put("/api/v1/users/settings")
            .acting_as(&user)
            .json(json!({
                "risk_per_trade_pct": "2.00",
                "daily_loss_limit_pct": "5.00",
                "default_leverage": 10,
                "max_concurrent_trades": 3,
                "max_fomo_deviation_pct": "1.50",
                "default_tp_allocations": bad_tps,
                "is_bot_paused": false,
            }))
            .await
            .assert_status(422)
            .assert_invalid(&["default_tp_allocations"]);
    }

    // Out-of-bounds: default_leverage (0 and 126)
    for bad_leverage in [0, 126] {
        app.put("/api/v1/users/settings")
            .acting_as(&user)
            .json(json!({
                "risk_per_trade_pct": "2.00",
                "daily_loss_limit_pct": "5.00",
                "default_leverage": bad_leverage,
                "max_concurrent_trades": 3,
                "max_fomo_deviation_pct": "1.50",
                "default_tp_allocations": [50, 30, 20],
                "is_bot_paused": false,
            }))
            .await
            .assert_status(422)
            .assert_invalid(&["default_leverage"]);
    }

    // Out-of-bounds: max_concurrent_trades (0 and 21)
    for bad_concurrent in [0, 21] {
        app.put("/api/v1/users/settings")
            .acting_as(&user)
            .json(json!({
                "risk_per_trade_pct": "2.00",
                "daily_loss_limit_pct": "5.00",
                "default_leverage": 10,
                "max_concurrent_trades": bad_concurrent,
                "max_fomo_deviation_pct": "1.50",
                "default_tp_allocations": [50, 30, 20],
                "is_bot_paused": false,
            }))
            .await
            .assert_status(422)
            .assert_invalid(&["max_concurrent_trades"]);
    }

    // Out-of-bounds: max_fomo_deviation_pct (0.09 and 5.01)
    for bad_fomo in ["0.09", "5.01"] {
        app.put("/api/v1/users/settings")
            .acting_as(&user)
            .json(json!({
                "risk_per_trade_pct": "2.00",
                "daily_loss_limit_pct": "5.00",
                "default_leverage": 10,
                "max_concurrent_trades": 3,
                "max_fomo_deviation_pct": bad_fomo,
                "default_tp_allocations": [50, 30, 20],
                "is_bot_paused": false,
            }))
            .await
            .assert_status(422)
            .assert_invalid(&["max_fomo_deviation_pct"]);
    }

    // Out-of-bounds: risk_per_trade_pct (0.09 and 10.01) and daily_loss_limit_pct (0.49 and 50.01)
    for bad_risk in ["0.09", "10.01"] {
        app.put("/api/v1/users/settings")
            .acting_as(&user)
            .json(json!({
                "risk_per_trade_pct": bad_risk,
                "daily_loss_limit_pct": "20.00",
                "default_leverage": 10,
                "max_concurrent_trades": 3,
                "max_fomo_deviation_pct": "1.50",
                "default_tp_allocations": [50, 30, 20],
                "is_bot_paused": false,
            }))
            .await
            .assert_status(422)
            .assert_invalid(&["risk_per_trade_pct"]);
    }

    for bad_daily in ["0.49", "50.01"] {
        app.put("/api/v1/users/settings")
            .acting_as(&user)
            .json(json!({
                "risk_per_trade_pct": "0.20",
                "daily_loss_limit_pct": bad_daily,
                "default_leverage": 10,
                "max_concurrent_trades": 3,
                "max_fomo_deviation_pct": "1.50",
                "default_tp_allocations": [50, 30, 20],
                "is_bot_paused": false,
            }))
            .await
            .assert_status(422)
            .assert_invalid(&["daily_loss_limit_pct"]);
    }

    // Ensure DB was not mutated by rejected requests
    let profile = UserTradingProfile::find_or_fail(user.id).await?;
    assert_eq!(profile.risk_per_trade_pct, "2.00".parse::<Decimal>()?);
    assert_eq!(profile.daily_loss_limit_pct, "5.00".parse::<Decimal>()?);
    assert_eq!(profile.default_leverage, 10);
    assert!(!profile.is_bot_paused);

    Ok(())
}

#[laravel::test]
async fn risk_inertia_page_renders_and_updates_settings_with_flash_message(app: Application) -> laravel::Result<()> {
    let user = User::factory()
        .create()
        .email("risk@example.com")
        .password("SecretPass123!")
        .await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let login_res = app
        .post("/login")
        .form(json!({
            "email": "risk@example.com",
            "password": "SecretPass123!",
        }))
        .await;
    login_res.assert_redirect_to("/dashboard");

    app.get("/risk")
        .with_cookies_from(&login_res)
        .await
        .assert_status(200)
        .assert_inertia()
        .component("Risk/Index")
        .equals("trading_profile.user_id", user.id)
        .equals("trading_profile.risk_per_trade_pct", "2.00")
        .equals("exchange_accounts", json!([]))
        .equals("risk_statuses", json!([]));

    let update_res = app
        .put("/risk/settings")
        .with_cookies_from(&login_res)
        .from("/risk")
        .header("x-inertia", "true")
        .header("content-type", "application/json")
        .body(
            json!({
                "risk_per_trade_pct": "0.10",
                "daily_loss_limit_pct": "50.00",
                "default_leverage": 125,
                "max_concurrent_trades": 20,
                "max_fomo_deviation_pct": "5.00",
                "default_tp_allocations": ["50.00", "50.00"],
                "is_bot_paused": true,
            })
            .to_string(),
        )
        .await;

    update_res
        .assert_status(303)
        .assert_redirect_to("/risk")
        .assert_session_has("success", "Trading settings updated successfully.");

    app.get("/risk")
        .with_cookies_from(&update_res)
        .await
        .assert_status(200)
        .assert_inertia()
        .component("Risk/Index")
        .equals("flash.success", "Trading settings updated successfully.")
        .equals("trading_profile.risk_per_trade_pct", "0.10")
        .equals("trading_profile.daily_loss_limit_pct", "50.00")
        .equals("trading_profile.default_leverage", 125)
        .equals("trading_profile.max_concurrent_trades", 20)
        .equals("trading_profile.max_fomo_deviation_pct", "5.00")
        .equals("trading_profile.is_bot_paused", true);

    // Also verify Inertia XHR validation failure redirects back (303) with session errors
    app.put("/risk/settings")
        .with_cookies_from(&update_res)
        .from("/risk")
        .header("x-inertia", "true")
        .header("content-type", "application/json")
        .body(
            json!({
                "risk_per_trade_pct": "5.00",
                "daily_loss_limit_pct": "5.00",
                "default_leverage": 10,
                "max_concurrent_trades": 3,
                "max_fomo_deviation_pct": "1.50",
                "default_tp_allocations": ["50.00", "50.00"],
                "is_bot_paused": false,
            })
            .to_string(),
        )
        .await
        .assert_status(303)
        .assert_redirect_back_with_errors(&["risk_per_trade_pct"]);

    // Also verify urlencoded form submission updates TP allocations
    let form_res = app
        .put("/risk/settings")
        .with_cookies_from(&update_res)
        .from("/risk")
        .form([
            ("risk_per_trade_pct", "1.00"),
            ("daily_loss_limit_pct", "4.00"),
            ("default_leverage", "5"),
            ("max_concurrent_trades", "2"),
            ("max_fomo_deviation_pct", "1.00"),
            ("default_tp_allocations[0]", "60.00"),
            ("default_tp_allocations[1]", "40.00"),
            ("is_bot_paused", "false"),
        ])
        .await;

    form_res
        .assert_redirect_to("/risk")
        .assert_session_has("success", "Trading settings updated successfully.");

    let profile = UserTradingProfile::find_or_fail(user.id).await?;
    assert_eq!(profile.default_tp_allocations, json!(["60.00", "40.00"]));
    assert!(!profile.is_bot_paused);

    Ok(())
}

#[laravel::test]
async fn profile_web_and_api_update_name_email_and_reject_duplicate_email(app: Application) -> laravel::Result<()> {
    User::factory()
        .create()
        .email("taken@example.com")
        .password("SecretPass123!")
        .await?;

    let user = User::factory()
        .create()
        .name("Original Name")
        .email("original@example.com")
        .password("SecretPass123!")
        .await?;

    let login_res = app
        .post("/login")
        .form(json!({
            "email": "original@example.com",
            "password": "SecretPass123!",
        }))
        .await;
    login_res.assert_redirect_to("/dashboard");

    app.get("/profile")
        .with_cookies_from(&login_res)
        .await
        .assert_status(200)
        .assert_inertia()
        .component("Profile/Index")
        .equals("auth.user.email", "original@example.com")
        .equals("telegram_identity", serde_json::Value::Null);

    // Reject duplicate email belonging to another user
    app.put("/profile")
        .with_cookies_from(&login_res)
        .from("/profile")
        .form(json!({
            "name": "Updated Name",
            "email": "TAKEN@example.com",
        }))
        .await
        .assert_redirect_back_with_errors(&["email"]);

    // Reject invalid short name
    app.put("/profile")
        .with_cookies_from(&login_res)
        .from("/profile")
        .form(json!({
            "name": "A",
            "email": "original@example.com",
        }))
        .await
        .assert_redirect_back_with_errors(&["name"]);

    // Update name and keep own email (ignore = user) via web Inertia form
    let web_update = app
        .put("/profile")
        .with_cookies_from(&login_res)
        .from("/profile")
        .form(json!({
            "name": "  Updated Trader  ",
            "email": "  ORIGINAL@Example.COM  ",
        }))
        .await;

    web_update
        .assert_redirect_to("/profile")
        .assert_session_has("success", "Profile updated successfully.");

    let refreshed = User::find_or_fail(user.id).await?;
    assert_eq!(refreshed.name, "Updated Trader");
    assert_eq!(refreshed.email.as_deref(), Some("original@example.com"));

    // API update with new email and duplicate check
    app.put("/api/v1/users/profile")
        .acting_as(&refreshed)
        .json(json!({
            "name": "API Name",
            "email": "taken@example.com",
        }))
        .await
        .assert_status(422)
        .assert_invalid(&["email"]);

    let api_update = app
        .put("/api/v1/users/profile")
        .acting_as(&refreshed)
        .header("x-trace-id", "trace-profile-001")
        .json(json!({
            "name": "  API Trader  ",
            "email": "  NewEmail@Example.COM  ",
        }))
        .await;

    api_update
        .assert_status(200)
        .assert_header("x-trace-id", "trace-profile-001")
        .assert_json_path("success", true)
        .assert_json_path("data.user.id", user.id)
        .assert_json_path("data.user.name", "API Trader")
        .assert_json_path("data.user.email", "newemail@example.com")
        .assert_json_missing_path("data.user.password")
        .assert_json_missing_path("data.user.remember_token");

    let final_user = User::find_or_fail(user.id).await?;
    assert_eq!(final_user.name, "API Trader");
    assert_eq!(final_user.email.as_deref(), Some("newemail@example.com"));

    Ok(())
}

#[laravel::test]
async fn profile_password_rejects_invalid_and_updates_password_for_subsequent_login(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory()
        .create()
        .email("pw@example.com")
        .password("OldPassword123!")
        .await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let login_res = app
        .post("/login")
        .form(json!({
            "email": "pw@example.com",
            "password": "OldPassword123!",
        }))
        .await;
    login_res.assert_redirect_to("/dashboard");

    // Wrong current_password
    app.put("/profile/password")
        .with_cookies_from(&login_res)
        .from("/profile")
        .form(json!({
            "current_password": "WrongPassword123!",
            "password": "NewPassword456!",
            "password_confirmation": "NewPassword456!",
        }))
        .await
        .assert_redirect_back_with_errors(&["current_password"]);

    // New password same as current_password
    app.put("/profile/password")
        .with_cookies_from(&login_res)
        .from("/profile")
        .form(json!({
            "current_password": "OldPassword123!",
            "password": "OldPassword123!",
            "password_confirmation": "OldPassword123!",
        }))
        .await
        .assert_redirect_back_with_errors(&["password"]);

    // Mismatched confirmation
    app.put("/profile/password")
        .with_cookies_from(&login_res)
        .from("/profile")
        .form(json!({
            "current_password": "OldPassword123!",
            "password": "NewPassword456!",
            "password_confirmation": "Different789!",
        }))
        .await
        .assert_redirect_back_with_errors(&["password"]);

    // Valid web password update
    let pw_res = app
        .put("/profile/password")
        .with_cookies_from(&login_res)
        .from("/profile")
        .form(json!({
            "current_password": "OldPassword123!",
            "password": "NewPassword456!",
            "password_confirmation": "NewPassword456!",
        }))
        .await;

    pw_res
        .assert_redirect_to("/profile")
        .assert_session_has("success", "Password updated successfully.");

    // Log out and verify old password fails while new password logs in
    let logout_res = app.post("/logout").with_cookies_from(&pw_res).await;
    logout_res.assert_redirect_to("/login");

    app.post("/login")
        .header("accept", "application/json")
        .json(json!({
            "email": "pw@example.com",
            "password": "OldPassword123!",
        }))
        .await
        .assert_status(422)
        .assert_invalid(&["email"])
        .assert_guest();

    let relogin_res = app
        .post("/login")
        .form(json!({
            "email": "pw@example.com",
            "password": "NewPassword456!",
        }))
        .await;
    relogin_res
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    // Also verify PUT /api/v1/users/password
    app.put("/api/v1/users/password")
        .with_cookies_from(&relogin_res)
        .json(json!({
            "current_password": "WrongPassword!",
            "password": "ApiPassword789!",
            "password_confirmation": "ApiPassword789!",
        }))
        .await
        .assert_status(422)
        .assert_invalid(&["current_password"]);

    app.put("/api/v1/users/password")
        .with_cookies_from(&relogin_res)
        .header("x-trace-id", "trace-pw-001")
        .json(json!({
            "current_password": "NewPassword456!",
            "password": "ApiPassword789!",
            "password_confirmation": "ApiPassword789!",
        }))
        .await
        .assert_status(200)
        .assert_header("x-trace-id", "trace-pw-001")
        .assert_json_path("success", true);

    let updated = User::find_or_fail(user.id).await?;
    let hash = updated.password.as_ref().expect("user should have password hash");
    assert!(laravel::hash::check("ApiPassword789!", hash).await);

    Ok(())
}
