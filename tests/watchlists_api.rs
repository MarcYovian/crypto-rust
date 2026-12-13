use app::models::{Instrument, User, Watchlist, WatchlistItem};
use app::services::redis_ns;
use laravel::db;
use laravel::redis::{self, Commands};
use laravel::str::Uuid;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::json;

#[laravel::test]
async fn watchlists_and_stats_require_authentication(app: Application) -> laravel::Result<()> {
    let fake_id = Uuid::new_v4();

    app.get("/api/v1/watchlists").await.assert_status(401);
    app.post("/api/v1/watchlists")
        .json(json!({ "name": "Test" }))
        .await
        .assert_status(401);
    app.put(format!("/api/v1/watchlists/{fake_id}"))
        .json(json!({ "name": "Renamed" }))
        .await
        .assert_status(401);
    app.delete(format!("/api/v1/watchlists/{fake_id}"))
        .await
        .assert_status(401);
    app.post(format!("/api/v1/watchlists/{fake_id}/items"))
        .json(json!({ "instrument_id": 1 }))
        .await
        .assert_status(401);
    app.delete(format!("/api/v1/watchlists/{fake_id}/items/1"))
        .await
        .assert_status(401);
    app.get("/api/v1/instruments/1/stats").await.assert_status(401);

    Ok(())
}

#[laravel::test]
async fn watchlists_auto_seed_default_favorites_and_hydrate_redis_ticker(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let streaming = Instrument::factory().binance().streaming().create().await?;
    let non_streaming = Instrument::factory().binance().create().await?;

    let ticker_key = redis_ns::key(&format!("ticker:{}", streaming.ticker.to_ascii_uppercase()));
    let ticker_payload = json!({
        "symbol": streaming.ticker.to_ascii_uppercase(),
        "last_price": "95123.45",
        "price_change": "1234.50",
        "price_change_pct": "1.31",
        "high_24h": "96000.00",
        "low_24h": "93500.00",
        "volume_24h": "12345.67",
        "quote_volume_24h": "1174350000.00",
        "mark_price": "95125.00",
        "funding_rate": "0.0001",
        "next_funding_time": 1_767_571_200_000_i64,
        "updated_at": 1_767_567_600_i64
    })
    .to_string();
    redis::set_ex(&ticker_key, &ticker_payload, 300.seconds()).await?;

    let res = app.get("/api/v1/watchlists").acting_as(&user).await;
    res.assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.watchlists.0.name", "Favorites")
        .assert_json_path("data.watchlists.0.color", "violet")
        .assert_json_path("data.watchlists.0.is_default", true);

    let body: serde_json::Value = serde_json::from_str(&res.text()).expect("json");
    let items = body["data"]["watchlists"][0]["items"].as_array().expect("items array");

    let seeded = items
        .iter()
        .find(|item| item["instrument_id"] == json!(streaming.id))
        .expect("streaming instrument must be seeded");
    assert_eq!(seeded["ticker_snapshot"]["last_price"], "95123.45");
    assert_eq!(seeded["ticker_snapshot"]["mark_price"], "95125.00");

    assert!(
        !items
            .iter()
            .any(|item| item["instrument_id"] == json!(non_streaming.id)),
        "non-streaming instrument must not be seeded into Favorites"
    );

    // Calling GET again is idempotent (still 1 default watchlist)
    let res2 = app.get("/api/v1/watchlists").acting_as(&user).await;
    res2.assert_status(200);
    let body2: serde_json::Value = serde_json::from_str(&res2.text()).expect("json");
    assert_eq!(body2["data"]["watchlists"].as_array().expect("watchlists").len(), 1);

    let mut conn = redis::default_connection()?;
    let _: usize = conn.del(&ticker_key).await?;

    Ok(())
}

#[laravel::test]
async fn watchlists_crud_reorder_items_streaming_flip_and_policy(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let inst_a = Instrument::factory().binance().streaming().create().await?;
    let inst_b = Instrument::factory().binance().create().await?;
    let inst_c = Instrument::factory().binance().create().await?;

    // Trigger default Favorites creation
    let list_res = app.get("/api/v1/watchlists").acting_as(&user).await;
    list_res.assert_status(200);
    let list_body: serde_json::Value = serde_json::from_str(&list_res.text()).expect("json");
    let default_id = list_body["data"]["watchlists"][0]["id"]
        .as_str()
        .expect("default id")
        .to_owned();

    // Cannot delete default watchlist -> 422
    app.delete(format!("/api/v1/watchlists/{default_id}"))
        .acting_as(&user)
        .await
        .assert_status(422)
        .assert_json_path("error.code", "CANNOT_DELETE_DEFAULT_WATCHLIST");

    // Create custom watchlist with inst_a and inst_b (inst_b becomes streaming)
    let create_res = app
        .post("/api/v1/watchlists")
        .acting_as(&user)
        .json(json!({
            "name": "Momentum",
            "color": "emerald",
            "instrument_ids": [inst_a.id, inst_b.id]
        }))
        .await;
    create_res
        .assert_status(201)
        .assert_json_path("success", true)
        .assert_json_path("data.watchlist.name", "Momentum")
        .assert_json_path("data.watchlist.color", "emerald")
        .assert_json_path("data.watchlist.is_default", false);

    let create_body: serde_json::Value = serde_json::from_str(&create_res.text()).expect("json");
    let custom_id = create_body["data"]["watchlist"]["id"]
        .as_str()
        .expect("custom id")
        .to_owned();
    let item_0_id = create_body["data"]["watchlist"]["items"][0]["id"]
        .as_str()
        .expect("item 0 id")
        .to_owned();
    let item_1_id = create_body["data"]["watchlist"]["items"][1]["id"]
        .as_str()
        .expect("item 1 id")
        .to_owned();

    let inst_b_reloaded = Instrument::find_or_fail(inst_b.id).await?;
    assert!(
        inst_b_reloaded.is_streaming,
        "creating watchlist with non-streaming instrument must flip is_streaming = TRUE"
    );

    // Rename, recolor, and reorder item_ids
    let update_res = app
        .put(format!("/api/v1/watchlists/{custom_id}"))
        .acting_as(&user)
        .json(json!({
            "name": "Momentum Pro",
            "color": "amber",
            "item_ids": [item_1_id, item_0_id]
        }))
        .await;
    update_res
        .assert_status(200)
        .assert_json_path("data.watchlist.name", "Momentum Pro")
        .assert_json_path("data.watchlist.color", "amber")
        .assert_json_path("data.watchlist.items.0.id", item_1_id.as_str())
        .assert_json_path("data.watchlist.items.1.id", item_0_id.as_str());

    // Duplicate item_ids -> 422
    app.put(format!("/api/v1/watchlists/{custom_id}"))
        .acting_as(&user)
        .json(json!({
            "item_ids": [item_0_id, item_0_id]
        }))
        .await
        .assert_status(422);

    // Foreign item_id -> 422
    let foreign_id = Uuid::new_v4();
    app.put(format!("/api/v1/watchlists/{custom_id}"))
        .acting_as(&user)
        .json(json!({
            "item_ids": [foreign_id]
        }))
        .await
        .assert_status(422);

    // Add inst_c (non-streaming) -> flips is_streaming = TRUE
    assert!(!Instrument::find_or_fail(inst_c.id).await?.is_streaming);
    let add_res = app
        .post(format!("/api/v1/watchlists/{custom_id}/items"))
        .acting_as(&user)
        .json(json!({ "instrument_id": inst_c.id }))
        .await;
    add_res.assert_status(201);
    let add_body: serde_json::Value = serde_json::from_str(&add_res.text()).expect("json");
    assert_eq!(
        add_body["data"]["watchlist"]["items"].as_array().expect("items").len(),
        3
    );
    assert!(Instrument::find_or_fail(inst_c.id).await?.is_streaming);

    // Idempotent re-add of inst_c -> still 3 items
    let readd_res = app
        .post(format!("/api/v1/watchlists/{custom_id}/items"))
        .acting_as(&user)
        .json(json!({ "instrument_id": inst_c.id }))
        .await;
    readd_res.assert_status(201);
    let readd_body: serde_json::Value = serde_json::from_str(&readd_res.text()).expect("json");
    assert_eq!(
        readd_body["data"]["watchlist"]["items"]
            .as_array()
            .expect("items")
            .len(),
        3
    );

    // Remove inst_c -> 200, then removing again -> 404
    let del_item_res = app
        .delete(format!("/api/v1/watchlists/{custom_id}/items/{}", inst_c.id))
        .acting_as(&user)
        .await;
    del_item_res
        .assert_status(200)
        .assert_json_path("data.deleted", true)
        .assert_json_path("data.instrument_id", inst_c.id);

    app.delete(format!("/api/v1/watchlists/{custom_id}/items/{}", inst_c.id))
        .acting_as(&user)
        .await
        .assert_status(404)
        .assert_json_path("error.code", "WATCHLIST_ITEM_NOT_FOUND");

    // Cross-user policy isolation -> 404
    app.put(format!("/api/v1/watchlists/{custom_id}"))
        .acting_as(&other)
        .json(json!({ "name": "Hijack" }))
        .await
        .assert_status(404);
    app.delete(format!("/api/v1/watchlists/{custom_id}"))
        .acting_as(&other)
        .await
        .assert_status(404);
    app.post(format!("/api/v1/watchlists/{custom_id}/items"))
        .acting_as(&other)
        .json(json!({ "instrument_id": inst_c.id }))
        .await
        .assert_status(404);
    app.delete(format!("/api/v1/watchlists/{custom_id}/items/{}", inst_a.id))
        .acting_as(&other)
        .await
        .assert_status(404);

    // Delete custom watchlist
    app.delete(format!("/api/v1/watchlists/{custom_id}"))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_json_path("data.deleted", true);

    let custom_uuid = Uuid::parse_str(&custom_id).expect("uuid");
    assert!(Watchlist::find(custom_uuid).await?.is_none());
    assert_eq!(
        WatchlistItem::query()
            .filter(WatchlistItem::watchlist_id.eq(custom_uuid))
            .count()
            .await?,
        0
    );

    Ok(())
}

#[laravel::test]
async fn instruments_all_filter_and_stats_hot_and_cold_paths(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let streaming = Instrument::factory().binance().streaming().create().await?;
    let non_streaming = Instrument::factory().binance().create().await?;
    let inactive = Instrument::factory().binance().inactive().create().await?;

    // Default /api/v1/instruments returns only streaming instruments
    let default_res = app.get("/api/v1/instruments").acting_as(&user).await;
    default_res.assert_status(200);
    let default_body: serde_json::Value = serde_json::from_str(&default_res.text()).expect("json");
    let default_list = default_body["data"]["instruments"].as_array().expect("instruments");
    assert!(default_list.iter().any(|i| i["id"] == json!(streaming.id)));
    assert!(!default_list.iter().any(|i| i["id"] == json!(non_streaming.id)));
    assert!(!default_list.iter().any(|i| i["id"] == json!(inactive.id)));

    // ?all=true returns all active instruments including non-streaming, still excluding inactive
    let all_res = app.get("/api/v1/instruments?all=true").acting_as(&user).await;
    all_res.assert_status(200);
    let all_body: serde_json::Value = serde_json::from_str(&all_res.text()).expect("json");
    let all_list = all_body["data"]["instruments"].as_array().expect("instruments");
    assert!(all_list.iter().any(|i| i["id"] == json!(streaming.id)));
    assert!(all_list.iter().any(|i| i["id"] == json!(non_streaming.id)));
    assert!(!all_list.iter().any(|i| i["id"] == json!(inactive.id)));

    // 404 for inactive or missing instrument stats
    app.get(format!("/api/v1/instruments/{}/stats", inactive.id))
        .acting_as(&user)
        .await
        .assert_status(404)
        .assert_json_path("error.code", "INSTRUMENT_NOT_FOUND");
    app.get("/api/v1/instruments/999999/stats")
        .acting_as(&user)
        .await
        .assert_status(404)
        .assert_json_path("error.code", "INSTRUMENT_NOT_FOUND");

    // Seed 2 days of candles_1m so candles_1d continuous aggregate has 2 daily rows for cold fallback
    let today_start: i64 = db::query!(
        "SELECT EXTRACT(EPOCH FROM (date_trunc('day', NOW() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'))::bigint"
    )
    .scalar()
    .await?
    .expect("today start");
    let yesterday_start = today_start - 86_400;

    let id = non_streaming.id;
    db::query!(
        "INSERT INTO candles_1m (time, instrument_id, open, high, low, close, volume)
         VALUES
            (to_timestamp({yesterday_start}), {id}, 100, 110, 95, 105, 50),
            (to_timestamp({today_start}), {id}, 105, 120, 102, 115, 70)
         ON CONFLICT (instrument_id, time) DO UPDATE SET
            open = EXCLUDED.open,
            high = EXCLUDED.high,
            low = EXCLUDED.low,
            close = EXCLUDED.close,
            volume = EXCLUDED.volume"
    )
    .insert()
    .await?;

    let symbol = non_streaming.ticker.to_ascii_uppercase();
    let ticker_key = redis_ns::key(&format!("ticker:{symbol}"));
    let stats_key = redis_ns::key(&format!("stats52w:{symbol}"));

    // Ensure Redis keys are absent for cold path test
    let mut conn = redis::default_connection()?;
    let _: usize = conn.del(&ticker_key).await?;
    let _: usize = conn.del(&stats_key).await?;

    // Cold path: builds ticker_snapshot from candles_1d and caches stats52w:{SYMBOL}
    let cold_res = app
        .get(format!("/api/v1/instruments/{}/stats", non_streaming.id))
        .acting_as(&user)
        .await;
    cold_res
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.instrument_id", non_streaming.id)
        .assert_json_path("data.ticker_snapshot.last_price", "115")
        .assert_json_path("data.ticker_snapshot.price_change", "10")
        .assert_json_path("data.high_52w", "120")
        .assert_json_path("data.low_52w", "95")
        .assert_json_path("data.avg_volume_30d", "60");

    assert!(
        redis::get(&stats_key).await?.is_some(),
        "stats52w:{symbol} must be cached in Redis after cold miss"
    );

    // Hot path: set ticker:{SYMBOL} in Redis and verify it takes precedence
    let hot_ticker = json!({
        "symbol": symbol,
        "last_price": "125.5",
        "price_change": "20.5",
        "price_change_pct": "19.52",
        "high_24h": "126",
        "low_24h": "102",
        "volume_24h": "99",
        "quote_volume_24h": "12000",
        "mark_price": "125.6",
        "funding_rate": "0.0002",
        "next_funding_time": 1_767_571_200_000_i64,
        "updated_at": today_start + 60
    })
    .to_string();
    redis::set_ex(&ticker_key, &hot_ticker, 300.seconds()).await?;

    let hot_res = app
        .get(format!("/api/v1/instruments/{}/stats", non_streaming.id))
        .acting_as(&user)
        .await;
    hot_res
        .assert_status(200)
        .assert_json_path("data.ticker_snapshot.last_price", "125.5")
        .assert_json_path("data.ticker_snapshot.mark_price", "125.6")
        .assert_json_path("data.high_52w", "120");

    let _: usize = conn.del(&ticker_key).await?;
    let _: usize = conn.del(&stats_key).await?;

    Ok(())
}
