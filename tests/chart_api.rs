use std::str::FromStr;
use std::time::Duration;

use app::actions::candles::{build_candle_fetch_lock_key, load_bars};
use app::actions::instruments::{
    BINANCE_MISS_SYNC_COOLDOWN_KEY, BINANCE_SYNC_LOCK_KEY, BINANCE_SYNCED_MARKER_KEY, find_active_by_id,
};
use app::http::handlers::ws::CandlePubSubHub;
use app::models::{ChartLayout, ExchangeAccount, Instrument, LayoutIndicator, Signal, Trade, TradeTarget, User};
use app::services::binance_market_stream::{RedisCandlePayload, STREAM_SUBSCRIBE_CHANNEL};
use app::services::kline_aggregator::{CandleBar, ChartTimeframe};
use app::services::redis_ns;
use laravel::db;
use laravel::redis::{self, Commands};
use laravel::stream::StreamExt;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use rust_decimal::Decimal;
use serde_json::json;
use uuid::Uuid;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn dec(value: &str) -> Decimal {
    Decimal::from_str(value).expect("valid decimal")
}

fn db_dec(value: &str) -> laravel::numeric::Decimal {
    value.parse().expect("valid decimal")
}

async fn insert_candle_1m(
    instrument_id: i32,
    time_secs: i64,
    open: &str,
    high: &str,
    low: &str,
    close: &str,
    volume: &str,
) -> laravel::Result<()> {
    let open = db_dec(open);
    let high = db_dec(high);
    let low = db_dec(low);
    let close = db_dec(close);
    let volume = db_dec(volume);

    db::query!(
        "INSERT INTO candles_1m (time, instrument_id, open, high, low, close, volume)
         VALUES (to_timestamp({time_secs}), {instrument_id}, {open}, {high}, {low}, {close}, {volume})
         ON CONFLICT (instrument_id, time) DO UPDATE
         SET open = EXCLUDED.open,
             high = EXCLUDED.high,
             low = EXCLUDED.low,
             close = EXCLUDED.close,
             volume = EXCLUDED.volume"
    )
    .insert()
    .await?;

    Ok(())
}

#[laravel::test]
async fn chart_routes_require_authentication(app: Application) -> laravel::Result<()> {
    let random_id = Uuid::new_v4();

    app.get("/api/v1/instruments").await.assert_status(401);
    app.get("/api/v1/candles?instrument_id=1&tf=1m")
        .await
        .assert_status(401);
    app.get("/api/v1/layouts").await.assert_status(401);
    app.post("/api/v1/layouts")
        .json(json!({
            "name": "Test",
            "instrument_id": 1,
            "timeframe": "1m",
            "settings": {"theme":"obsidian"},
            "indicators": []
        }))
        .await
        .assert_status(401);
    app.get(format!("/api/v1/layouts/{random_id}")).await.assert_status(401);
    app.put(format!("/api/v1/layouts/{random_id}"))
        .json(json!({
            "name": "Test",
            "instrument_id": 1,
            "timeframe": "1m",
            "settings": {"theme":"obsidian"},
            "indicators": []
        }))
        .await
        .assert_status(401);
    app.delete(format!("/api/v1/layouts/{random_id}"))
        .await
        .assert_status(401);

    app.get("/chart").await.assert_redirect_to("/login");
    app.get("/ws").await.assert_redirect_to("/login");
    app.get("/ws")
        .header("accept", "application/json")
        .await
        .assert_status(401);

    let auth_user = User::factory().create().await?;
    // Authenticated request without WebSocket upgrade headers reaches handler and returns 400.
    app.get("/ws").acting_as(&auth_user).await.assert_status(400);

    Ok(())
}

#[laravel::test]
async fn ws_rejects_missing_or_mismatched_origin_with_403(app: Application) -> laravel::Result<()> {
    let auth_user = User::factory().create().await?;

    // Missing Origin on WebSocket upgrade request is rejected with 403.
    app.get("/ws")
        .acting_as(&auth_user)
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
        .header("sec-websocket-version", "13")
        .await
        .assert_status(403);

    // Mismatched Origin on WebSocket upgrade request is rejected with 403.
    app.get("/ws")
        .acting_as(&auth_user)
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
        .header("sec-websocket-version", "13")
        .header("origin", "https://evil.example")
        .await
        .assert_status(403);

    // Mismatched port Origin is also rejected with 403.
    app.get("/ws")
        .acting_as(&auth_user)
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
        .header("sec-websocket-version", "13")
        .header("origin", "http://localhost:9999")
        .await
        .assert_status(403);

    // Matching APP_URL Origin passes origin validation (reaches OnUpgrade check -> 426 in TestRequest).
    let app_origin = app.config().app.url.clone();
    let allowed_res = app
        .get("/ws")
        .acting_as(&auth_user)
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
        .header("sec-websocket-version", "13")
        .header("origin", &app_origin)
        .await;
    assert_ne!(allowed_res.status().as_u16(), 403);

    Ok(())
}

#[laravel::test]
async fn instruments_index_returns_active_filtered_list(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    // Migration seeds active BINANCE_FUTURES instruments including 1000PEPEUSDT.
    let pepe = Instrument::query()
        .filter(Instrument::ticker.eq("1000PEPEUSDT"))
        .first_or_fail()
        .await?;
    let inactive = Instrument::factory().binance().inactive().create().await?;
    let non_streaming = Instrument::factory().binance().create().await?;

    let res = app.get("/api/v1/instruments?q=PEPE").acting_as(&user).await;

    res.assert_ok()
        .assert_json_path("success", true)
        .assert_json_path("data.instruments.0.ticker", "1000PEPEUSDT")
        .assert_json_path("data.instruments.0.exchange_code", "BINANCE_FUTURES")
        .assert_json_path("data.instruments.0.is_active", true);

    let body: serde_json::Value = serde_json::from_str(&res.text()).expect("json");
    let instruments = body["data"]["instruments"].as_array().expect("instruments array");
    assert_eq!(instruments.len(), 1);
    assert_eq!(instruments[0]["id"], json!(pepe.id));
    assert!(instruments[0]["timezone"].is_string());
    assert!(instruments[0]["is_24_7"].is_boolean());
    assert!(instruments[0].get("tick_size").is_some());

    // Inactive and non-streaming instruments should not be returned.
    let res_all = app.get("/api/v1/instruments").acting_as(&user).await;
    res_all.assert_ok();
    let body_all: serde_json::Value = serde_json::from_str(&res_all.text()).expect("json");
    let all = body_all["data"]["instruments"].as_array().expect("array");
    assert!(all.iter().all(|i| i["id"] != json!(inactive.id)));
    assert!(all.iter().all(|i| i["id"] != json!(non_streaming.id)));

    Ok(())
}

#[laravel::test]
async fn candles_endpoint_queries_1m_and_5m_and_handles_errors(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;
    let inactive = Instrument::factory().binance().inactive().create().await?;

    // 1_700_000_100 is divisible by 300 so both 1m candles land inside the exact 5m bucket.
    let base = 1_700_000_100_i64;
    insert_candle_1m(instrument.id, base, "100.0", "110.0", "99.0", "105.0", "10.0").await?;
    insert_candle_1m(instrument.id, base + 60, "105.0", "112.0", "104.0", "108.0", "7.5").await?;

    // 1m query
    let res_1m = app
        .get(format!(
            "/api/v1/candles?instrument_id={}&tf=1m&limit=10",
            instrument.id
        ))
        .acting_as(&user)
        .await;
    res_1m
        .assert_ok()
        .assert_json_path("success", true)
        .assert_json_path("data.instrument_id", instrument.id)
        .assert_json_path("data.ticker", instrument.ticker.clone())
        .assert_json_path("data.tf", "1m");

    let body_1m: serde_json::Value = serde_json::from_str(&res_1m.text()).expect("json");
    let candles_1m = body_1m["data"]["candles"].as_array().expect("candles");
    assert_eq!(candles_1m.len(), 2);
    assert_eq!(candles_1m[0]["time"], json!(base));
    assert_eq!(candles_1m[1]["time"], json!(base + 60));
    assert_eq!(candles_1m[0]["is_closed"], json!(true));
    // Decimal strings (no float numbers)
    assert!(candles_1m[0]["open"].is_string());
    assert!(candles_1m[0]["volume"].is_string());
    assert_eq!(dec(candles_1m[0]["open"].as_str().unwrap()), dec("100.0"));
    assert_eq!(dec(candles_1m[0]["high"].as_str().unwrap()), dec("110.0"));
    assert_eq!(dec(candles_1m[0]["low"].as_str().unwrap()), dec("99.0"));
    assert_eq!(dec(candles_1m[0]["close"].as_str().unwrap()), dec("105.0"));
    assert_eq!(dec(candles_1m[0]["volume"].as_str().unwrap()), dec("10.0"));

    // 5m query (continuous aggregate, real-time view).
    let res_5m = app
        .get(format!(
            "/api/v1/candles?instrument_id={}&tf=5m&limit=10",
            instrument.id
        ))
        .acting_as(&user)
        .await;
    res_5m.assert_ok().assert_json_path("data.tf", "5m");

    let body_5m: serde_json::Value = serde_json::from_str(&res_5m.text()).expect("json");
    let candles_5m = body_5m["data"]["candles"].as_array().expect("candles");
    assert_eq!(candles_5m.len(), 1);
    assert_eq!(candles_5m[0]["time"], json!(base));
    assert_eq!(dec(candles_5m[0]["open"].as_str().unwrap()), dec("100.0"));
    assert_eq!(dec(candles_5m[0]["high"].as_str().unwrap()), dec("112.0"));
    assert_eq!(dec(candles_5m[0]["low"].as_str().unwrap()), dec("99.0"));
    assert_eq!(dec(candles_5m[0]["close"].as_str().unwrap()), dec("108.0"));
    assert_eq!(dec(candles_5m[0]["volume"].as_str().unwrap()), dec("17.5"));

    // `to` filter excludes last candle.
    let res_to = app
        .get(format!(
            "/api/v1/candles?instrument_id={}&tf=1m&to={}&limit=10",
            instrument.id,
            base + 60
        ))
        .acting_as(&user)
        .await;
    let body_to: serde_json::Value = serde_json::from_str(&res_to.text()).expect("json");
    let candles_to = body_to["data"]["candles"].as_array().expect("candles");
    assert_eq!(candles_to.len(), 1);
    assert_eq!(candles_to[0]["time"], json!(base));

    // limit clamp
    let res_limit = app
        .get(format!("/api/v1/candles?instrument_id={}&tf=1m&limit=1", instrument.id))
        .acting_as(&user)
        .await;
    let body_limit: serde_json::Value = serde_json::from_str(&res_limit.text()).expect("json");
    let candles_limit = body_limit["data"]["candles"].as_array().expect("candles");
    assert_eq!(candles_limit.len(), 1);

    // 4h timeframe -> 200
    app.get(format!("/api/v1/candles?instrument_id={}&tf=4h", instrument.id))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.tf", "4h");

    // Invalid tf -> 422
    app.get(format!("/api/v1/candles?instrument_id={}&tf=6h", instrument.id))
        .acting_as(&user)
        .await
        .assert_status(422)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "INVALID_TIMEFRAME")
        .assert_json_path("error.details.0.field", "tf");

    // Missing/inactive instrument -> 404
    app.get(format!("/api/v1/candles?instrument_id={}&tf=1m", inactive.id))
        .acting_as(&user)
        .await
        .assert_status(404)
        .assert_json_path("error.code", "INSTRUMENT_NOT_FOUND");

    app.get("/api/v1/candles?instrument_id=999999&tf=1m")
        .acting_as(&user)
        .await
        .assert_status(404)
        .assert_json_path("error.code", "INSTRUMENT_NOT_FOUND");

    Ok(())
}

#[laravel::test]
async fn candles_endpoint_merges_redis_live_bar(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;

    // Use a "current" bucket so live merge applies (to is none).
    let now_secs = laravel::now().timestamp().as_second();
    let bucket = now_secs.div_euclid(60) * 60;
    let prev = bucket - 60;

    insert_candle_1m(instrument.id, prev, "100.0", "101.0", "99.0", "100.5", "5.0").await?;
    insert_candle_1m(instrument.id, bucket, "100.5", "102.0", "100.0", "101.0", "1.0").await?;

    // Redis live bar for same bucket should REPLACE last bar (no duplicate timestamp).
    let live_replace = RedisCandlePayload::from_bar(
        &instrument.ticker,
        ChartTimeframe::M1,
        CandleBar {
            time: bucket,
            open: dec("100.5"),
            high: dec("103.0"),
            low: dec("100.0"),
            close: dec("102.5"),
            volume: dec("2.5"),
            is_closed: false,
        },
    );
    let key_1m = redis_ns::key(&format!("live:{}:1m", instrument.ticker));
    let payload_json = serde_json::to_string(&live_replace)?;
    let _: () = redis::default_connection()?
        .pipeline(|pipe| {
            pipe.set_ex(&key_1m, &payload_json, 60_u64).ignore();
        })
        .await?;

    let res = app
        .get(format!(
            "/api/v1/candles?instrument_id={}&tf=1m&limit=10",
            instrument.id
        ))
        .acting_as(&user)
        .await;
    res.assert_ok();
    let body: serde_json::Value = serde_json::from_str(&res.text()).expect("json");
    let candles = body["data"]["candles"].as_array().expect("candles");
    assert_eq!(candles.len(), 2);
    assert_eq!(candles[1]["time"], json!(bucket));
    assert_eq!(dec(candles[1]["close"].as_str().unwrap()), dec("102.5"));
    assert_eq!(dec(candles[1]["volume"].as_str().unwrap()), dec("2.5"));
    assert_eq!(candles[1]["is_closed"], json!(false));

    // Redis live bar newer than last DB bar should APPEND.
    let next_bucket = bucket + 60;
    let live_append = RedisCandlePayload::from_bar(
        &instrument.ticker,
        ChartTimeframe::M1,
        CandleBar {
            time: next_bucket,
            open: dec("102.5"),
            high: dec("104.0"),
            low: dec("102.0"),
            close: dec("103.5"),
            volume: dec("1.0"),
            is_closed: false,
        },
    );
    let payload_json = serde_json::to_string(&live_append)?;
    let _: () = redis::default_connection()?
        .pipeline(|pipe| {
            pipe.set_ex(&key_1m, &payload_json, 60_u64).ignore();
        })
        .await?;

    let res2 = app
        .get(format!(
            "/api/v1/candles?instrument_id={}&tf=1m&limit=10",
            instrument.id
        ))
        .acting_as(&user)
        .await;
    let body2: serde_json::Value = serde_json::from_str(&res2.text()).expect("json");
    let candles2 = body2["data"]["candles"].as_array().expect("candles");
    assert_eq!(candles2.len(), 3);
    assert_eq!(candles2[2]["time"], json!(next_bucket));
    assert_eq!(dec(candles2[2]["close"].as_str().unwrap()), dec("103.5"));

    // 5m live merge replacement + `to <= bucket_5m` pagination guard.
    let bucket_5m = now_secs.div_euclid(300) * 300;
    let key_5m = redis_ns::key(&format!("live:{}:5m", instrument.ticker));
    let live_5m = RedisCandlePayload::from_bar(
        &instrument.ticker,
        ChartTimeframe::M5,
        CandleBar {
            time: bucket_5m,
            open: dec("99.0"),
            high: dec("109.0"),
            low: dec("98.5"),
            close: dec("107.25"),
            volume: dec("42.0"),
            is_closed: false,
        },
    );
    let live_5m_json = serde_json::to_string(&live_5m)?;
    let _: () = redis::default_connection()?
        .pipeline(|pipe| {
            pipe.set_ex(&key_5m, &live_5m_json, 60_u64).ignore();
        })
        .await?;

    let res_5m = app
        .get(format!(
            "/api/v1/candles?instrument_id={}&tf=5m&limit=10",
            instrument.id
        ))
        .acting_as(&user)
        .await;
    res_5m.assert_ok();
    let body_5m: serde_json::Value = serde_json::from_str(&res_5m.text()).expect("json");
    let candles_5m = body_5m["data"]["candles"].as_array().expect("candles");
    let matching_5m: Vec<_> = candles_5m
        .iter()
        .filter(|bar| bar["time"] == json!(bucket_5m))
        .collect();
    assert_eq!(matching_5m.len(), 1);
    assert_eq!(dec(matching_5m[0]["close"].as_str().unwrap()), dec("107.25"));
    assert_eq!(dec(matching_5m[0]["volume"].as_str().unwrap()), dec("42.0"));
    assert_eq!(matching_5m[0]["is_closed"], json!(false));

    // When scrolling back before current 5m bucket (`to <= bucket_5m`), live bar must NOT be appended.
    let res_to = app
        .get(format!(
            "/api/v1/candles?instrument_id={}&tf=5m&to={}&limit=10",
            instrument.id, bucket_5m
        ))
        .acting_as(&user)
        .await;
    res_to.assert_ok();
    let body_to: serde_json::Value = serde_json::from_str(&res_to.text()).expect("json");
    let candles_to = body_to["data"]["candles"].as_array().expect("candles");
    assert!(candles_to.iter().all(|bar| bar["time"].as_i64().unwrap() < bucket_5m));

    let _: () = redis::default_connection()?
        .pipeline(|pipe| {
            pipe.del(&key_1m).ignore();
            pipe.del(&key_5m).ignore();
        })
        .await?;

    Ok(())
}

#[laravel::test]
async fn layouts_crud_validation_and_cross_tenant_policy(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;
    let other_instrument = Instrument::factory().binance().create().await?;

    // Validation: bad timeframe / bad indicator type / negative pane_index / bad settings shape
    let bad = app
        .post("/api/v1/layouts")
        .acting_as(&user)
        .json(json!({
            "name": "Bad",
            "instrument_id": instrument.id,
            "timeframe": "6h",
            "settings": "not-an-object",
            "indicators": [
                {"indicator_type": "NOPE", "pane_index": -1, "params": {}, "style": {}}
            ]
        }))
        .await;
    bad.assert_status(422);
    let bad_body: serde_json::Value = serde_json::from_str(&bad.text()).expect("json");
    assert!(
        bad_body["errors"]["timeframe"]
            .as_array()
            .is_some_and(|errors| !errors.is_empty())
    );
    assert!(
        bad_body["errors"]["settings"]
            .as_array()
            .is_some_and(|errors| !errors.is_empty())
    );
    assert!(
        bad_body["errors"]["indicators.0.indicator_type"]
            .as_array()
            .is_some_and(|errors| !errors.is_empty())
    );
    assert!(
        bad_body["errors"]["indicators.0.pane_index"]
            .as_array()
            .is_some_and(|errors| !errors.is_empty())
    );

    // Create with 4h timeframe
    let create_4h_res = app
        .post("/api/v1/layouts")
        .acting_as(&user)
        .json(json!({
            "name": "4H Layout",
            "instrument_id": instrument.id,
            "timeframe": "4h",
            "settings": {"theme":"obsidian"},
            "indicators": []
        }))
        .await;
    create_4h_res
        .assert_status(201)
        .assert_json_path("success", true)
        .assert_json_path("data.layout.timeframe", "4h");
    let create_4h_body: serde_json::Value = serde_json::from_str(&create_4h_res.text()).expect("json");
    let layout_4h_id = create_4h_body["data"]["layout"]["id"].as_str().expect("4h id");
    app.delete(format!("/api/v1/layouts/{layout_4h_id}"))
        .acting_as(&user)
        .await
        .assert_status(200);

    // Create
    let create_res = app
        .post("/api/v1/layouts")
        .acting_as(&user)
        .json(json!({
            "name": "My Layout",
            "instrument_id": instrument.id,
            "timeframe": "15m",
            "settings": {"theme":"obsidian","chartType":"candlestick","logScale":false},
            "indicators": [
                {
                    "indicator_type": "ema",
                    "pane_index": 0,
                    "params": {"period": 21},
                    "style": {"color":"#f59e0b"},
                    "sort_order": 10,
                    "is_visible": true
                },
                {
                    "indicator_type": "RSI",
                    "pane_index": 1,
                    "params": {"period": 14},
                    "style": {"color":"#22c55e"},
                    "sort_order": 2,
                    "is_visible": true
                }
            ]
        }))
        .await;

    create_res
        .assert_status(201)
        .assert_json_path("success", true)
        .assert_json_path("data.layout.name", "My Layout")
        .assert_json_path("data.layout.instrument_id", instrument.id)
        .assert_json_path("data.layout.timeframe", "15m");

    let create_body: serde_json::Value = serde_json::from_str(&create_res.text()).expect("json");
    let layout_id = create_body["data"]["layout"]["id"].as_str().expect("id").to_string();
    let indicators = create_body["data"]["layout"]["indicators"]
        .as_array()
        .expect("indicators");
    assert_eq!(indicators.len(), 2);
    assert_eq!(indicators[0]["indicator_type"], "RSI"); // sort_order 2 before 10
    assert_eq!(indicators[0]["sort_order"], json!(2));
    assert_eq!(indicators[1]["indicator_type"], "EMA"); // uppercased
    assert_eq!(indicators[1]["sort_order"], json!(10));

    // List
    let list_res = app.get("/api/v1/layouts").acting_as(&user).await;
    list_res.assert_ok().assert_json_path("success", true);
    let list_body: serde_json::Value = serde_json::from_str(&list_res.text()).expect("json");
    let layouts = list_body["data"]["layouts"].as_array().expect("layouts");
    assert_eq!(layouts.len(), 1);
    assert_eq!(layouts[0]["id"], json!(layout_id));
    assert_eq!(layouts[0]["indicators"].as_array().unwrap().len(), 2);

    // Show returns indicators sorted by sort_order ASC
    app.get(format!("/api/v1/layouts/{layout_id}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.layout.id", layout_id.clone())
        .assert_json_path("data.layout.indicators.0.sort_order", 2)
        .assert_json_path("data.layout.indicators.1.sort_order", 10);

    // Cross-tenant show returns 404
    app.get(format!("/api/v1/layouts/{layout_id}"))
        .acting_as(&other)
        .await
        .assert_status(404);

    // Update
    let update_res = app
        .put(format!("/api/v1/layouts/{layout_id}"))
        .acting_as(&user)
        .json(json!({
            "name": "Renamed Layout",
            "instrument_id": other_instrument.id,
            "timeframe": "1h",
            "settings": {"theme":"light","chartType":"candlestick","logScale":true},
            "indicators": [
                {
                    "indicator_type": "SMA",
                    "pane_index": 0,
                    "params": {"period": 50},
                    "style": {"color":"#3b82f6"},
                    "is_visible": false
                }
            ]
        }))
        .await;
    update_res
        .assert_ok()
        .assert_json_path("data.layout.name", "Renamed Layout")
        .assert_json_path("data.layout.instrument_id", other_instrument.id)
        .assert_json_path("data.layout.timeframe", "1h");

    let update_body: serde_json::Value = serde_json::from_str(&update_res.text()).expect("json");
    let updated_indicators = update_body["data"]["layout"]["indicators"]
        .as_array()
        .expect("indicators");
    assert_eq!(updated_indicators.len(), 1);
    assert_eq!(updated_indicators[0]["indicator_type"], "SMA");
    assert_eq!(updated_indicators[0]["is_visible"], json!(false));

    // Cross-tenant update returns 404
    app.put(format!("/api/v1/layouts/{layout_id}"))
        .acting_as(&other)
        .json(json!({
            "name": "Hack",
            "instrument_id": other_instrument.id,
            "timeframe": "1h",
            "settings": {"theme":"x"},
            "indicators": []
        }))
        .await
        .assert_status(404);

    // Cross-tenant delete returns 404
    app.delete(format!("/api/v1/layouts/{layout_id}"))
        .acting_as(&other)
        .await
        .assert_status(404);

    // Owner delete
    app.delete(format!("/api/v1/layouts/{layout_id}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("success", true)
        .assert_json_path("data.deleted", true)
        .assert_json_path("data.id", layout_id.clone());

    // Gone
    app.get(format!("/api/v1/layouts/{layout_id}"))
        .acting_as(&user)
        .await
        .assert_status(404);

    // Ensure it was actually deleted
    let uuid = Uuid::parse_str(&layout_id).expect("uuid");
    assert!(ChartLayout::find(uuid).await?.is_none());
    let indicator_count = LayoutIndicator::query()
        .filter(LayoutIndicator::layout_id.eq(uuid))
        .count()
        .await?;
    assert_eq!(indicator_count, 0);

    Ok(())
}

#[laravel::test]
async fn chart_page_renders_inertia_props(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let instrument = Instrument::factory().binance().streaming().create().await?;
    let non_streaming = Instrument::factory().binance().create().await?;
    let layout = ChartLayout::factory()
        .recycle(&user)
        .recycle(&instrument)
        .create()
        .await?;
    let _indicator = LayoutIndicator::factory().recycle(&layout).create().await?;

    let res = app.get("/chart").acting_as(&user).await;
    res.assert_status(200)
        .assert_inertia()
        .component("Chart/Index")
        .has("instruments")
        .has("instruments.0.tick_size")
        .has("layouts")
        .has("layouts.0.indicators")
        .equals("initial_instrument_id", serde_json::Value::Null)
        .satisfies("instruments", |instruments: Vec<serde_json::Value>| {
            !instruments.iter().any(|item| item["id"] == json!(non_streaming.id))
        });

    Ok(())
}

#[laravel::test]
async fn chart_page_resolves_symbol_and_instrument_id_query_params(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let sol = Instrument::query()
        .filter(Instrument::ticker.eq("SOLUSDT"))
        .first_or_fail()
        .await?;
    let non_streaming = Instrument::factory().binance().create().await?;
    let inactive = Instrument::factory().binance().inactive().create().await?;

    // Exact uppercase symbol match against streaming instrument without duplication.
    app.get("/chart?symbol=SOLUSDT")
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_inertia()
        .component("Chart/Index")
        .equals("initial_instrument_id", sol.id)
        .satisfies("instruments", |instruments: Vec<serde_json::Value>| {
            instruments.iter().filter(|item| item["id"] == json!(sol.id)).count() == 1
        });

    // Case-insensitive and trimmed symbol lookup.
    app.get("/chart?symbol=%20solusdt%20")
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_inertia()
        .component("Chart/Index")
        .equals("initial_instrument_id", sol.id);

    // Non-streaming active instrument selected via instrument_id is appended to instruments prop.
    app.get(format!("/chart?instrument_id={}", non_streaming.id))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_inertia()
        .component("Chart/Index")
        .equals("initial_instrument_id", non_streaming.id)
        .satisfies("instruments", |instruments: Vec<serde_json::Value>| {
            instruments.iter().any(|item| item["id"] == json!(non_streaming.id))
        });

    // Non-streaming active instrument selected via lowercase symbol is appended to instruments prop.
    app.get(format!("/chart?symbol={}", non_streaming.ticker.to_ascii_lowercase()))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_inertia()
        .component("Chart/Index")
        .equals("initial_instrument_id", non_streaming.id)
        .satisfies("instruments", |instruments: Vec<serde_json::Value>| {
            instruments.iter().any(|item| item["id"] == json!(non_streaming.id))
        });

    // Explicit instrument_id takes precedence over symbol.
    app.get(format!("/chart?instrument_id={}&symbol=SOLUSDT", non_streaming.id))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_inertia()
        .component("Chart/Index")
        .equals("initial_instrument_id", non_streaming.id);

    // Malformed instrument_id is dropped leniently and falls back to symbol.
    app.get("/chart?instrument_id=abc&symbol=solusdt")
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_inertia()
        .component("Chart/Index")
        .equals("initial_instrument_id", sol.id);

    // Inactive instrument IDs and tickers do not resolve or leak into instruments prop.
    app.get(format!("/chart?instrument_id={}", inactive.id))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_inertia()
        .component("Chart/Index")
        .equals("initial_instrument_id", serde_json::Value::Null)
        .satisfies("instruments", |instruments: Vec<serde_json::Value>| {
            !instruments.iter().any(|item| item["id"] == json!(inactive.id))
        });

    app.get(format!("/chart?symbol={}", inactive.ticker))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_inertia()
        .component("Chart/Index")
        .equals("initial_instrument_id", serde_json::Value::Null)
        .satisfies("instruments", |instruments: Vec<serde_json::Value>| {
            !instruments.iter().any(|item| item["id"] == json!(inactive.id))
        });

    Ok(())
}

#[laravel::test]
async fn candle_pubsub_hub_fans_out_redis_messages(app: Application) -> laravel::Result<()> {
    let _ = app; // ensure app context / redis config is initialized

    let hub = CandlePubSubHub::global();
    hub.ensure_redis_listener().await?;

    let mut rx1 = hub.subscribe("candle:TESTPUBSUBBTCUSDT:1m").await;
    let mut rx2 = hub.subscribe("candle:TESTPUBSUBBTCUSDT:1m").await;
    let mut rx_other = hub.subscribe("candle:TESTPUBSUBETHUSDT:1m").await;

    // Publish via Redis (hub listens on PSUBSCRIBE candle:*)
    let payload = json!({
        "symbol": "TESTPUBSUBBTCUSDT",
        "tf": "1m",
        "time": 1700000100_i64,
        "open": "100.0",
        "high": "101.0",
        "low": "99.0",
        "close": "100.5",
        "volume": "12.0",
        "is_closed": false
    })
    .to_string();

    let _: usize = redis::default_connection()?
        .publish(&redis_ns::channel("candle:TESTPUBSUBBTCUSDT:1m"), &payload)
        .await?;

    let received_1 = tokio::time::timeout(std::time::Duration::from_secs(2), rx1.recv())
        .await
        .expect("timed out waiting for pubsub fanout on rx1")
        .expect("broadcast receive on rx1");
    let received_2 = tokio::time::timeout(std::time::Duration::from_secs(2), rx2.recv())
        .await
        .expect("timed out waiting for pubsub fanout on rx2")
        .expect("broadcast receive on rx2");

    assert!(rx_other.try_recv().is_err());

    let msg_1: serde_json::Value = serde_json::from_str(&received_1).expect("json payload");
    let msg_2: serde_json::Value = serde_json::from_str(&received_2).expect("json payload");
    assert_eq!(msg_1["symbol"], "TESTPUBSUBBTCUSDT");
    assert_eq!(msg_1["tf"], "1m");
    assert_eq!(msg_1["time"], 1700000100_i64);
    assert_eq!(msg_2, msg_1);

    // Also verify ticker:* fanout on the same hub
    let mut ticker_rx = hub.subscribe("ticker:TESTPUBSUBBTCUSDT").await;
    let ticker_payload = json!({
        "symbol": "TESTPUBSUBBTCUSDT",
        "last_price": "95000.5",
        "price_change": "1200.0",
        "price_change_pct": "1.28",
        "high_24h": "96000.0",
        "low_24h": "93000.0",
        "volume_24h": "10500.0",
        "quote_volume_24h": "997500000.0",
        "mark_price": "95005.0",
        "funding_rate": "0.0001",
        "next_funding_time": 1700006400000_i64,
        "updated_at": 1700000100_i64
    })
    .to_string();

    let _: usize = redis::default_connection()?
        .publish(&redis_ns::channel("ticker:TESTPUBSUBBTCUSDT"), &ticker_payload)
        .await?;

    let ticker_received = tokio::time::timeout(std::time::Duration::from_secs(2), ticker_rx.recv())
        .await
        .expect("timed out waiting for ticker pubsub fanout")
        .expect("broadcast receive on ticker_rx");
    let ticker_msg: serde_json::Value = serde_json::from_str(&ticker_received).expect("json");
    assert_eq!(ticker_msg["symbol"], "TESTPUBSUBBTCUSDT");
    assert_eq!(ticker_msg["last_price"], "95000.5");

    Ok(())
}

fn kline_row(
    open_ms: i64,
    close_ms: i64,
    open: &str,
    high: &str,
    low: &str,
    close: &str,
    volume: &str,
) -> serde_json::Value {
    json!([open_ms, open, high, low, close, volume, close_ms, "0", 1, "0", "0", "0"])
}

#[tokio::test]
async fn candles_endpoint_hydrates_1m_from_binance_rest_and_flips_streaming() -> laravel::Result<()> {
    let server = MockServer::start().await;
    let base_secs = 1_700_100_000_i64;
    let rows: Vec<serde_json::Value> = (0..5_i64)
        .map(|i| {
            let open_ms = (base_secs + i * 60) * 1_000;
            kline_row(
                open_ms,
                open_ms + 59_999,
                &format!("{}", 42000 + i * 10),
                &format!("{}", 42015 + i * 10),
                &format!("{}", 41990 + i * 10),
                &format!("{}", 42005 + i * 10),
                "12.5",
            )
        })
        .collect();

    Mock::given(method("GET"))
        .and(path("/fapi/v1/klines"))
        .and(query_param("interval", "1m"))
        .respond_with(ResponseTemplate::new(200).set_body_json(rows))
        .expect(1)
        .mount(&server)
        .await;

    let app = app::testing::configure()
        .with_env("BINANCE_FAPI_URL", server.uri())
        .create();

    app.scope(async || {
        let user = User::factory().create().await?;
        let instrument = Instrument::factory().binance().create().await?;
        assert!(!instrument.is_streaming);

        let mut sub = redis::default_connection()?
            .subscribe(redis_ns::channel(STREAM_SUBSCRIBE_CHANNEL))
            .await?;

        let to_ts = base_secs + 5 * 60;
        let url = format!(
            "/api/v1/candles?instrument_id={}&tf=1m&to={to_ts}&limit=5",
            instrument.id
        );
        let res = app.get(&url).acting_as(&user).await;
        res.assert_ok()
            .assert_json_path("success", true)
            .assert_json_path("data.tf", "1m");

        let body: serde_json::Value = serde_json::from_str(&res.text()).expect("json");
        let candles = body["data"]["candles"].as_array().expect("candles");
        assert_eq!(candles.len(), 5);
        assert_eq!(candles[0]["time"], json!(base_secs));
        assert_eq!(candles[4]["time"], json!(base_secs + 240));
        assert_eq!(dec(candles[0]["open"].as_str().unwrap()), dec("42000"));
        assert_eq!(dec(candles[4]["close"].as_str().unwrap()), dec("42045"));
        assert_eq!(candles[4]["is_closed"], json!(true));

        let updated = Instrument::find_or_fail(instrument.id).await?;
        assert!(updated.is_streaming, "opening chart must flip is_streaming = TRUE");

        let sub_msg = tokio::time::timeout(Duration::from_secs(2), sub.next())
            .await
            .map_err(|_| laravel::Error::msg("timed out waiting for stream subscribe notification"))?
            .expect("subscribe message");
        assert_eq!(sub_msg.text().trim(), instrument.id.to_string());

        let row_count: i64 = db::query!("SELECT COUNT(*) FROM candles_1m WHERE instrument_id = {instrument.id}")
            .scalar()
            .await?
            .unwrap_or(0);
        assert_eq!(row_count, 5, "1m hydration must persist closed bars to candles_1m");

        // Second request must be served directly from DB without another Binance REST call.
        let res2 = app.get(&url).acting_as(&user).await;
        res2.assert_ok();
        let body2: serde_json::Value = serde_json::from_str(&res2.text()).expect("json");
        assert_eq!(body2["data"]["candles"].as_array().expect("candles").len(), 5);

        Ok::<_, laravel::Error>(())
    })
    .await?;

    server.verify().await;
    Ok(())
}

#[tokio::test]
async fn candles_endpoint_fast_paths_1d_hydration_without_1m_rows() -> laravel::Result<()> {
    let server = MockServer::start().await;
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64;
    let today_bucket = ChartTimeframe::D1.bucket_start(now_secs);

    let rows = vec![
        kline_row(
            (today_bucket - 2 * 86_400) * 1_000,
            (today_bucket - 86_400) * 1_000 - 1,
            "90000",
            "92000",
            "89500",
            "91500",
            "1000",
        ),
        kline_row(
            (today_bucket - 86_400) * 1_000,
            today_bucket * 1_000 - 1,
            "91500",
            "93500",
            "91000",
            "93000",
            "1200",
        ),
        kline_row(
            today_bucket * 1_000,
            (today_bucket + 86_400) * 1_000 - 1,
            "93000",
            "94500",
            "92800",
            "94200",
            "450",
        ),
    ];

    Mock::given(method("GET"))
        .and(path("/fapi/v1/klines"))
        .and(query_param("interval", "1d"))
        .and(query_param("limit", "3"))
        .respond_with(ResponseTemplate::new(200).set_body_json(rows))
        .expect(1)
        .mount(&server)
        .await;

    let app = app::testing::configure()
        .with_env("BINANCE_FAPI_URL", server.uri())
        .create();

    app.scope(async || {
        let user = User::factory().create().await?;
        let instrument = Instrument::factory().binance().streaming().create().await?;

        let res = app
            .get(format!("/api/v1/candles?instrument_id={}&tf=1d&limit=3", instrument.id))
            .acting_as(&user)
            .await;
        res.assert_ok()
            .assert_json_path("success", true)
            .assert_json_path("data.tf", "1d");

        let body: serde_json::Value = serde_json::from_str(&res.text()).expect("json");
        let candles = body["data"]["candles"].as_array().expect("candles");
        assert_eq!(candles.len(), 3);
        assert_eq!(candles[0]["time"], json!(today_bucket - 2 * 86_400));
        assert_eq!(candles[0]["is_closed"], json!(true));
        assert_eq!(candles[1]["is_closed"], json!(true));
        assert_eq!(candles[2]["time"], json!(today_bucket));
        assert_eq!(candles[2]["is_closed"], json!(false));
        assert_eq!(dec(candles[2]["close"].as_str().unwrap()), dec("94200"));

        let row_count: i64 = db::query!("SELECT COUNT(*) FROM candles_1m WHERE instrument_id = {instrument.id}")
            .scalar()
            .await?
            .unwrap_or(0);
        assert_eq!(row_count, 0, "1d fast-path must not backfill 1m rows");

        Ok::<_, laravel::Error>(())
    })
    .await?;

    server.verify().await;
    Ok(())
}

#[tokio::test]
async fn candles_single_flight_lock_deduplicates_concurrent_fetches() -> laravel::Result<()> {
    assert_eq!(
        build_candle_fetch_lock_key(42, ChartTimeframe::M15, 1_700_000_100),
        "candle_fetch:42:15m:1700000100"
    );

    let server = MockServer::start().await;
    let base_secs = 1_700_300_000_i64;
    let rows: Vec<serde_json::Value> = (0..4_i64)
        .map(|i| {
            let open_ms = (base_secs + i * 60) * 1_000;
            kline_row(open_ms, open_ms + 59_999, "100", "105", "99", "103", "5")
        })
        .collect();

    Mock::given(method("GET"))
        .and(path("/fapi/v1/klines"))
        .and(query_param("interval", "1m"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(250))
                .set_body_json(rows),
        )
        .expect(1)
        .mount(&server)
        .await;

    let app = app::testing::configure()
        .with_env("BINANCE_FAPI_URL", server.uri())
        .create();

    app.scope(async || {
        let instrument = Instrument::factory().binance().streaming().create().await?;
        let dto = find_active_by_id(instrument.id).await?.expect("instrument dto");
        let to_ts = base_secs + 4 * 60;

        let (res_a, res_b) = tokio::join!(
            load_bars(&dto, ChartTimeframe::M1, Some(to_ts), 4),
            load_bars(&dto, ChartTimeframe::M1, Some(to_ts), 4),
        );

        let bars_a = res_a?;
        let bars_b = res_b?;
        assert_eq!(bars_a.len(), 4);
        assert_eq!(bars_b.len(), 4);
        assert_eq!(bars_a[0].time, base_secs);
        assert_eq!(bars_b[3].time, base_secs + 180);

        Ok::<_, laravel::Error>(())
    })
    .await?;

    server.verify().await;
    Ok(())
}

#[tokio::test]
async fn candles_respects_onboard_date_and_rate_limit_weight_cooldown() -> laravel::Result<()> {
    let server = MockServer::start().await;
    let base_day = 1_700_611_200_i64; // divisible by 86400

    let app = app::testing::configure()
        .with_env("BINANCE_FAPI_URL", server.uri())
        .create();

    app.scope(async || {
        let onboard = Timestamp::from_second(1_700_500_000).expect("timestamp");
        let mut onboarded = Instrument::factory().binance().streaming().create().await?;
        laravel::model::update!(onboarded {
            onboard_date: Some(onboard),
        })
        .await?;
        let onboarded_dto = find_active_by_id(onboarded.id).await?.expect("dto");

        let inst_weight_hit = Instrument::factory().binance().streaming().create().await?;
        let inst_blocked = Instrument::factory().binance().streaming().create().await?;
        let dto_weight_hit = find_active_by_id(inst_weight_hit.id).await?.expect("dto1");
        let dto_blocked = find_active_by_id(inst_blocked.id).await?.expect("dto2");

        Mock::given(method("GET"))
            .and(path("/fapi/v1/klines"))
            .and(query_param("symbol", onboarded.ticker.as_str()))
            .respond_with(ResponseTemplate::new(500))
            .expect(0)
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/fapi/v1/klines"))
            .and(query_param("symbol", inst_weight_hit.ticker.as_str()))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("x-mbx-used-weight-1m", "1850")
                    .set_body_json(vec![kline_row(
                        (base_day - 86_400) * 1_000,
                        base_day * 1_000 - 1,
                        "200",
                        "210",
                        "195",
                        "205",
                        "50",
                    )]),
            )
            .expect(1)
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/fapi/v1/klines"))
            .and(query_param("symbol", inst_blocked.ticker.as_str()))
            .respond_with(ResponseTemplate::new(500))
            .expect(0)
            .mount(&server)
            .await;

        // Before onboard_date: must not call Binance REST.
        let before_onboard = load_bars(&onboarded_dto, ChartTimeframe::M1, Some(1_700_500_000), 10).await?;
        assert!(before_onboard.is_empty());

        // First request hits weight >= 1800, succeeds, and triggers cooldown.
        let first = load_bars(&dto_weight_hit, ChartTimeframe::D1, Some(base_day + 86_400), 1).await?;
        assert_eq!(first.len(), 1);

        // Second request during cooldown skips upstream REST call completely.
        let second = load_bars(&dto_blocked, ChartTimeframe::D1, Some(base_day + 86_400), 1).await?;
        assert!(second.is_empty());

        Ok::<_, laravel::Error>(())
    })
    .await?;

    server.verify().await;
    Ok(())
}

async fn clear_instrument_sync_redis_keys() -> laravel::Result<()> {
    let mut conn = redis::default_connection()?;
    for key in [
        BINANCE_SYNCED_MARKER_KEY,
        BINANCE_MISS_SYNC_COOLDOWN_KEY,
        BINANCE_SYNC_LOCK_KEY,
    ] {
        let _: usize = conn.del(redis_ns::key(key)).await?;
    }
    Ok(())
}

#[tokio::test]
async fn instruments_all_lazy_syncs_from_binance_exchange_info_and_preserves_streaming_flags() -> laravel::Result<()> {
    let server = MockServer::start().await;
    let exchange_info_payload = json!({
        "symbols": [
            {
                "symbol": "BTCUSDT",
                "contractType": "PERPETUAL",
                "status": "TRADING",
                "onboardDate": 1591256400000_i64,
                "baseAsset": "BTC",
                "quoteAsset": "USDT",
                "pricePrecision": 2,
                "quantityPrecision": 3,
                "filters": [
                    {"filterType": "PRICE_FILTER", "tickSize": "0.10"},
                    {"filterType": "LOT_SIZE", "stepSize": "0.001"}
                ]
            },
            {
                "symbol": "WIFUSDT",
                "contractType": "PERPETUAL",
                "status": "TRADING",
                "onboardDate": 1705000000000_i64,
                "baseAsset": "WIF",
                "quoteAsset": "USDT",
                "pricePrecision": 4,
                "quantityPrecision": 1,
                "filters": [
                    {"filterType": "PRICE_FILTER", "tickSize": "0.0001"},
                    {"filterType": "LOT_SIZE", "stepSize": "0.1"}
                ]
            },
            {
                "symbol": "OLDSETTLEUSDT",
                "contractType": "PERPETUAL",
                "status": "SETTLING",
                "baseAsset": "OLDSETTLE",
                "quoteAsset": "USDT"
            },
            {
                "symbol": "BTCUSDT_260626",
                "contractType": "CURRENT_QUARTER",
                "status": "TRADING",
                "baseAsset": "BTC",
                "quoteAsset": "USDT"
            }
        ]
    });

    Mock::given(method("GET"))
        .and(path("/fapi/v1/exchangeInfo"))
        .respond_with(ResponseTemplate::new(200).set_body_json(exchange_info_payload))
        .expect(1)
        .mount(&server)
        .await;

    let app = app::testing::configure()
        .with_env("BINANCE_FAPI_URL", server.uri())
        .create();

    app.scope(async || {
        clear_instrument_sync_redis_keys().await?;

        let user = User::factory().create().await?;
        let btc_before = Instrument::query()
            .filter(Instrument::ticker.eq("BTCUSDT"))
            .first_or_fail()
            .await?;
        assert!(btc_before.is_streaming);

        // First call with all=true & missing synced marker triggers 1 Binance exchangeInfo request.
        let res = app.get("/api/v1/instruments?all=true&q=WIF").acting_as(&user).await;
        res.assert_ok()
            .assert_json_path("success", true)
            .assert_json_path("data.instruments.0.ticker", "WIFUSDT")
            .assert_json_path("data.instruments.0.is_streaming", false)
            .assert_json_path("data.instruments.0.is_active", true);

        let body: serde_json::Value = serde_json::from_str(&res.text()).expect("json");
        let instruments = body["data"]["instruments"].as_array().expect("instruments");
        assert_eq!(instruments.len(), 1);
        assert_eq!(
            dec(instruments[0]["tick_size"].as_str().expect("tick_size")),
            dec("0.0001")
        );

        // Verify DB state: WIFUSDT synced non-streaming, SETTLING/QUARTER ignored, BTCUSDT preserved.
        let wif = Instrument::query()
            .filter(Instrument::ticker.eq("WIFUSDT"))
            .first_or_fail()
            .await?;
        assert!(!wif.is_streaming);
        assert!(wif.is_active);
        assert_eq!(wif.name, "WIF Perpetual");

        assert!(
            Instrument::query()
                .filter(Instrument::ticker.eq("OLDSETTLEUSDT"))
                .first()
                .await?
                .is_none()
        );
        assert!(
            Instrument::query()
                .filter(Instrument::ticker.eq("BTCUSDT_260626"))
                .first()
                .await?
                .is_none()
        );

        let btc_after = Instrument::find_or_fail(btc_before.id).await?;
        assert!(btc_after.is_streaming, "BTCUSDT streaming flag must stay true");
        assert_eq!(btc_after.name, btc_before.name);

        let ttl: i64 = redis::default_connection()?
            .command("TTL")
            .arg(redis_ns::key(BINANCE_SYNCED_MARKER_KEY))
            .await?;
        assert!(ttl > 0 && ttl <= 86_400, "unexpected synced marker ttl: {ttl}");

        // Second call hits Redis synced marker and triggers 0 additional mock calls.
        let res2 = app.get("/api/v1/instruments?all=true&q=WIF").acting_as(&user).await;
        res2.assert_ok()
            .assert_json_path("data.instruments.0.ticker", "WIFUSDT");

        clear_instrument_sync_redis_keys().await?;
        Ok::<_, laravel::Error>(())
    })
    .await?;

    server.verify().await;

    // Phase 2: miss-sync on search miss (guarded by 5m cooldown) + graceful 500 fallback.
    let miss_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/fapi/v1/exchangeInfo"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "symbols": [{
                "symbol": "BONKUSDT",
                "contractType": "PERPETUAL",
                "status": "TRADING",
                "baseAsset": "BONK",
                "quoteAsset": "USDT",
                "pricePrecision": 6,
                "quantityPrecision": 0
            }]
        })))
        .expect(1)
        .mount(&miss_server)
        .await;

    let miss_app = app::testing::configure()
        .with_env("BINANCE_FAPI_URL", miss_server.uri())
        .create();

    miss_app
        .scope(async || {
            clear_instrument_sync_redis_keys().await?;
            let conn = redis::default_connection()?;
            let _: () = conn
                .command("SET")
                .arg(redis_ns::key(BINANCE_SYNCED_MARKER_KEY))
                .arg("1")
                .arg("EX")
                .arg(3600_u64)
                .await?;

            let user = User::factory().create().await?;

            // Search miss when synced marker is present triggers 1 miss-sync and returns BONKUSDT.
            let miss_res = miss_app
                .get("/api/v1/instruments?all=true&q=BONK")
                .acting_as(&user)
                .await;
            miss_res
                .assert_ok()
                .assert_json_path("data.instruments.0.ticker", "BONKUSDT");

            // Immediate second miss hits 5m miss_sync cooldown and makes 0 extra HTTP requests.
            let cooled_res = miss_app
                .get("/api/v1/instruments?all=true&q=NOTREALCOIN")
                .acting_as(&user)
                .await;
            cooled_res.assert_ok();
            let cooled_body: serde_json::Value = serde_json::from_str(&cooled_res.text()).expect("json");
            assert!(
                cooled_body["data"]["instruments"]
                    .as_array()
                    .expect("instruments")
                    .is_empty()
            );

            clear_instrument_sync_redis_keys().await?;
            Ok::<_, laravel::Error>(())
        })
        .await?;

    miss_server.verify().await;

    let err_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/fapi/v1/exchangeInfo"))
        .respond_with(ResponseTemplate::new(500).set_body_string("upstream error"))
        .expect(1)
        .mount(&err_server)
        .await;

    let err_app = app::testing::configure()
        .with_env("BINANCE_FAPI_URL", err_server.uri())
        .create();

    err_app
        .scope(async || {
            clear_instrument_sync_redis_keys().await?;
            let user = User::factory().create().await?;

            // Binance 500 must degrade gracefully to local DB without returning 500 to client.
            let fallback_res = err_app.get("/api/v1/instruments?all=true&q=BTC").acting_as(&user).await;
            fallback_res
                .assert_ok()
                .assert_json_path("success", true)
                .assert_json_path("data.instruments.0.ticker", "BTCUSDT");

            clear_instrument_sync_redis_keys().await?;
            Ok::<_, laravel::Error>(())
        })
        .await?;

    err_server.verify().await;

    // Phase 4: single-flight Redis lock deduplicates concurrent cold-start lazy syncs.
    let sf_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/fapi/v1/exchangeInfo"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(250))
                .set_body_json(json!({
                    "symbols": [{
                        "symbol": "SUIUSDT",
                        "contractType": "PERPETUAL",
                        "status": "TRADING",
                        "baseAsset": "SUI",
                        "quoteAsset": "USDT",
                        "pricePrecision": 4,
                        "quantityPrecision": 1
                    }]
                })),
        )
        .expect(1)
        .mount(&sf_server)
        .await;

    let sf_app = app::testing::configure()
        .with_env("BINANCE_FAPI_URL", sf_server.uri())
        .create();

    sf_app
        .scope(async || {
            clear_instrument_sync_redis_keys().await?;

            let (res_a, res_b) = tokio::join!(
                app::actions::instruments::list_instruments(Some("SUI"), true),
                app::actions::instruments::list_instruments(Some("SUI"), true),
            );
            let rows_a = res_a?;
            let rows_b = res_b?;
            assert_eq!(rows_a.len(), 1);
            assert_eq!(rows_b.len(), 1);
            assert_eq!(rows_a[0].ticker, "SUIUSDT");
            assert_eq!(rows_b[0].ticker, "SUIUSDT");

            clear_instrument_sync_redis_keys().await?;
            Ok::<_, laravel::Error>(())
        })
        .await?;

    sf_server.verify().await;

    // Phase 5: /chart?symbol=<unknown_lower> lazy-syncs Binance symbols on miss and passes initial_instrument_id.
    let chart_sync_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/fapi/v1/exchangeInfo"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "symbols": [{
                "symbol": "APTUSDT",
                "contractType": "PERPETUAL",
                "status": "TRADING",
                "baseAsset": "APT",
                "quoteAsset": "USDT",
                "pricePrecision": 3,
                "quantityPrecision": 1
            }]
        })))
        .expect(1)
        .mount(&chart_sync_server)
        .await;

    let chart_sync_app = app::testing::configure()
        .with_env("BINANCE_FAPI_URL", chart_sync_server.uri())
        .create();

    chart_sync_app
        .scope(async || {
            clear_instrument_sync_redis_keys().await?;
            let user = User::factory().create().await?;

            let res = chart_sync_app.get("/chart?symbol=aptusdt").acting_as(&user).await;
            let apt = Instrument::query()
                .filter(Instrument::ticker.eq("APTUSDT"))
                .first_or_fail()
                .await?;

            res.assert_status(200)
                .assert_inertia()
                .component("Chart/Index")
                .equals("initial_instrument_id", apt.id)
                .satisfies("instruments", |instruments: Vec<serde_json::Value>| {
                    instruments.iter().any(|item| item["id"] == json!(apt.id))
                });

            clear_instrument_sync_redis_keys().await?;
            Ok::<_, laravel::Error>(())
        })
        .await?;

    chart_sync_server.verify().await;
    Ok(())
}

#[tokio::test]
async fn instruments_default_without_all_does_not_trigger_sync() -> laravel::Result<()> {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/fapi/v1/exchangeInfo"))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server)
        .await;

    let app = app::testing::configure()
        .with_env("BINANCE_FAPI_URL", server.uri())
        .create();

    app.scope(async || {
        let user = User::factory().create().await?;
        let non_streaming = Instrument::factory().binance().create().await?;

        let res = app.get("/api/v1/instruments").acting_as(&user).await;
        res.assert_ok().assert_json_path("success", true);

        let body: serde_json::Value = serde_json::from_str(&res.text()).expect("json");
        let list = body["data"]["instruments"].as_array().expect("instruments");
        assert!(!list.is_empty());
        assert!(list.iter().all(|item| item["is_streaming"] == json!(true)));
        assert!(list.iter().all(|item| item["id"] != json!(non_streaming.id)));

        Ok::<_, laravel::Error>(())
    })
    .await?;

    server.verify().await;
    Ok(())
}

#[tokio::test]
async fn candles_endpoint_handles_extreme_to_timestamp_without_overflow_and_caps_1m_pages() -> laravel::Result<()> {
    let server = MockServer::start().await;
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64;
    let base_secs = (now_secs - 5 * 86_400).div_euclid(60) * 60;

    // Return a full 1500-row page on each call to exercise the M1 hydration page cap.
    let full_page: Vec<serde_json::Value> = (0..1500_i64)
        .map(|i| {
            let open_ms = (base_secs + i * 60) * 1_000;
            kline_row(open_ms, open_ms + 59_999, "100", "105", "99", "102", "1")
        })
        .collect();

    Mock::given(method("GET"))
        .and(path("/fapi/v1/klines"))
        .and(query_param("interval", "1m"))
        .respond_with(ResponseTemplate::new(200).set_body_json(full_page))
        .expect(3)
        .mount(&server)
        .await;

    let app = app::testing::configure()
        .with_env("BINANCE_FAPI_URL", server.uri())
        .create();

    app.scope(async || {
        let user = User::factory().create().await?;
        let instrument = Instrument::factory().binance().streaming().create().await?;

        // Extreme i64::MAX `to` timestamp must not panic or overflow.
        app.get(format!(
            "/api/v1/candles?instrument_id={}&tf=1m&to={}&limit=10",
            instrument.id,
            i64::MAX
        ))
        .acting_as(&user)
        .await
        .assert_status(200);

        // Wide M1 hydration range (>3000 minutes) must cap outbound Binance REST pages at MAX_1M_HYDRATION_REQUESTS (3).
        let to_ts = base_secs + 6_000 * 60;
        app.get(format!(
            "/api/v1/candles?instrument_id={}&tf=1m&to={to_ts}&limit=1000",
            instrument.id
        ))
        .acting_as(&user)
        .await
        .assert_status(200);

        Ok::<_, laravel::Error>(())
    })
    .await?;

    server.verify().await;
    Ok(())
}

async fn create_test_trade_with_targets(
    user: &User,
    account: &ExchangeAccount,
    instrument: &Instrument,
    status: &str,
    targets: &[(i16, &str, &str)],
) -> laravel::Result<Trade> {
    let signal = Signal::factory()
        .for_(Signal::user, user)
        .for_(Signal::instrument, instrument)
        .create()
        .await?;

    let status_owned = status.to_owned();
    let trade = Trade::factory()
        .for_(Trade::user, user)
        .for_(Trade::signal, &signal)
        .for_(Trade::exchange_account, account)
        .for_(Trade::instrument, instrument)
        .state(move |t, _| t.status(status_owned.clone()))
        .create()
        .await?;

    for &(idx, price, alloc) in targets {
        TradeTarget::create()
            .id(Uuid::new_v4())
            .trade_id(trade.id)
            .target_index(idx)
            .target_price(db_dec(price))
            .allocation_pct(db_dec(alloc))
            .sl_action_on_hit("NONE")
            .await?;
    }

    Ok(trade)
}

#[tokio::test]
async fn trades_api_filters_by_instrument_batch_loads_sorted_targets_and_enforces_tenant_isolation()
-> laravel::Result<()> {
    let app = app::testing::create();

    app.scope(async || {
        let user_a = User::factory().create().await?;
        let user_b = User::factory().create().await?;
        let user_c = User::factory().create().await?;

        let account_a = ExchangeAccount::factory()
            .for_(ExchangeAccount::user, &user_a)
            .default_account()
            .create()
            .await?;
        let account_b = ExchangeAccount::factory()
            .for_(ExchangeAccount::user, &user_b)
            .default_account()
            .create()
            .await?;

        let instrument_x = Instrument::factory().binance().streaming().create().await?;
        let instrument_y = Instrument::factory().binance().streaming().create().await?;

        // Insert targets out of order (3, 1, 2) to verify target_index ASC ordering.
        let trade_open_x = create_test_trade_with_targets(
            &user_a,
            &account_a,
            &instrument_x,
            "OPEN",
            &[
                (3, "101000.00", "20.00"),
                (1, "97000.00", "50.00"),
                (2, "99000.00", "30.00"),
            ],
        )
        .await?;

        let trade_waiting_x = create_test_trade_with_targets(
            &user_a,
            &account_a,
            &instrument_x,
            "WAITING_ENTRY",
            &[(1, "98000.00", "100.00")],
        )
        .await?;

        let _trade_closed_x = create_test_trade_with_targets(
            &user_a,
            &account_a,
            &instrument_x,
            "CLOSED",
            &[(1, "97000.00", "100.00")],
        )
        .await?;

        let _trade_open_y =
            create_test_trade_with_targets(&user_a, &account_a, &instrument_y, "OPEN", &[(1, "3200.00", "100.00")])
                .await?;

        let other_trade_open_x =
            create_test_trade_with_targets(&user_b, &account_b, &instrument_x, "OPEN", &[(1, "96500.00", "100.00")])
                .await?;

        // (a) Active trades for user_a on instrument_x with include_targets=true.
        let res = app
            .get(format!(
                "/api/v1/trades?status=ACTIVE&instrument_id={}&include_targets=true",
                instrument_x.id
            ))
            .acting_as(&user_a)
            .await;
        res.assert_status(200).assert_json_path("success", true);

        let body = res.json();
        let items = body["data"].as_array().expect("data array");
        assert_eq!(items.len(), 2);

        let open_id = trade_open_x.id.to_string();
        let waiting_id = trade_waiting_x.id.to_string();
        let other_id = other_trade_open_x.id.to_string();

        let returned_ids: Vec<&str> = items
            .iter()
            .map(|item| item["id"].as_str().expect("trade id"))
            .collect();
        assert!(returned_ids.contains(&open_id.as_str()));
        assert!(returned_ids.contains(&waiting_id.as_str()));
        assert!(!returned_ids.contains(&other_id.as_str()));

        let open_dto = items
            .iter()
            .find(|item| item["id"] == json!(open_id))
            .expect("open trade present");
        let open_targets = open_dto["targets"].as_array().expect("targets array present");
        let indices: Vec<i64> = open_targets
            .iter()
            .map(|t| t["target_index"].as_i64().expect("target_index"))
            .collect();
        assert_eq!(indices, vec![1, 2, 3]);
        assert_eq!(
            dec(open_targets[0]["target_price"].as_str().expect("tp1 price")),
            dec("97000.00")
        );
        assert_eq!(
            dec(open_targets[1]["target_price"].as_str().expect("tp2 price")),
            dec("99000.00")
        );
        assert_eq!(
            dec(open_targets[2]["target_price"].as_str().expect("tp3 price")),
            dec("101000.00")
        );

        let waiting_dto = items
            .iter()
            .find(|item| item["id"] == json!(waiting_id))
            .expect("waiting trade present");
        let waiting_targets = waiting_dto["targets"].as_array().expect("waiting targets");
        assert_eq!(waiting_targets.len(), 1);
        assert_eq!(waiting_targets[0]["target_index"], json!(1));

        // (b) Cross-tenant isolation: user_b only sees their own active trade on instrument_x.
        let res_b = app
            .get(format!(
                "/api/v1/trades?status=ACTIVE&instrument_id={}&include_targets=true",
                instrument_x.id
            ))
            .acting_as(&user_b)
            .await;
        res_b.assert_status(200).assert_json_path("success", true);
        let items_b = res_b.json()["data"].as_array().expect("user_b data array").clone();
        assert_eq!(items_b.len(), 1);
        assert_eq!(items_b[0]["id"], json!(other_id));

        // Empty result set with include_targets=true must succeed cleanly without querying empty IN().
        let res_c = app
            .get(format!(
                "/api/v1/trades?status=ACTIVE&instrument_id={}&include_targets=true",
                instrument_x.id
            ))
            .acting_as(&user_c)
            .await;
        res_c.assert_status(200).assert_json_path("success", true);
        assert_eq!(res_c.json()["data"].as_array().expect("user_c data").len(), 0);

        // (c) Omitting include_targets (and explicit include_targets=false) omits targets key from JSON.
        let res_omit = app
            .get(format!(
                "/api/v1/trades?status=ACTIVE&instrument_id={}",
                instrument_x.id
            ))
            .acting_as(&user_a)
            .await;
        res_omit.assert_status(200).assert_json_path("success", true);
        for item in res_omit.json()["data"].as_array().expect("omit data array") {
            let obj = item.as_object().expect("trade object");
            assert!(
                !obj.contains_key("targets"),
                "targets key must be omitted when include_targets is not set"
            );
        }

        let res_false = app
            .get(format!(
                "/api/v1/trades?status=ACTIVE&instrument_id={}&include_targets=false",
                instrument_x.id
            ))
            .acting_as(&user_a)
            .await;
        res_false.assert_status(200).assert_json_path("success", true);
        for item in res_false.json()["data"].as_array().expect("false data array") {
            let obj = item.as_object().expect("trade object");
            assert!(
                !obj.contains_key("targets"),
                "targets key must be omitted when include_targets=false"
            );
        }

        Ok::<_, laravel::Error>(())
    })
    .await?;

    Ok(())
}

#[tokio::test]
async fn streaming_cap_and_idle_pruning_enforce_bounds_safely() -> laravel::Result<()> {
    let app = app::testing::configure()
        .with_env("MAX_STREAMING_INSTRUMENTS", "1")
        .create();

    app.scope(async || {
        // Turn off seeded streaming instruments so we control the exact active count.
        laravel::db::query!("UPDATE instruments SET is_streaming = FALSE")
            .update()
            .await?;

        let inst_a = Instrument::factory().binance().create().await?;
        let inst_b = Instrument::factory().binance().create().await?;

        // First activation succeeds (active becomes 1 == cap).
        let activated_a = app::actions::candles::activate_instrument_streaming(inst_a.id).await?;
        assert!(activated_a);
        assert!(Instrument::find_or_fail(inst_a.id).await?.is_streaming);

        // Second activation is blocked by cap = 1.
        let activated_b = app::actions::candles::activate_instrument_streaming(inst_b.id).await?;
        assert!(!activated_b);
        assert!(!Instrument::find_or_fail(inst_b.id).await?.is_streaming);

        // Prune idle streaming instruments (inst_a has no active trades, alerts, watchlist items, or view key).
        let pruned = app::actions::candles::prune_idle_streaming_instruments().await?;
        assert!(pruned >= 1);
        assert!(!Instrument::find_or_fail(inst_a.id).await?.is_streaming);

        // Now inst_b can be activated since active count dropped below cap.
        let activated_b_after = app::actions::candles::activate_instrument_streaming(inst_b.id).await?;
        assert!(activated_b_after);
        assert!(Instrument::find_or_fail(inst_b.id).await?.is_streaming);

        Ok::<_, laravel::Error>(())
    })
    .await
}
