use std::str::FromStr;

use app::http::handlers::ws::CandlePubSubHub;
use app::models::{Instrument, PriceAlert, User, UserTelegramIdentity};
use app::services::binance_market_stream::TickerSnapshot;
use app::services::price_alert_evaluator::{PriceAlertEvaluator, TriggeredAlertEvent};
use app::services::redis_ns;
use laravel::db;
use laravel::numeric::Decimal as DbDecimal;
use laravel::redis::{self, Subscription};
use laravel::str::Uuid;
use laravel::stream::StreamExt;
use laravel::task;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use rust_decimal::Decimal;
use serde_json::json;

fn dec(value: &str) -> Decimal {
    Decimal::from_str(value).expect("valid decimal")
}

fn db_dec(value: &str) -> DbDecimal {
    value.parse().expect("valid decimal")
}

fn alert_payload(instrument_id: i32, condition: &str, target_price: &str) -> serde_json::Value {
    json!({
        "instrument_id": instrument_id,
        "condition": condition,
        "target_price": target_price,
        "message": "Watch this level",
    })
}

async fn next_reload(subscription: &mut Subscription) -> laravel::Result<String> {
    let message = task::timeout(5.seconds(), subscription.next())
        .await
        .map_err(|_| laravel::Error::msg("timed out waiting for alerts:reload"))?
        .expect("alerts:reload message");

    Ok(message.text().to_string())
}

fn snapshot(symbol: &str, price: &str) -> TickerSnapshot {
    let price = dec(price);
    TickerSnapshot {
        symbol: symbol.to_owned(),
        last_price: price,
        price_change: Decimal::ZERO,
        price_change_pct: Decimal::ZERO,
        high_24h: price,
        low_24h: price,
        volume_24h: Decimal::ZERO,
        quote_volume_24h: Decimal::ZERO,
        mark_price: None,
        funding_rate: None,
        next_funding_time: None,
        updated_at: 1_767_571_200,
    }
}

async fn create_alert(
    user: &User,
    instrument_id: i32,
    condition: &str,
    target_price: &str,
    is_repeating: bool,
    notify_telegram: bool,
) -> laravel::Result<PriceAlert> {
    PriceAlert::create()
        .user_id(user.id)
        .instrument_id(instrument_id)
        .condition(condition)
        .target_price(db_dec(target_price))
        .message("Custom alert message")
        .is_active(true)
        .is_repeating(is_repeating)
        .notify_telegram(notify_telegram)
        .await
}

#[laravel::test]
async fn alerts_require_authentication(app: Application) -> laravel::Result<()> {
    let alert_id = Uuid::new_v4();

    app.get("/api/v1/alerts").await.assert_status(401);
    app.post("/api/v1/alerts")
        .json(json!({
            "instrument_id": 1,
            "condition": "crossing_up",
            "target_price": "100"
        }))
        .await
        .assert_status(401);
    app.put(format!("/api/v1/alerts/{alert_id}"))
        .json(json!({ "is_active": false }))
        .await
        .assert_status(401);
    app.delete(format!("/api/v1/alerts/{alert_id}"))
        .await
        .assert_status(401);

    Ok(())
}

#[laravel::test]
async fn alerts_crud_lifecycle_lists_filters_orders_and_publishes_reload(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;
    let other_instrument = Instrument::factory().binance().create().await?;

    let mut reload = redis::default_connection()?
        .subscribe(redis_ns::channel(app::actions::alerts::ALERTS_RELOAD_CHANNEL))
        .await?;

    let create_res = app
        .post("/api/v1/alerts")
        .acting_as(&user)
        .json(json!({
            "instrument_id": instrument.id,
            "condition": "CROSSING_UP",
            "target_price": "95000.0000000000",
            "message": "  breakout level  ",
        }))
        .await;
    create_res
        .assert_status(201)
        .assert_json_path("success", true)
        .assert_json_path("data.ticker", instrument.ticker.clone())
        .assert_json_path("data.condition", "crossing_up")
        .assert_json_path("data.target_price", "95000")
        .assert_json_path("data.message", "breakout level")
        .assert_json_path("data.is_active", true)
        .assert_json_path("data.is_repeating", false)
        .assert_json_path("data.notify_telegram", true)
        .assert_json_path("data.triggered_at", serde_json::Value::Null);

    let create_body: serde_json::Value = serde_json::from_str(&create_res.text()).expect("json");
    let first_id = Uuid::parse_str(create_body["data"]["id"].as_str().expect("id")).expect("uuid");
    assert_eq!(next_reload(&mut reload).await?, "reload");

    let second_res = app
        .post("/api/v1/alerts")
        .acting_as(&user)
        .json(json!({
            "instrument_id": other_instrument.id,
            "condition": "crossing_down",
            "target_price": "100.50",
            "is_active": false,
            "is_repeating": true,
            "notify_telegram": false,
        }))
        .await;
    second_res
        .assert_status(201)
        .assert_json_path("data.target_price", "100.5")
        .assert_json_path("data.is_active", false)
        .assert_json_path("data.is_repeating", true)
        .assert_json_path("data.notify_telegram", false);

    let second_body: serde_json::Value = serde_json::from_str(&second_res.text()).expect("json");
    let second_id = Uuid::parse_str(second_body["data"]["id"].as_str().expect("id")).expect("uuid");
    assert_eq!(next_reload(&mut reload).await?, "reload");

    let base = 1_700_200_000_i64;
    let base_plus = base + 60;
    db::query!("UPDATE price_alerts SET created_at = to_timestamp({base}) WHERE id = {first_id}")
        .update()
        .await?;
    db::query!("UPDATE price_alerts SET created_at = to_timestamp({base_plus}) WHERE id = {second_id}")
        .update()
        .await?;

    let list_res = app.get("/api/v1/alerts").acting_as(&user).await;
    list_res
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.0.id", second_id.to_string())
        .assert_json_path("data.1.id", first_id.to_string());

    let list_body: serde_json::Value = serde_json::from_str(&list_res.text()).expect("json");
    let alerts = list_body["data"].as_array().expect("alerts");
    assert_eq!(alerts.len(), 2);
    assert_eq!(alerts[0]["ticker"], json!(other_instrument.ticker));
    assert_eq!(alerts[1]["ticker"], json!(instrument.ticker));

    app.get(format!("/api/v1/alerts?instrument_id={}", instrument.id))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_json_path("data.0.id", first_id.to_string());
    let filtered: serde_json::Value = serde_json::from_str(
        &app.get(format!("/api/v1/alerts?instrument_id={}", other_instrument.id))
            .acting_as(&user)
            .await
            .text(),
    )
    .expect("json");
    assert_eq!(filtered["data"].as_array().expect("alerts").len(), 1);

    let update_res = app
        .put(format!("/api/v1/alerts/{first_id}"))
        .acting_as(&user)
        .json(json!({ "target_price": "96000.5" }))
        .await;
    update_res
        .assert_status(200)
        .assert_json_path("data.target_price", "96000.5")
        .assert_json_path("data.condition", "crossing_up")
        .assert_json_path("data.message", "breakout level")
        .assert_json_path("data.is_active", true)
        .assert_json_path("data.is_repeating", false)
        .assert_json_path("data.notify_telegram", true);
    assert_eq!(next_reload(&mut reload).await?, "reload");

    let clear_res = app
        .put(format!("/api/v1/alerts/{first_id}"))
        .acting_as(&user)
        .json(json!({ "message": null }))
        .await;
    clear_res
        .assert_status(200)
        .assert_json_path("data.message", "")
        .assert_json_path("data.target_price", "96000.5");
    assert_eq!(next_reload(&mut reload).await?, "reload");

    let empty_res = app
        .put(format!("/api/v1/alerts/{first_id}"))
        .acting_as(&user)
        .json(json!({ "message": "" }))
        .await;
    empty_res.assert_status(200).assert_json_path("data.message", "");
    assert_eq!(next_reload(&mut reload).await?, "reload");

    let toggle_res = app
        .put(format!("/api/v1/alerts/{first_id}"))
        .acting_as(&user)
        .json(json!({ "is_active": false, "notify_telegram": false }))
        .await;
    toggle_res
        .assert_status(200)
        .assert_json_path("data.is_active", false)
        .assert_json_path("data.notify_telegram", false)
        .assert_json_path("data.condition", "crossing_up");
    assert_eq!(next_reload(&mut reload).await?, "reload");

    app.delete(format!("/api/v1/alerts/{first_id}"))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_json_path("data.deleted", true);
    assert_eq!(next_reload(&mut reload).await?, "reload");

    assert!(PriceAlert::find(first_id).await?.is_none());
    assert!(PriceAlert::find(second_id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn alerts_validation_rejects_invalid_payloads(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;
    let inactive = Instrument::factory().binance().inactive().create().await?;

    let post = async |payload: serde_json::Value| app.post("/api/v1/alerts").acting_as(&user).json(payload).await;

    post(json!({
        "instrument_id": instrument.id,
        "condition": "sideways",
        "target_price": "100"
    }))
    .await
    .assert_status(422);

    post(json!({
        "instrument_id": instrument.id,
        "condition": "crossing_up",
        "target_price": 0
    }))
    .await
    .assert_status(422);

    post(json!({
        "instrument_id": instrument.id,
        "condition": "crossing_up",
        "target_price": -5
    }))
    .await
    .assert_status(422);

    post(json!({
        "instrument_id": instrument.id,
        "condition": "crossing_up",
        "target_price": "NaN"
    }))
    .await
    .assert_status(422);

    post(json!({
        "instrument_id": inactive.id,
        "condition": "crossing_up",
        "target_price": "100"
    }))
    .await
    .assert_status(422);

    post(json!({
        "instrument_id": 999_999,
        "condition": "crossing_up",
        "target_price": "100"
    }))
    .await
    .assert_status(422);

    post(json!({
        "instrument_id": instrument.id,
        "condition": "crossing_up",
        "target_price": "100",
        "message": "x".repeat(241)
    }))
    .await
    .assert_status(422);

    let create_res = post(alert_payload(instrument.id, "crossing", "100")).await;
    create_res.assert_status(201);
    let body: serde_json::Value = serde_json::from_str(&create_res.text()).expect("json");
    let alert_id = body["data"]["id"].as_str().expect("id").to_owned();

    app.put(format!("/api/v1/alerts/{alert_id}"))
        .acting_as(&user)
        .json(json!({ "target_price": 0 }))
        .await
        .assert_status(422);
    app.put(format!("/api/v1/alerts/{alert_id}"))
        .acting_as(&user)
        .json(json!({ "condition": "invalid" }))
        .await
        .assert_status(422);
    app.put(format!("/api/v1/alerts/{alert_id}"))
        .acting_as(&user)
        .json(json!({ "is_active": null }))
        .await
        .assert_status(422);

    Ok(())
}

#[laravel::test]
async fn alerts_are_isolated_across_users(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;

    let create_res = app
        .post("/api/v1/alerts")
        .acting_as(&owner)
        .json(alert_payload(instrument.id, "crossing_up", "100"))
        .await;
    create_res.assert_status(201);
    let body: serde_json::Value = serde_json::from_str(&create_res.text()).expect("json");
    let alert_id = Uuid::parse_str(body["data"]["id"].as_str().expect("id")).expect("uuid");

    app.put(format!("/api/v1/alerts/{alert_id}"))
        .acting_as(&other)
        .json(json!({ "target_price": "200" }))
        .await
        .assert_status(404);
    app.delete(format!("/api/v1/alerts/{alert_id}"))
        .acting_as(&other)
        .await
        .assert_status(404);

    let other_list = app.get("/api/v1/alerts").acting_as(&other).await;
    other_list.assert_status(200).assert_json_path("data", json!([]));

    let owner_list = app.get("/api/v1/alerts").acting_as(&owner).await;
    owner_list
        .assert_status(200)
        .assert_json_path("data.0.id", alert_id.to_string());

    Ok(())
}

#[laravel::test]
async fn layouts_accept_expanded_indicator_types(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;

    let create_res = app
        .post("/api/v1/layouts")
        .acting_as(&user)
        .json(json!({
            "name": "Expanded Indicators",
            "instrument_id": instrument.id,
            "timeframe": "15m",
            "settings": {"theme": "obsidian"},
            "indicators": [
                {"indicator_type": "vwap", "params": {}, "style": {}},
                {"indicator_type": "ATR", "params": {"period": 14}, "style": {}},
                {"indicator_type": "stoch", "params": {}, "style": {}},
                {"indicator_type": "supertrend", "params": {}, "style": {}}
            ]
        }))
        .await;
    create_res
        .assert_status(201)
        .assert_json_path("data.layout.indicators.0.indicator_type", "VWAP")
        .assert_json_path("data.layout.indicators.1.indicator_type", "ATR")
        .assert_json_path("data.layout.indicators.2.indicator_type", "STOCH")
        .assert_json_path("data.layout.indicators.3.indicator_type", "SUPERTREND");

    let create_body: serde_json::Value = serde_json::from_str(&create_res.text()).expect("json");
    let layout_id = create_body["data"]["layout"]["id"].as_str().expect("id").to_owned();

    app.put(format!("/api/v1/layouts/{layout_id}"))
        .acting_as(&user)
        .json(json!({
            "name": "Expanded Indicators Updated",
            "instrument_id": instrument.id,
            "timeframe": "1h",
            "settings": {"theme": "obsidian"},
            "indicators": [
                {"indicator_type": "supertrend", "params": {}, "style": {}},
                {"indicator_type": "vwap", "params": {}, "style": {}}
            ]
        }))
        .await
        .assert_status(200)
        .assert_json_path("data.layout.indicators.0.indicator_type", "SUPERTREND")
        .assert_json_path("data.layout.indicators.1.indicator_type", "VWAP");

    Ok(())
}

#[laravel::test]
async fn price_alert_evaluator_fires_one_shot_and_repeating_alerts_with_pubsub(
    _app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;
    let ticker = instrument.ticker.to_ascii_uppercase();
    UserTelegramIdentity::factory().recycle(&user).create().await?;

    let one_shot = create_alert(&user, instrument.id, "crossing_up", "100", false, false).await?;
    let repeating = create_alert(&user, instrument.id, "crossing_down", "98", true, true).await?;

    let hub = CandlePubSubHub::global();
    hub.ensure_redis_listener().await?;
    let alert_channel = format!("alert:user:{}", user.id);
    let mut receiver = hub.subscribe(&alert_channel).await;

    let mut evaluator = PriceAlertEvaluator::new().await?;

    let first = evaluator.evaluate_snapshots(&[snapshot(&ticker, "95")]).await?;
    assert!(first.is_empty());
    assert_eq!(evaluator.prev_price(&ticker), Some(dec("95")));

    let second = evaluator.evaluate_snapshots(&[snapshot(&ticker, "101")]).await?;
    assert_eq!(second.len(), 1);
    let one_shot_event = &second[0];
    assert_eq!(one_shot_event.event_type, "alert");
    assert_eq!(one_shot_event.id, one_shot.id);
    assert_eq!(one_shot_event.user_id, user.id);
    assert_eq!(one_shot_event.instrument_id, instrument.id);
    assert_eq!(one_shot_event.ticker, ticker);
    assert_eq!(one_shot_event.condition, "crossing_up");
    assert_eq!(one_shot_event.target_price, "100");
    assert_eq!(one_shot_event.triggered_price, "101");
    assert_eq!(one_shot_event.message, "Custom alert message");

    let one_shot_message = task::timeout(5.seconds(), receiver.recv())
        .await
        .map_err(|_| laravel::Error::msg("timed out waiting for one-shot alert"))?
        .expect("one-shot alert message");
    let one_shot_payload: TriggeredAlertEvent = serde_json::from_str(&one_shot_message).expect("triggered alert JSON");
    assert_eq!(one_shot_payload, *one_shot_event);

    let one_shot_after = PriceAlert::find(one_shot.id).await?.expect("one-shot alert");
    assert!(one_shot_after.triggered_at.is_some());
    assert!(!one_shot_after.is_active);

    let third = evaluator.evaluate_snapshots(&[snapshot(&ticker, "97")]).await?;
    assert_eq!(third.len(), 1);
    assert_eq!(third[0].id, repeating.id);
    assert_eq!(third[0].condition, "crossing_down");
    assert_eq!(third[0].target_price, "98");
    assert_eq!(third[0].triggered_price, "97");

    let repeating_message = task::timeout(5.seconds(), receiver.recv())
        .await
        .map_err(|_| laravel::Error::msg("timed out waiting for repeating alert"))?
        .expect("repeating alert message");
    let repeating_payload: TriggeredAlertEvent =
        serde_json::from_str(&repeating_message).expect("triggered alert JSON");
    assert_eq!(repeating_payload.id, repeating.id);

    let repeating_after = PriceAlert::find(repeating.id).await?.expect("repeating alert");
    assert!(repeating_after.triggered_at.is_some());
    assert!(repeating_after.is_active);

    evaluator.evaluate_snapshots(&[snapshot(&ticker, "101")]).await?;
    let fifth = evaluator.evaluate_snapshots(&[snapshot(&ticker, "97")]).await?;
    assert_eq!(fifth.len(), 1);
    assert_eq!(fifth[0].id, repeating.id);

    let reload_instrument = Instrument::factory().binance().create().await?;
    let reload_ticker = reload_instrument.ticker.to_ascii_uppercase();
    evaluator.evaluate_snapshots(&[snapshot(&reload_ticker, "95")]).await?;
    assert_eq!(evaluator.prev_price(&reload_ticker), Some(dec("95")));

    let reloaded_alert = create_alert(&user, reload_instrument.id, "crossing_up", "100", false, false).await?;
    evaluator.reload().await?;
    assert_eq!(evaluator.prev_price(&reload_ticker), Some(dec("95")));
    assert!(evaluator.active_alert_count() >= 1);

    let after_reload = evaluator.evaluate_snapshots(&[snapshot(&reload_ticker, "101")]).await?;
    assert!(
        after_reload
            .iter()
            .any(|event| event.id == reloaded_alert.id && event.ticker == reload_ticker),
        "a reloaded alert must evaluate on the very next tick"
    );

    Ok(())
}

#[laravel::test]
async fn triggered_alert_event_serializes_type_and_timestamps(_app: Application) -> laravel::Result<()> {
    let event = TriggeredAlertEvent {
        event_type: "alert".to_owned(),
        id: Uuid::new_v4(),
        user_id: 42,
        instrument_id: 7,
        ticker: "BTCUSDT".to_owned(),
        condition: "crossing_up".to_owned(),
        target_price: "95000".to_owned(),
        triggered_price: "95001".to_owned(),
        message: "breakout".to_owned(),
        triggered_at: Timestamp::from_second(1_767_571_200).expect("timestamp"),
    };

    let value: serde_json::Value = serde_json::from_str(&serde_json::to_string(&event)?)?;
    assert_eq!(value["type"], "alert");
    assert_eq!(value["id"], event.id.to_string());
    assert_eq!(value["user_id"], 42);
    assert_eq!(value["instrument_id"], 7);
    assert_eq!(value["ticker"], "BTCUSDT");
    assert_eq!(value["target_price"], "95000");
    assert_eq!(value["triggered_price"], "95001");

    Ok(())
}
