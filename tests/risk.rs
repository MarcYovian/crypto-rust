use app::actions::risk::{compute_loss_pct, ensure_daily_equity_snapshot, record_realized_loss};
use app::models::{DailyRiskLedger, ExchangeAccount, TradeEvent, User, UserTradingProfile};
use app::services::redis_risk;
use laravel::model::update;
use laravel::numeric::Decimal;
use laravel::str::Uuid;
use laravel::testing::prelude::*;

fn dec(s: &str) -> Decimal {
    s.parse::<Decimal>().expect("valid decimal")
}

#[laravel::test]
async fn risk_and_audit_routes_require_authentication(app: Application) -> laravel::Result<()> {
    let random_id = Uuid::new_v4();

    app.get("/api/v1/risk/status").await.assert_status(401);
    app.post("/api/v1/risk/reset-circuit-breaker")
        .json(json!({
            "exchange_account_id": random_id,
            "confirm": true,
            "reason": "test",
        }))
        .await
        .assert_status(401);
    app.get("/api/v1/users/audit-logs").await.assert_status(401);
    app.post("/risk/circuit-breaker-resets")
        .form(json!({
            "exchange_account_id": random_id,
            "confirm": true,
        }))
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn redis_distributed_lock_enforces_fencing_token_and_contention(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let key = format!("lock:risk:test:{}", Uuid::new_v4());

    let token1 = redis_risk::acquire_lock(&key, 10)
        .await?
        .expect("first lock acquisition should succeed");
    let contended = redis_risk::acquire_lock(&key, 10).await?;
    assert!(contended.is_none(), "second acquisition should be blocked while held");

    let wrong_release = redis_risk::release_lock(&key, "wrong-token").await?;
    assert!(!wrong_release, "wrong fencing token must not release lock");

    let still_held = redis_risk::acquire_lock(&key, 10).await?;
    assert!(still_held.is_none(), "lock must remain held after wrong token");

    let released = redis_risk::release_lock(&key, &token1).await?;
    assert!(released, "valid fencing token must release lock");

    let token2 = redis_risk::acquire_lock(&key, 10)
        .await?
        .expect("lock should be acquirable after release");
    assert_ne!(token1, token2);
    assert!(redis_risk::release_lock(&key, &token2).await?);

    Ok(())
}

#[laravel::test]
async fn compute_loss_pct_uses_exact_decimal_math(app: Application) -> laravel::Result<()> {
    let _ = &app;
    assert_eq!(compute_loss_pct(&dec("14.50"), &dec("1000.00")), dec("1.4500"));
    assert_eq!(compute_loss_pct(&dec("50.00"), &dec("1000.00")), dec("5.0000"));
    assert_eq!(compute_loss_pct(&dec("0"), &dec("1000.00")), dec("0.0000"));
    assert_eq!(compute_loss_pct(&dec("10.00"), &dec("0")), dec("0.0000"));
    Ok(())
}

#[laravel::test]
async fn api_risk_status_returns_user_accounts_and_filters_cross_tenant(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other_user = User::factory().create().await?;

    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let account1 = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .default_account()
        .state(|a, _| a.label("Mainnet Primary"))
        .create()
        .await?;

    let other_account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &other_user)
        .default_account()
        .state(|a, _| a.label("Other Account"))
        .create()
        .await?;

    let res = app
        .get("/api/v1/risk/status")
        .acting_as(&user)
        .header("x-trace-id", "trace-risk-status-1")
        .await;

    res.assert_status(200)
        .assert_header("x-trace-id", "trace-risk-status-1")
        .assert_json_path("success", true)
        .assert_json_path("data.risk_statuses.0.exchange_account_id", account1.id.to_string())
        .assert_json_path("data.risk_statuses.0.label", "Mainnet Primary")
        .assert_json_path("data.risk_statuses.0.daily_loss_limit_pct", "5.00")
        .assert_json_path("data.risk_statuses.0.circuit_breaker_status", "NORMAL")
        .assert_json_path("data.risk_statuses.0.cumulative_loss_pct", "0");

    let filtered = app
        .get(format!("/api/v1/risk/status?exchange_account_id={}", account1.id))
        .acting_as(&user)
        .await;
    filtered
        .assert_status(200)
        .assert_json_path("data.risk_statuses.0.exchange_account_id", account1.id.to_string());

    app.get(format!("/api/v1/risk/status?exchange_account_id={}", other_account.id))
        .acting_as(&user)
        .await
        .assert_status(404);

    Ok(())
}

#[laravel::test]
async fn record_realized_loss_trips_circuit_breaker_at_threshold_and_writes_audit_event(
    app: Application,
) -> laravel::Result<()> {
    let _ = &app;
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .default_account()
        .create()
        .await?;
    redis_risk::clear_circuit_breaker_data(account.id).await?;

    // Loss 1: 20 USDT out of 1000 USDT = 2.0000% (< 5.00%) -> should NOT trip
    let ledger1 = record_realized_loss(user.id, account.id, dec("20.00"), dec("1000.00"), dec("5.00")).await?;
    assert!(!ledger1.circuit_breaker_triggered);
    assert_eq!(ledger1.cumulative_realized_loss, dec("20.00000000"));
    assert_eq!(ledger1.current_equity, dec("980.00000000"));

    let acct_mid = ExchangeAccount::find_or_fail(account.id).await?;
    assert_eq!(acct_mid.circuit_breaker_status, "NORMAL");
    assert!(!redis_risk::is_circuit_breaker_locked(account.id).await?);

    // Loss 2: +30 USDT -> total 50 USDT out of 1000 USDT = 5.0000% (>= 5.00%) -> MUST trip
    record_realized_loss(user.id, account.id, dec("30.00"), dec("1000.00"), dec("5.00")).await?;

    let acct_after = ExchangeAccount::find_or_fail(account.id).await?;
    assert_eq!(acct_after.circuit_breaker_status, "LOCKED");
    assert!(acct_after.circuit_breaker_until.is_some());
    assert!(redis_risk::is_circuit_breaker_locked(account.id).await?);

    let ledger2 = DailyRiskLedger::query()
        .filter(DailyRiskLedger::exchange_account_id.eq(account.id))
        .first()
        .await?
        .expect("ledger should exist");
    assert!(ledger2.circuit_breaker_triggered);
    assert!(ledger2.triggered_at.is_some());

    let tripped_events = TradeEvent::query()
        .filter(
            TradeEvent::user_id.eq(user.id)
                & TradeEvent::exchange_account_id.eq(account.id)
                & TradeEvent::event_type.eq("CIRCUIT_BREAKER_TRIPPED"),
        )
        .get()
        .await?;
    assert_eq!(
        tripped_events.len(),
        1,
        "CIRCUIT_BREAKER_TRIPPED audit event must be created"
    );

    // Additional loss while already LOCKED should update ledger without duplicating TRIPPED audit spam
    record_realized_loss(user.id, account.id, dec("10.00"), dec("1000.00"), dec("5.00")).await?;
    let tripped_events_after = TradeEvent::query()
        .filter(
            TradeEvent::user_id.eq(user.id)
                & TradeEvent::exchange_account_id.eq(account.id)
                & TradeEvent::event_type.eq("CIRCUIT_BREAKER_TRIPPED"),
        )
        .get()
        .await?;
    assert_eq!(tripped_events_after.len(), 1);

    redis_risk::clear_circuit_breaker_data(account.id).await?;
    Ok(())
}

#[laravel::test]
async fn api_reset_circuit_breaker_validates_authorizes_and_resets_db_and_redis(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other_user = User::factory().create().await?;

    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .default_account()
        .create()
        .await?;
    let other_account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &other_user)
        .default_account()
        .create()
        .await?;

    redis_risk::clear_circuit_breaker_data(account.id).await?;
    record_realized_loss(user.id, account.id, dec("60.00"), dec("1000.00"), dec("5.00")).await?;
    assert!(redis_risk::is_circuit_breaker_locked(account.id).await?);

    // confirm: false -> 422
    app.post("/api/v1/risk/reset-circuit-breaker")
        .acting_as(&user)
        .json(json!({
            "exchange_account_id": account.id,
            "confirm": false,
            "reason": "Too early",
        }))
        .await
        .assert_status(422);

    // Cross-tenant -> 404
    app.post("/api/v1/risk/reset-circuit-breaker")
        .acting_as(&user)
        .json(json!({
            "exchange_account_id": other_account.id,
            "confirm": true,
            "reason": "Cross tenant attempt",
        }))
        .await
        .assert_status(404);

    // Concurrent reset lock held -> 409 DUPLICATE_ACTION_IN_PROGRESS
    let reset_lock_key = redis_risk::reset_lock_key(account.id);
    let held_token = redis_risk::acquire_lock(&reset_lock_key, 10)
        .await?
        .expect("test lock should be acquired");
    app.post("/api/v1/risk/reset-circuit-breaker")
        .acting_as(&user)
        .json(json!({
            "exchange_account_id": account.id,
            "confirm": true,
            "reason": "Concurrent attempt",
        }))
        .await
        .assert_status(409)
        .assert_json_path("error.code", "DUPLICATE_ACTION_IN_PROGRESS");
    assert!(redis_risk::release_lock(&reset_lock_key, &held_token).await?);

    // Valid reset -> 200
    let res = app
        .post("/api/v1/risk/reset-circuit-breaker")
        .acting_as(&user)
        .header("x-trace-id", "trace-reset-1")
        .json(json!({
            "exchange_account_id": account.id,
            "confirm": true,
            "reason": "Reviewed market volatility",
        }))
        .await;

    res.assert_status(200)
        .assert_header("x-trace-id", "trace-reset-1")
        .assert_json_path("success", true)
        .assert_json_path("data.risk_status.exchange_account_id", account.id.to_string())
        .assert_json_path("data.risk_status.circuit_breaker_status", "NORMAL")
        .assert_json_path("data.risk_status.cumulative_loss_pct", "0");

    let refreshed_account = ExchangeAccount::find_or_fail(account.id).await?;
    assert_eq!(refreshed_account.circuit_breaker_status, "NORMAL");
    assert!(refreshed_account.circuit_breaker_until.is_none());
    assert!(!redis_risk::is_circuit_breaker_locked(account.id).await?);
    assert_eq!(redis_risk::rolling_loss(account.id).await?, dec("0"));

    let ledger = DailyRiskLedger::query()
        .filter(DailyRiskLedger::exchange_account_id.eq(account.id))
        .first()
        .await?
        .expect("ledger should exist");
    assert!(ledger.reset_at.is_some());
    assert_eq!(ledger.reset_reason.as_deref(), Some("Reviewed market volatility"));

    let reset_event = TradeEvent::query()
        .filter(
            TradeEvent::user_id.eq(user.id)
                & TradeEvent::exchange_account_id.eq(account.id)
                & TradeEvent::event_type.eq("CIRCUIT_BREAKER_RESET"),
        )
        .first()
        .await?;
    assert!(reset_event.is_some());

    Ok(())
}

#[laravel::test]
async fn web_reset_circuit_breaker_and_risk_index_props_work(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .default_account()
        .create()
        .await?;

    redis_risk::clear_circuit_breaker_data(account.id).await?;
    record_realized_loss(user.id, account.id, dec("55.00"), dec("1000.00"), dec("5.00")).await?;

    app.post("/risk/circuit-breaker-resets")
        .acting_as(&user)
        .from("/risk")
        .form(json!({
            "exchange_account_id": account.id,
            "confirm": true,
            "reason": "Manual web reset",
        }))
        .await
        .assert_redirect_to("/risk")
        .assert_session_has("success", "Circuit breaker reset successfully.");

    let page = app.get("/risk").acting_as(&user).await;
    page.assert_status(200)
        .assert_inertia()
        .component("Risk/Index")
        .equals("risk_statuses.0.exchange_account_id", account.id.to_string())
        .equals("risk_statuses.0.circuit_breaker_status", "NORMAL")
        .equals("audit_logs.0.event_type", "CIRCUIT_BREAKER_RESET");

    Ok(())
}

#[laravel::test]
async fn api_users_audit_logs_returns_only_authenticated_user_events(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other_user = User::factory().create().await?;

    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &other_user)
        .create()
        .await?;

    // 1. SETTINGS_UPDATED for user and other_user
    app.put("/api/v1/users/settings")
        .acting_as(&user)
        .json(json!({
            "risk_per_trade_pct": "1.50",
            "daily_loss_limit_pct": "5.00",
            "default_leverage": 10,
            "max_concurrent_trades": 3,
            "max_fomo_deviation_pct": "1.50",
            "default_tp_allocations": ["50.00", "30.00", "20.00"],
            "is_bot_paused": false,
        }))
        .await
        .assert_status(200);

    app.put("/api/v1/users/settings")
        .acting_as(&other_user)
        .json(json!({
            "risk_per_trade_pct": "2.00",
            "daily_loss_limit_pct": "6.00",
            "default_leverage": 15,
            "max_concurrent_trades": 4,
            "max_fomo_deviation_pct": "2.00",
            "default_tp_allocations": ["50.00", "50.00"],
            "is_bot_paused": true,
        }))
        .await
        .assert_status(200);

    // 2. CREDENTIAL_ADDED, CREDENTIAL_DEFAULT_CHANGED, CREDENTIAL_SHREDDED for user
    let cred1 = app
        .post("/api/v1/users/credentials")
        .acting_as(&user)
        .json(json!({
            "exchange_code": "MOCK",
            "label": "Mock Primary",
            "is_testnet": true,
            "is_default": true,
            "api_key": "mock_key_valid_alpha",
            "api_secret": "mock_secret_valid_alpha",
        }))
        .await;
    cred1.assert_status(201);
    let cred1_id: String = cred1.json()["data"]["exchange_account"]["id"]
        .as_str()
        .expect("cred1 id")
        .to_owned();

    let cred2 = app
        .post("/api/v1/users/credentials")
        .acting_as(&user)
        .json(json!({
            "exchange_code": "MOCK",
            "label": "Mock Secondary",
            "is_testnet": true,
            "is_default": false,
            "api_key": "mock_key_valid_beta",
            "api_secret": "mock_secret_valid_beta",
        }))
        .await;
    cred2.assert_status(201);
    let cred2_id: String = cred2.json()["data"]["exchange_account"]["id"]
        .as_str()
        .expect("cred2 id")
        .to_owned();

    app.post(format!("/api/v1/users/credentials/{cred2_id}/default"))
        .acting_as(&user)
        .await
        .assert_status(200);

    app.delete(format!("/api/v1/users/credentials/{cred1_id}"))
        .acting_as(&user)
        .await
        .assert_status(200);

    let logs_res = app
        .get("/api/v1/users/audit-logs?limit=20")
        .acting_as(&user)
        .header("x-trace-id", "trace-audit-1")
        .await;

    logs_res
        .assert_status(200)
        .assert_header("x-trace-id", "trace-audit-1")
        .assert_json_path("success", true);

    let logs = logs_res.json()["data"]["audit_logs"]
        .as_array()
        .expect("audit_logs array")
        .clone();

    let uid_i64 = i64::try_from(user.id).expect("valid user id");
    assert!(logs.iter().all(|row| row["user_id"].as_i64() == Some(uid_i64)));

    let event_types: Vec<&str> = logs.iter().filter_map(|row| row["event_type"].as_str()).collect();
    assert!(event_types.contains(&"SETTINGS_UPDATED"));
    assert!(event_types.contains(&"CREDENTIAL_ADDED"));
    assert!(event_types.contains(&"CREDENTIAL_DEFAULT_CHANGED"));
    assert!(event_types.contains(&"CREDENTIAL_SHREDDED"));

    Ok(())
}

#[laravel::test]
async fn web_reset_circuit_breaker_enforces_cross_user_404_without_unlocking(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let intruder = User::factory().create().await?;

    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &owner)
        .create()
        .await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &intruder)
        .create()
        .await?;

    let owner_account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &owner)
        .default_account()
        .create()
        .await?;

    redis_risk::clear_circuit_breaker_data(owner_account.id).await?;
    record_realized_loss(owner.id, owner_account.id, dec("60.00"), dec("1000.00"), dec("5.00")).await?;
    assert!(redis_risk::is_circuit_breaker_locked(owner_account.id).await?);

    app.post("/risk/circuit-breaker-resets")
        .acting_as(&intruder)
        .from("/risk")
        .form(json!({
            "exchange_account_id": owner_account.id,
            "confirm": true,
            "reason": "Cross tenant web reset attempt",
        }))
        .await
        .assert_status(404);

    let owner_account_after = ExchangeAccount::find_or_fail(owner_account.id).await?;
    assert_eq!(owner_account_after.circuit_breaker_status, "LOCKED");
    assert!(redis_risk::is_circuit_breaker_locked(owner_account.id).await?);

    let reset_events = TradeEvent::query()
        .filter(
            TradeEvent::exchange_account_id.eq(owner_account.id) & TradeEvent::event_type.eq("CIRCUIT_BREAKER_RESET"),
        )
        .count()
        .await?;
    assert_eq!(reset_events, 0);

    redis_risk::clear_circuit_breaker_data(owner_account.id).await?;
    Ok(())
}

#[laravel::test]
async fn api_reset_circuit_breaker_returns_409_bot_paused_when_paused(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other_user = User::factory().create().await?;

    let mut profile = UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .paused()
        .create()
        .await?;

    let account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .default_account()
        .create()
        .await?;
    let other_account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &other_user)
        .default_account()
        .create()
        .await?;

    redis_risk::clear_circuit_breaker_data(account.id).await?;
    record_realized_loss(user.id, account.id, dec("60.00"), dec("1000.00"), dec("5.00")).await?;
    assert!(redis_risk::is_circuit_breaker_locked(account.id).await?);

    // Cross-tenant check still wins with 404 even when the caller's bot is paused
    app.post("/api/v1/risk/reset-circuit-breaker")
        .acting_as(&user)
        .json(json!({
            "exchange_account_id": other_account.id,
            "confirm": true,
            "reason": "Cross tenant while paused",
        }))
        .await
        .assert_status(404);

    // Own account reset is blocked with 409 BOT_PAUSED while is_bot_paused = true
    app.post("/api/v1/risk/reset-circuit-breaker")
        .acting_as(&user)
        .json(json!({
            "exchange_account_id": account.id,
            "confirm": true,
            "reason": "Attempt while bot paused",
        }))
        .await
        .assert_status(409)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "BOT_PAUSED");

    let locked_after = ExchangeAccount::find_or_fail(account.id).await?;
    assert_eq!(locked_after.circuit_breaker_status, "LOCKED");
    assert!(redis_risk::is_circuit_breaker_locked(account.id).await?);

    // Unpausing allows circuit breaker reset to succeed
    update!(profile { is_bot_paused: false }).await?;
    app.post("/api/v1/risk/reset-circuit-breaker")
        .acting_as(&user)
        .json(json!({
            "exchange_account_id": account.id,
            "confirm": true,
            "reason": "Resume and reset",
        }))
        .await
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.risk_status.circuit_breaker_status", "NORMAL");

    redis_risk::clear_circuit_breaker_data(account.id).await?;
    Ok(())
}

#[laravel::test]
async fn ensure_daily_equity_snapshot_is_idempotent_and_upgrades_zero(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let user = User::factory().create().await?;
    let account_a = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .default_account()
        .create()
        .await?;
    let account_b = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .create()
        .await?;

    let first = ensure_daily_equity_snapshot(user.id, account_a.id, dec("220.00")).await?;
    assert_eq!(first, dec("220.00"));

    // Subsequent call on same UTC day must not overwrite positive snapshot
    let second = ensure_daily_equity_snapshot(user.id, account_a.id, dec("180.00")).await?;
    assert_eq!(second, dec("220.00"));

    // Existing row with starting_equity = 0 should be upgraded
    let today = laravel::now().date();
    DailyRiskLedger::create()
        .user_id(user.id)
        .exchange_account_id(account_b.id)
        .trade_date(today)
        .starting_equity(dec("0.00"))
        .current_equity(dec("0.00"))
        .await?;

    let upgraded = ensure_daily_equity_snapshot(user.id, account_b.id, dec("250.00")).await?;
    assert_eq!(upgraded, dec("250.00"));

    Ok(())
}
