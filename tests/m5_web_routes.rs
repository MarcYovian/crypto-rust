use std::time::Duration;

use app::actions::{execution, market_data, risk};
use app::http::handlers::ws::CandlePubSubHub;
use app::models::{
    Exchange, ExchangeAccount, ExchangeCredentialSecret, Instrument, Order, OrderFill, Signal, Trade, TradeEvent,
    TradeTarget, User, UserTradingProfile,
};
use app::services::crypto_vault::{CryptoVault, SecretString};
use app::services::{redis_ns, redis_risk, ws_publisher};
use laravel::db;
use laravel::numeric::Decimal as DbDecimal;
use laravel::redis;
use laravel::str::Uuid;
use laravel::testing::prelude::*;

fn dec(s: &str) -> DbDecimal {
    s.parse::<DbDecimal>().expect("valid decimal")
}

async fn mock_exchange() -> laravel::Result<Exchange> {
    Exchange::first_where(Exchange::code.eq("MOCK"))
        .await?
        .ok_or_else(|| laravel::Error::msg("MOCK exchange must exist in seeded exchanges"))
}

async fn create_mock_account_with_secret(
    user: &User,
    label: &str,
    api_key: &str,
    api_secret: &str,
    passphrase: Option<&str>,
) -> laravel::Result<ExchangeAccount> {
    let exchange = mock_exchange().await?;
    let exchange_id = exchange.id;
    let label_owned = label.to_owned();
    let account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, user)
        .default_account()
        .state(move |a, _| {
            a.exchange_id(exchange_id)
                .label(label_owned.clone())
                .is_testnet(true)
                .permissions_verified(true)
                .can_trade(true)
                .can_withdraw(false)
        })
        .create()
        .await?;

    let enc = CryptoVault::encrypt_credentials(
        user.id,
        &SecretString::new(api_key),
        &SecretString::new(api_secret),
        passphrase.map(SecretString::new).as_ref(),
    )?;

    let mut secret_create = ExchangeCredentialSecret::create()
        .exchange_account_id(account.id)
        .api_key_masked(enc.api_key_masked)
        .encrypted_api_key(enc.encrypted_api_key)
        .encrypted_api_secret(enc.encrypted_api_secret)
        .api_key_iv(enc.api_key_iv)
        .api_secret_iv(enc.api_secret_iv)
        .api_key_auth_tag(enc.api_key_auth_tag)
        .api_secret_auth_tag(enc.api_secret_auth_tag)
        .key_salt(enc.key_salt);

    if let (Some(ep), Some(piv), Some(ptag)) = (enc.encrypted_passphrase, enc.passphrase_iv, enc.passphrase_auth_tag) {
        secret_create = secret_create
            .encrypted_passphrase(ep)
            .passphrase_iv(piv)
            .passphrase_auth_tag(ptag);
    }

    secret_create.await?;

    Ok(account)
}

async fn create_signal_and_trade(
    user: &User,
    account: &ExchangeAccount,
    instrument: &Instrument,
    status: &str,
    planned_entry: &str,
    stop_loss: &str,
) -> laravel::Result<(Signal, Trade)> {
    let exchange_id = instrument.exchange_id;
    let ticker = instrument.ticker.clone();
    let entry_dec = dec(planned_entry);
    let sl_dec = dec(stop_loss);
    let signal = Signal::factory()
        .for_(Signal::user, user)
        .for_(Signal::instrument, instrument)
        .state(move |s, _| {
            s.exchange_id(exchange_id)
                .raw_symbol(ticker.clone())
                .side("LONG")
                .proposed_order_type("MARKET")
                .validation_status("VALID")
                .entry_min(entry_dec.clone())
                .entry_max(entry_dec.clone())
                .stop_loss(sl_dec.clone())
        })
        .create()
        .await?;

    let trade = Trade::create()
        .id(Uuid::new_v4())
        .user_id(user.id)
        .signal_id(signal.id)
        .exchange_account_id(account.id)
        .instrument_id(instrument.id)
        .status(status)
        .side("LONG")
        .position_mode("ONE_WAY")
        .margin_mode("ISOLATED")
        .leverage(5)
        .planned_entry(dec(planned_entry))
        .stop_loss(dec(stop_loss))
        .current_stop_loss(dec(stop_loss))
        .lot_size(dec("0.01"))
        .remaining_qty(dec("0.01"))
        .initial_margin(dec("10.00"))
        .risk_amount_usdt(dec("5.00"))
        .risk_pct_snapshot(dec("1.00"))
        .approval_expires_at(laravel::now().timestamp() + 15.minutes())
        .await?;

    TradeTarget::create()
        .id(Uuid::new_v4())
        .trade_id(trade.id)
        .target_index(1_i16)
        .target_price(dec("68000.0"))
        .allocation_pct(dec("100.00"))
        .sl_action_on_hit("NONE")
        .await?;

    Ok((signal, trade))
}

#[laravel::test]
async fn unauthenticated_requests_to_m5_web_routes_redirect_to_login(app: Application) -> laravel::Result<()> {
    let random_id = Uuid::new_v4();

    app.get("/signals")
        .await
        .assert_status(302)
        .assert_redirect_to("/login");
    app.post("/signals")
        .form(json!({ "raw_text": "BTCUSDT LONG" }))
        .await
        .assert_status(302)
        .assert_redirect_to("/login");
    app.get("/trades").await.assert_status(302).assert_redirect_to("/login");
    app.get(format!("/trades/{random_id}"))
        .await
        .assert_status(302)
        .assert_redirect_to("/login");
    app.post(format!("/trades/{random_id}/approve"))
        .await
        .assert_status(302)
        .assert_redirect_to("/login");
    app.post(format!("/trades/{random_id}/reject"))
        .await
        .assert_status(302)
        .assert_redirect_to("/login");
    app.post(format!("/trades/{random_id}/emergency-close"))
        .await
        .assert_status(302)
        .assert_redirect_to("/login");
    app.get("/market-data")
        .await
        .assert_status(302)
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn risk_banner_shared_prop_reflects_guest_and_authenticated_tenant_state(
    app: Application,
) -> laravel::Result<()> {
    let guest_res = app.get("/login").await;
    guest_res
        .assert_status(200)
        .assert_inertia()
        .equals("risk_banner", serde_json::Value::Null);

    let user = User::factory().create().await?;
    let other_user = User::factory().create().await?;

    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .state(|p, _| p.is_bot_paused(true))
        .create()
        .await?;

    let until = laravel::now().timestamp() + 1.hours();
    ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .locked(until)
        .state(|a, _| a.label("Active Locked").is_active(true))
        .create()
        .await?;

    ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .locked(until)
        .state(|a, _| a.label("Inactive Locked").is_active(false))
        .create()
        .await?;

    ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &other_user)
        .locked(until)
        .state(|a, _| a.label("Other User Locked").is_active(true))
        .create()
        .await?;

    let auth_res = app.get("/dashboard").acting_as(&user).await;
    auth_res
        .assert_status(200)
        .assert_inertia()
        .component("Dashboard/Index")
        .equals("risk_banner.is_bot_paused", true)
        .equals("risk_banner.locked_accounts_count", 1);

    Ok(())
}

#[laravel::test]
async fn dashboard_shares_active_trades_risk_statuses_and_worker_health_without_infra_fields(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let account = create_mock_account_with_secret(&user, "Dash Mock", "k1", "s1", None).await?;
    let exchange = mock_exchange().await?;
    let instrument = Instrument::factory()
        .state(move |i, _| i.exchange_id(exchange.id).price_scale(1_i16).volume_scale(3_i16))
        .create()
        .await?;

    for idx in 0..11 {
        let _ = create_signal_and_trade(
            &user,
            &account,
            &instrument,
            if idx % 2 == 0 { "OPEN" } else { "PENDING_APPROVAL" },
            "65000.0",
            "63000.0",
        )
        .await?;
    }
    let (_, closed_trade) =
        create_signal_and_trade(&user, &account, &instrument, "CLOSED", "65000.0", "63000.0").await?;

    let _ = redis::del(redis_ns::key("worker:heartbeat")).await;
    let _ = redis::del(redis_ns::key("worker:heartbeat:autopilot")).await;
    let _ = redis::del(redis_ns::key("stream:mark_price:last")).await;

    let offline_res = app.get("/dashboard").acting_as(&user).await;
    let offline_page = offline_res.assert_status(200).assert_inertia();
    offline_page
        .component("Dashboard/Index")
        .equals("worker_health.autopilot.online", false)
        .equals("worker_health.market_ingest.online", false)
        .has("risk_statuses")
        .satisfies("active_trades", |v: serde_json::Value| {
            let arr = v.as_array().expect("active_trades array");
            arr.len() == 10
                && arr
                    .iter()
                    .all(|t| t["status"] != "CLOSED" && t["id"] != closed_trade.id.to_string())
        });

    let body_offline = serde_json::to_string(&offline_page.page().props)?.to_ascii_lowercase();
    assert!(!body_offline.contains("postgres"), "must not expose postgres status");
    assert!(!body_offline.contains("redis"), "must not expose redis status");

    let now_secs = laravel::now().timestamp().as_second();
    redis::set_ex(
        redis_ns::key("worker:heartbeat"),
        json!({ "timestamp": now_secs }).to_string(),
        60.seconds(),
    )
    .await?;
    redis::set_ex(
        redis_ns::key("stream:mark_price:last"),
        now_secs.to_string(),
        60.seconds(),
    )
    .await?;

    let online_res = app.get("/dashboard").acting_as(&user).await;
    let online_page = online_res.assert_status(200).assert_inertia();
    online_page
        .component("Dashboard/Index")
        .equals("worker_health.autopilot.online", true)
        .equals("worker_health.market_ingest.online", true)
        .satisfies("worker_health.autopilot.age_seconds", |v: serde_json::Value| {
            v.as_i64().is_some_and(|age| age <= 60)
        });

    let _ = redis::del(redis_ns::key("worker:heartbeat")).await;
    let _ = redis::del(redis_ns::key("worker:heartbeat:autopilot")).await;
    let _ = redis::del(redis_ns::key("stream:mark_price:last")).await;

    Ok(())
}

#[laravel::test]
async fn ws_hub_forwards_and_isolates_user_trade_and_risk_events_from_mutations(
    app: Application,
) -> laravel::Result<()> {
    let _ = &app;
    let user = User::factory().create().await?;
    let other_user = User::factory().create().await?;

    let hub = CandlePubSubHub::global();
    hub.ensure_redis_listener().await?;

    let mut rx_trade = hub.subscribe(&format!("trade:user:{}", user.id)).await;
    let mut rx_risk = hub.subscribe(&format!("risk:user:{}", user.id)).await;
    let mut rx_other_trade = hub.subscribe(&format!("trade:user:{}", other_user.id)).await;

    ws_publisher::publish_trade_update(
        user.id,
        json!({
            "trade_id": Uuid::new_v4(),
            "status": "OPEN",
        }),
    );

    let msg = tokio::time::timeout(Duration::from_secs(3), rx_trade.recv())
        .await
        .expect("timed out waiting for direct trade_update")
        .expect("trade_update channel closed");
    let parsed: serde_json::Value = serde_json::from_str(&msg)?;
    assert_eq!(parsed["type"], "trade_update");
    assert_eq!(parsed["status"], "OPEN");

    assert!(
        tokio::time::timeout(Duration::from_millis(150), rx_other_trade.recv())
            .await
            .is_err(),
        "other user must not receive user's trade_update"
    );

    let account = create_mock_account_with_secret(&user, "WS Mock", "k2", "s2", None).await?;
    let exchange = mock_exchange().await?;
    let instrument = Instrument::factory()
        .state(move |i, _| i.exchange_id(exchange.id).price_scale(1_i16).volume_scale(3_i16))
        .create()
        .await?;
    let (_, trade) =
        create_signal_and_trade(&user, &account, &instrument, "PENDING_APPROVAL", "65000.0", "63000.0").await?;

    execution::reject_trade(&user, trade.id)
        .await
        .expect("reject_trade succeeds");

    let reject_msg = tokio::time::timeout(Duration::from_secs(3), rx_trade.recv())
        .await
        .expect("timed out waiting for reject_trade ws event")
        .expect("trade channel closed");
    let reject_json: serde_json::Value = serde_json::from_str(&reject_msg)?;
    assert_eq!(reject_json["type"], "trade_update");
    assert_eq!(reject_json["trade_id"], trade.id.to_string());
    assert_eq!(reject_json["status"], "REJECTED");

    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;
    redis_risk::clear_circuit_breaker_data(account.id).await?;
    let _ = risk::reset_circuit_breaker(&user, account.id, true, Some("Manual reset test".to_owned())).await?;

    let risk_msg = tokio::time::timeout(Duration::from_secs(3), rx_risk.recv())
        .await
        .expect("timed out waiting for reset_circuit_breaker ws event")
        .expect("risk channel closed");
    let risk_json: serde_json::Value = serde_json::from_str(&risk_msg)?;
    assert_eq!(risk_json["type"], "risk_update");
    assert_eq!(risk_json["exchange_account_id"], account.id.to_string());
    assert_eq!(risk_json["circuit_breaker_status"], "NORMAL");

    Ok(())
}

#[laravel::test]
async fn signals_index_store_and_status_filter_work(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let account = create_mock_account_with_secret(&user, "Signals Mock", "k3", "s3", None).await?;
    let exchange = mock_exchange().await?;
    let _instrument = Instrument::factory()
        .state(move |i, _| {
            i.exchange_id(exchange.id)
                .ticker("BTCUSDT")
                .base_currency("BTC")
                .quote_currency("USDT")
                .price_scale(1_i16)
                .volume_scale(3_i16)
        })
        .create()
        .await?;

    let valid_signal_text = "BTCUSDT LONG\nEntry: 64000\nSL: 62000\nTP1: 66000\nTP2: 68000\nTP3: 70000";
    let ok_res = app
        .post("/signals")
        .acting_as(&user)
        .header("referer", "/signals")
        .form(json!({
            "raw_text": valid_signal_text,
            "exchange_account_id": account.id,
            "channel_source": "web_test",
            "create_trade": true,
        }))
        .await;
    ok_res
        .assert_status(302)
        .assert_redirect_to("/signals")
        .assert_session_has("success", "Signal parsed and trade queued for approval.");

    let created_trade = Trade::query()
        .filter(Trade::user_id.eq(user.id))
        .first()
        .await?
        .expect("trade created from valid signal");
    assert_eq!(created_trade.status, "PENDING_APPROVAL");

    let bad_res = app
        .post("/signals")
        .acting_as(&user)
        .header("referer", "/signals")
        .form(json!({
            "raw_text": "not a valid crypto signal at all",
            "exchange_account_id": account.id,
        }))
        .await;
    bad_res
        .assert_status(302)
        .assert_redirect_to("/signals")
        .assert_session_has("error", "missing trading symbol");

    let rejected_index = app.get("/signals?validation_status=REJECTED").acting_as(&user).await;
    let rejected_page = rejected_index.assert_status(200).assert_inertia();
    assert_eq!(rejected_page.page().component, "Signals/Index");
    rejected_page.satisfies("signals", |v: serde_json::Value| {
        let arr = v.as_array().expect("signals array");
        arr.len() == 1 && arr[0]["validation_status"] == "REJECTED"
    });

    let valid_index = app.get("/signals?validation_status=VALID").acting_as(&user).await;
    let valid_page = valid_index.assert_status(200).assert_inertia();
    assert_eq!(valid_page.page().component, "Signals/Index");
    valid_page
        .equals("filters.validation_status", "VALID")
        .has("exchange_accounts")
        .satisfies("signals", |v: serde_json::Value| {
            let arr = v.as_array().expect("signals array");
            arr.len() == 1 && arr[0]["validation_status"] == "VALID"
        });

    Ok(())
}

#[laravel::test]
async fn trades_index_show_actions_and_cross_tenant_404_isolation(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other_user = User::factory().create().await?;

    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let account = create_mock_account_with_secret(&user, "Trades Mock", "k4", "s4", None).await?;
    redis_risk::clear_circuit_breaker_data(account.id).await?;
    let exchange = mock_exchange().await?;
    let instrument = Instrument::factory()
        .state(move |i, _| {
            i.exchange_id(exchange.id)
                .ticker("ETHUSDT")
                .base_currency("ETH")
                .quote_currency("USDT")
                .price_scale(1_i16)
                .volume_scale(3_i16)
        })
        .create()
        .await?;

    let (_, trade_for_show) = create_signal_and_trade(&user, &account, &instrument, "OPEN", "2500.0", "2400.0").await?;

    let regular_order = Order::create()
        .id(Uuid::new_v4())
        .user_id(user.id)
        .trade_id(trade_for_show.id)
        .purpose("ENTRY")
        .order_category("REGULAR")
        .order_type("MARKET")
        .side("BUY")
        .position_side("BOTH")
        .client_order_id(format!("entry-{}", Uuid::new_v4()))
        .quantity(dec("0.100"))
        .executed_quantity(dec("0.100"))
        .avg_fill_price(dec("2500.0"))
        .status("FILLED")
        .await?;

    OrderFill::create()
        .id(Uuid::new_v4())
        .trade_id(trade_for_show.id)
        .order_id(regular_order.id)
        .exchange_trade_id(format!("fill-{}", Uuid::new_v4()))
        .price(dec("2500.0"))
        .quantity(dec("0.100"))
        .quote_qty(dec("250.0"))
        .commission(dec("0.10"))
        .commission_asset("USDT")
        .commission_usdt(dec("0.10"))
        .realized_pnl(dec("0"))
        .is_maker(false)
        .filled_at(laravel::now().timestamp())
        .await?;

    Order::create()
        .id(Uuid::new_v4())
        .user_id(user.id)
        .trade_id(trade_for_show.id)
        .purpose("SL")
        .order_category("ALGO_CONDITIONAL")
        .order_type("STOP_MARKET")
        .side("SELL")
        .position_side("BOTH")
        .client_order_id(format!("sl-{}", Uuid::new_v4()))
        .trigger_price(dec("2400.0"))
        .quantity(dec("0.100"))
        .executed_quantity(dec("0"))
        .status("NEW")
        .reduce_only(true)
        .await?;

    TradeEvent::create()
        .id(Uuid::new_v4())
        .user_id(user.id)
        .trade_id(trade_for_show.id)
        .event_type("TRADE_OPENED")
        .payload(json!({ "source": "test" }))
        .await?;

    let index_res = app.get("/trades?status=OPEN").acting_as(&user).await;
    let index_page = index_res.assert_status(200).assert_inertia();
    assert_eq!(index_page.page().component, "Trades/Index");
    index_page
        .equals("filters.status", "OPEN")
        .has("exchange_accounts")
        .satisfies("trades", |v: serde_json::Value| {
            v.as_array()
                .is_some_and(|arr| arr.iter().any(|t| t["id"] == trade_for_show.id.to_string()))
        });

    let show_res = app.get(format!("/trades/{}", trade_for_show.id)).acting_as(&user).await;
    let show_page = show_res.assert_status(200).assert_inertia();
    assert_eq!(show_page.page().component, "Trades/Show");
    show_page
        .equals("trade.id", trade_for_show.id.to_string())
        .equals("exchange_account.id", account.id.to_string())
        .satisfies("trade.targets", |v: serde_json::Value| {
            v.as_array().is_some_and(|a| a.len() == 1)
        })
        .satisfies("trade.events", |v: serde_json::Value| {
            v.as_array().is_some_and(|a| a.len() == 1)
        })
        .satisfies("trade.orders", |v: serde_json::Value| {
            let orders = v.as_array().expect("orders array");
            let has_regular_with_fill = orders
                .iter()
                .any(|o| o["order_category"] == "REGULAR" && o["fills"].as_array().is_some_and(|f| f.len() == 1));
            let has_algo = orders.iter().any(|o| o["order_category"] == "ALGO_CONDITIONAL");
            has_regular_with_fill && has_algo
        });

    // Cross-tenant 404 isolation on GET + all 3 POST routes
    app.get(format!("/trades/{}", trade_for_show.id))
        .acting_as(&other_user)
        .await
        .assert_status(404);
    app.post(format!("/trades/{}/approve", trade_for_show.id))
        .acting_as(&other_user)
        .await
        .assert_status(404);
    app.post(format!("/trades/{}/reject", trade_for_show.id))
        .acting_as(&other_user)
        .await
        .assert_status(404);
    app.post(format!("/trades/{}/emergency-close", trade_for_show.id))
        .acting_as(&other_user)
        .await
        .assert_status(404);

    // Reject action
    let (_, rejectable) =
        create_signal_and_trade(&user, &account, &instrument, "PENDING_APPROVAL", "2500.0", "2400.0").await?;
    app.post(format!("/trades/{}/reject", rejectable.id))
        .acting_as(&user)
        .header("referer", "/trades")
        .await
        .assert_status(302)
        .assert_redirect_to("/trades")
        .assert_session_has("success", "Trade rejected.");
    assert_eq!(Trade::find_or_fail(rejectable.id).await?.status, "REJECTED");

    // Approve action (executes via MockConnector)
    let (_, approvable) =
        create_signal_and_trade(&user, &account, &instrument, "PENDING_APPROVAL", "3200.0", "3000.0").await?;
    app.post(format!("/trades/{}/approve", approvable.id))
        .acting_as(&user)
        .header("referer", "/trades")
        .await
        .assert_status(302)
        .assert_redirect_to("/trades")
        .assert_session_has("success", "Trade approved and executed.");
    assert_eq!(Trade::find_or_fail(approvable.id).await?.status, "OPEN");

    // Emergency close action
    app.post(format!("/trades/{}/emergency-close", approvable.id))
        .acting_as(&user)
        .header("referer", "/trades")
        .await
        .assert_status(302)
        .assert_redirect_to("/trades")
        .assert_session_has("success", "Trade emergency closed.");
    assert_eq!(Trade::find_or_fail(approvable.id).await?.status, "CLOSED");

    Ok(())
}

#[laravel::test]
async fn market_data_index_renders_and_filters_by_symbol(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let inst_btc = Instrument::factory()
        .binance()
        .state(|i, _| i.is_active(true).is_streaming(true))
        .create()
        .await?;
    let inst_eth = Instrument::factory()
        .binance()
        .state(|i, _| i.is_active(true).is_streaming(true))
        .create()
        .await?;

    let funding_rate = dec("0.00010000");
    let mark_price = dec("65000.00000000");
    db::query!(
        "INSERT INTO market_funding_rates (instrument_id, funding_time, funding_rate, mark_price)
         VALUES ({inst_btc.id}, to_timestamp(1765000000), {funding_rate}, {mark_price})"
    )
    .insert()
    .await?;

    let sum = dec("1234.50000000");
    let sum_val = dec("80000000.00000000");
    db::query!(
        "INSERT INTO market_open_interest (instrument_id, sampled_at, sum_open_interest, sum_open_interest_val)
         VALUES ({inst_btc.id}, to_timestamp(1765000300), {sum}, {sum_val})"
    )
    .insert()
    .await?;

    market_data::record_issue(inst_btc.id, "1m", "GAP", Some(1_765_000_000_000), None, Some("gap")).await?;
    market_data::record_issue(inst_eth.id, "5m", "ZERO_VOLUME", None, None, None).await?;

    let res = app
        .get(format!("/market-data?symbol={}", inst_btc.ticker.to_ascii_lowercase()))
        .acting_as(&user)
        .await;
    let page = res.assert_status(200).assert_inertia();
    assert_eq!(page.page().component, "MarketData/Index");
    page.equals("filters.symbol", inst_btc.ticker.clone())
        .has("instruments")
        .satisfies("funding_rates", |v: serde_json::Value| {
            let arr = v.as_array().expect("funding_rates");
            !arr.is_empty() && arr.iter().all(|r| r["ticker"] == inst_btc.ticker)
        })
        .satisfies("open_interest", |v: serde_json::Value| {
            let arr = v.as_array().expect("open_interest");
            !arr.is_empty() && arr.iter().all(|r| r["ticker"] == inst_btc.ticker)
        })
        .satisfies("issues", |v: serde_json::Value| {
            let arr = v.as_array().expect("issues");
            !arr.is_empty() && arr.iter().all(|r| r["instrument_id"] == inst_btc.id)
        });

    Ok(())
}

#[laravel::test]
async fn m5_inertia_responses_never_leak_encrypted_or_plaintext_secrets(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let api_key = "PLAINTEXT_TEST_API_KEY_9876543210";
    let api_secret = "PLAINTEXT_TEST_API_SECRET_0123456789";
    let passphrase = "PLAINTEXT_TEST_PASSPHRASE_XYZ";

    let account = create_mock_account_with_secret(&user, "Secret Check", api_key, api_secret, Some(passphrase)).await?;
    let secret_row = ExchangeCredentialSecret::find_or_fail(account.id).await?;
    let exchange = mock_exchange().await?;
    let instrument = Instrument::factory()
        .state(move |i, _| i.exchange_id(exchange.id).price_scale(1_i16).volume_scale(3_i16))
        .create()
        .await?;
    let (_, trade) = create_signal_and_trade(&user, &account, &instrument, "OPEN", "65000.0", "63000.0").await?;

    let mut forbidden = vec![
        api_key,
        api_secret,
        passphrase,
        &secret_row.encrypted_api_key,
        &secret_row.encrypted_api_secret,
        &secret_row.key_salt,
    ];
    if let Some(ref pw) = user.password {
        forbidden.push(pw.as_str());
    }

    for path in [
        "/dashboard".to_owned(),
        "/signals".to_owned(),
        "/trades".to_owned(),
        format!("/trades/{}", trade.id),
        "/market-data".to_owned(),
    ] {
        let res = app.get(&path).acting_as(&user).await;
        res.assert_status(200);
        let body = res.text();
        for needle in &forbidden {
            assert!(
                !body.contains(needle),
                "secret or sensitive material `{needle}` leaked in `{path}` response"
            );
        }
    }

    Ok(())
}
