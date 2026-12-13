use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use app::console::sync_instruments::{SyncedBinanceInstrument, upsert_binance_instruments};
use app::models::Instrument;
use app::services::binance_market_stream::{
    MarkPriceInfo, STREAM_SUBSCRIBE_CHANNEL, TickerSnapshot, build_kline_subscribe_frames,
    compute_recent_backfill_start_ms, handle_ticker_ws_text_frame, handle_ws_text_frame,
    load_active_binance_instruments, notify_stream_subscribe, upsert_candles_1m, warmup_aggregators,
};
use app::services::kline_aggregator::{CandleBar, ChartTimeframe, MultiTfAggregator};
use app::services::redis_ns;
use laravel::db;
use laravel::numeric::Decimal as DbDecimal;
use laravel::redis::{self, Commands};
use laravel::stream::StreamExt;
use laravel::task;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use rust_decimal::Decimal;

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).expect("valid decimal")
}

#[laravel::test]
async fn binance_stream_db_warmup_redis_hot_path_and_cold_path_work(_app: Application) -> laravel::Result<()> {
    let instrument = Instrument::factory().binance().streaming().create().await?;
    let ticker = instrument.ticker.clone();
    let non_streaming = Instrument::factory().binance().create().await?;

    let active = load_active_binance_instruments(Some(&[instrument.id])).await?;
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].id, instrument.id);
    assert_eq!(active[0].ticker, ticker);

    let all_active = load_active_binance_instruments(None).await?;
    assert!(
        all_active.iter().all(|inst| inst.id != non_streaming.id),
        "non-streaming instrument must be excluded from the stream roster"
    );

    let day_start: i64 = db::query!(
        "SELECT EXTRACT(EPOCH FROM (date_trunc('day', NOW() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'))::bigint AS epoch"
    )
    .scalar()
    .await?
    .expect("UTC day start epoch");

    // Seed 2 closed 1m candles into candles_1m and test ON CONFLICT DO UPDATE idempotency
    let initial_bars = vec![
        CandleBar {
            time: day_start,
            open: dec("100.00"),
            high: dec("105.00"),
            low: dec("99.50"),
            close: dec("104.00"),
            volume: dec("10.25"),
            is_closed: true,
        },
        CandleBar {
            time: day_start + 60,
            open: dec("104.00"),
            high: dec("106.00"),
            low: dec("103.00"),
            close: dec("105.50"),
            volume: dec("5.00"),
            is_closed: true,
        },
    ];
    upsert_candles_1m(instrument.id, &initial_bars).await?;

    // Upsert updated volume on minute 1 to verify ON CONFLICT (instrument_id, time) DO UPDATE
    let corrected_bar = CandleBar {
        time: day_start + 60,
        open: dec("104.00"),
        high: dec("107.00"),
        low: dec("103.00"),
        close: dec("105.50"),
        volume: dec("5.75"),
        is_closed: true,
    };
    upsert_candles_1m(instrument.id, &[corrected_bar]).await?;

    let mut aggregators = warmup_aggregators(&active).await?;
    let m5_warm = aggregators
        .get(&instrument.id)
        .and_then(|agg| agg.current_bar(ChartTimeframe::M5))
        .copied()
        .expect("warmed 5m bar");
    assert_eq!(m5_warm.time, day_start);
    assert_eq!(m5_warm.open, dec("100.00"));
    assert_eq!(m5_warm.high, dec("107.00"));
    assert_eq!(m5_warm.low, dec("99.50"));
    assert_eq!(m5_warm.close, dec("105.50"));
    assert_eq!(m5_warm.volume, dec("16.00"));
    assert!(!m5_warm.is_closed);

    // Subscribe to Redis Pub/Sub channel before triggering hot-path WS frame
    let channel_5m = redis_ns::channel(&format!("candle:{ticker}:5m"));
    let mut sub = redis::default_connection()?.subscribe(&channel_5m).await?;

    let mut by_ticker = HashMap::new();
    by_ticker.insert(ticker.clone(), instrument.id);

    // Open intra-minute WS frame (x = false): should update Redis hot path with TTL 300, NOT persist to candles_1m
    let minute2_ms = (day_start + 120) * 1_000;
    let open_ws_json = serde_json::json!({
        "stream": format!("{}@kline_1m", ticker.to_ascii_lowercase()),
        "data": {
            "e": "kline",
            "E": minute2_ms + 15_000,
            "s": ticker,
            "k": {
                "t": minute2_ms,
                "T": minute2_ms + 59_999,
                "s": ticker,
                "i": "1m",
                "o": "105.50",
                "c": "108.25",
                "h": "109.00",
                "l": "105.00",
                "v": "2.50",
                "x": false
            }
        }
    })
    .to_string();

    handle_ws_text_frame(&open_ws_json, &by_ticker, &mut aggregators).await?;

    let pub_msg = task::timeout(5.seconds(), sub.next())
        .await
        .map_err(|_| laravel::Error::msg("timed out waiting for pubsub candle message"))?
        .expect("pubsub candle message");
    let pub_json: serde_json::Value = pub_msg.json()?;
    assert_eq!(pub_json["symbol"], ticker);
    assert_eq!(pub_json["tf"], "5m");
    assert_eq!(pub_json["time"], day_start);
    assert_eq!(dec(pub_json["open"].as_str().expect("open str")), dec("100.00"));
    assert_eq!(dec(pub_json["high"].as_str().expect("high str")), dec("109.00"));
    assert_eq!(dec(pub_json["low"].as_str().expect("low str")), dec("99.50"));
    assert_eq!(dec(pub_json["close"].as_str().expect("close str")), dec("108.25"));
    assert_eq!(dec(pub_json["volume"].as_str().expect("volume str")), dec("18.50"));
    assert_eq!(pub_json["is_closed"], false);

    for tf in ChartTimeframe::ALL {
        let live_key = redis_ns::key(&format!("live:{ticker}:{}", tf.as_str()));
        let ttl: i64 = redis::default_connection()?.command("TTL").arg(&live_key).await?;
        assert!(ttl > 0 && ttl <= 300, "unexpected ttl for {live_key}: {ttl}");
    }

    let live_key_5m = redis_ns::key(&format!("live:{ticker}:5m"));
    let cached_5m: serde_json::Value =
        serde_json::from_str(&redis::get(&live_key_5m).await?.expect("live:ticker:5m key must exist"))?;
    assert_eq!(
        dec(cached_5m["volume"].as_str().expect("cached volume str")),
        dec("18.50")
    );
    assert_eq!(cached_5m["is_closed"], false);

    let open_row_count: i64 = db::query!("SELECT COUNT(*) FROM candles_1m WHERE instrument_id = {instrument.id}")
        .scalar()
        .await?
        .unwrap_or(0);
    assert_eq!(open_row_count, 2, "open tick (x=false) must NOT write to candles_1m");

    // Closed WS frame (x = true): should update Redis AND persist 3rd row to candles_1m
    let closed_ws_json = serde_json::json!({
        "stream": format!("{}@kline_1m", ticker.to_ascii_lowercase()),
        "data": {
            "e": "kline",
            "E": minute2_ms + 60_000,
            "s": ticker,
            "k": {
                "t": minute2_ms,
                "T": minute2_ms + 59_999,
                "s": ticker,
                "i": "1m",
                "o": "105.50",
                "c": "108.75",
                "h": "109.50",
                "l": "105.00",
                "v": "4.00",
                "x": true
            }
        }
    })
    .to_string();

    handle_ws_text_frame(&closed_ws_json, &by_ticker, &mut aggregators).await?;

    let pub_msg2 = task::timeout(5.seconds(), sub.next())
        .await
        .map_err(|_| laravel::Error::msg("timed out waiting for second pubsub candle message"))?
        .expect("second pubsub candle message");
    let pub_json2: serde_json::Value = pub_msg2.json()?;
    assert_eq!(dec(pub_json2["volume"].as_str().expect("volume2 str")), dec("20.00"));
    assert_eq!(dec(pub_json2["close"].as_str().expect("close2 str")), dec("108.75"));
    assert_eq!(pub_json2["is_closed"], false);

    let closed_row_count: i64 = db::query!("SELECT COUNT(*) FROM candles_1m WHERE instrument_id = {instrument.id}")
        .scalar()
        .await?
        .unwrap_or(0);
    assert_eq!(closed_row_count, 3, "closed tick (x=true) must persist to candles_1m");

    // Clean up test keys from Redis
    let keys: Vec<String> = ChartTimeframe::ALL
        .iter()
        .map(|tf| redis_ns::key(&format!("live:{ticker}:{}", tf.as_str())))
        .collect();
    let mut conn = redis::default_connection()?;
    for key in &keys {
        let _: usize = conn.del(key).await?;
    }

    Ok(())
}

#[laravel::test]
async fn sync_instruments_upsert_inserts_and_preserves_streaming_flag(_app: Application) -> laravel::Result<()> {
    let existing = Instrument::factory().binance().streaming().create().await?;
    let existing_ticker = existing.ticker.clone();
    let existing_name = existing.name.clone();
    let onboard_ms = 1_600_000_000_000_i64;
    let onboard_date = Timestamp::from_millisecond(onboard_ms).expect("valid onboard timestamp");
    let tick_size: DbDecimal = "0.0000000001".parse().expect("valid tick size");
    let step_size: DbDecimal = "0.001".parse().expect("valid step size");

    let items = vec![
        SyncedBinanceInstrument {
            ticker: existing_ticker.clone(),
            name: "Curated Name Perpetual".to_string(),
            base_currency: "TEST".to_string(),
            quote_currency: "USDT".to_string(),
            price_scale: 10,
            volume_scale: 3,
            tick_size: Some(tick_size.clone()),
            step_size: Some(step_size.clone()),
            onboard_date: Some(onboard_date),
        },
        SyncedBinanceInstrument {
            ticker: "SYNCTESTUSDT".to_string(),
            name: "SYNCTEST Perpetual".to_string(),
            base_currency: "SYNCTEST".to_string(),
            quote_currency: "USDT".to_string(),
            price_scale: 4,
            volume_scale: 2,
            tick_size: Some(tick_size.clone()),
            step_size: Some(step_size.clone()),
            onboard_date: Some(onboard_date),
        },
    ];

    let affected = upsert_binance_instruments(1, &items).await?;
    assert_eq!(affected, 2);

    let existing_after = Instrument::query()
        .filter(Instrument::id.eq(existing.id))
        .first_or_fail()
        .await?;
    assert!(
        existing_after.is_streaming,
        "existing is_streaming must be preserved on conflict"
    );
    assert_eq!(
        existing_after.name, existing_name,
        "curated display name must be preserved on conflict"
    );
    assert_eq!(existing_after.tick_size, Some(tick_size.clone()));
    assert_eq!(existing_after.step_size, Some(step_size.clone()));
    assert_eq!(
        existing_after.onboard_date.map(|date| date.as_millisecond()),
        Some(onboard_ms)
    );

    let inserted = Instrument::query()
        .filter(Instrument::ticker.eq("SYNCTESTUSDT"))
        .first_or_fail()
        .await?;
    assert!(!inserted.is_streaming, "new synced instruments are not streamed");
    assert!(inserted.is_active);
    assert_eq!(inserted.name, "SYNCTEST Perpetual");
    assert_eq!(inserted.base_currency, "SYNCTEST");
    assert_eq!(inserted.price_scale, 4);
    assert_eq!(inserted.volume_scale, 2);
    assert_eq!(inserted.tick_size, Some(tick_size));
    assert_eq!(inserted.step_size, Some(step_size));
    assert_eq!(
        inserted.onboard_date.map(|date| date.as_millisecond()),
        Some(onboard_ms)
    );

    Ok(())
}

#[test]
fn multi_tf_aggregator_supports_3m_30m_2h_4h_and_monday_1w() {
    let mut agg = MultiTfAggregator::new();
    // 2026-01-05T00:00:00Z = Monday 00:00 UTC (1767571200)
    let monday = 1_767_571_200_i64;

    // Feed 3 closed 1m bars -> 3m closes at minute 2 (00:02)
    for i in 0..3 {
        let updates = agg.update(CandleBar {
            time: monday + i * 60,
            open: dec("100"),
            high: dec("105"),
            low: dec("99"),
            close: dec("103"),
            volume: dec("2"),
            is_closed: true,
        });
        let m3 = updates.iter().find(|(tf, _)| *tf == ChartTimeframe::M3).expect("3m").1;
        assert_eq!(m3.time, monday);
        assert_eq!(m3.is_closed, i == 2);
    }

    let m3 = agg.current_bar(ChartTimeframe::M3).expect("3m bar");
    assert_eq!(m3.volume, dec("6"));

    // Verify 30m, 2h, 4h, 1w all aligned to Monday 00:00 UTC
    for tf in [
        ChartTimeframe::M30,
        ChartTimeframe::H2,
        ChartTimeframe::H4,
        ChartTimeframe::W1,
    ] {
        let bar = agg.current_bar(tf).expect("tf bar");
        assert_eq!(bar.time, monday, "tf={tf}");
        assert_eq!(bar.volume, dec("6"), "tf={tf}");
        assert!(!bar.is_closed, "tf={tf}");
    }

    // Feed minute 29 (00:29) -> 30m closes, 2h/4h/1w remain open
    let min29 = agg.update(CandleBar {
        time: monday + 29 * 60,
        open: dec("103"),
        high: dec("106"),
        low: dec("102"),
        close: dec("104"),
        volume: dec("1"),
        is_closed: true,
    });
    let m30 = min29.iter().find(|(tf, _)| *tf == ChartTimeframe::M30).expect("30m").1;
    assert!(m30.is_closed);

    // Feed minute 119 (01:59) -> 2h closes, 4h/1w remain open
    let min119 = agg.update(CandleBar {
        time: monday + 119 * 60,
        open: dec("104"),
        high: dec("107"),
        low: dec("103"),
        close: dec("105"),
        volume: dec("1"),
        is_closed: true,
    });
    assert!(
        min119
            .iter()
            .find(|(tf, _)| *tf == ChartTimeframe::H2)
            .expect("2h")
            .1
            .is_closed
    );
    assert!(
        !min119
            .iter()
            .find(|(tf, _)| *tf == ChartTimeframe::H4)
            .expect("4h")
            .1
            .is_closed
    );

    // Feed minute 239 (03:59) -> 4h closes, 1w remains open
    let min239 = agg.update(CandleBar {
        time: monday + 239 * 60,
        open: dec("105"),
        high: dec("108"),
        low: dec("104"),
        close: dec("106"),
        volume: dec("1"),
        is_closed: true,
    });
    assert!(
        min239
            .iter()
            .find(|(tf, _)| *tf == ChartTimeframe::H4)
            .expect("4h")
            .1
            .is_closed
    );
    assert!(
        !min239
            .iter()
            .find(|(tf, _)| *tf == ChartTimeframe::W1)
            .expect("1w")
            .1
            .is_closed
    );

    // Feed Sunday 23:59 (end of week) -> 1w closes
    let sun_end = monday + 604_800 - 60;
    let sun_updates = agg.update(CandleBar {
        time: sun_end,
        open: dec("106"),
        high: dec("110"),
        low: dec("105"),
        close: dec("109"),
        volume: dec("3"),
        is_closed: true,
    });
    let w1 = sun_updates
        .iter()
        .find(|(tf, _)| *tf == ChartTimeframe::W1)
        .expect("1w")
        .1;
    assert_eq!(w1.time, monday);
    assert!(w1.is_closed);
}

#[laravel::test]
async fn ticker_ws_frame_merges_mark_price_filters_active_and_publishes_to_redis(
    _app: Application,
) -> laravel::Result<()> {
    let mut active_symbols = HashSet::new();
    active_symbols.insert("TESTTICKERUSDT".to_owned());
    let mut mark_prices: HashMap<String, MarkPriceInfo> = HashMap::new();

    let ticker_key = redis_ns::key("ticker:TESTTICKERUSDT");
    let ignored_key = redis_ns::key("ticker:IGNOREDUSDT");
    let mut conn = redis::default_connection()?;
    let _: usize = conn.del(&ticker_key).await?;
    let _: usize = conn.del(&ignored_key).await?;

    let mut sub = redis::default_connection()?.subscribe(&ticker_key).await?;

    // 1. Feed !markPrice@arr@1s (including a delivery contract with empty funding rate)
    let mark_frame = serde_json::json!({
        "stream": "!markPrice@arr@1s",
        "data": [
            {
                "e": "markPriceUpdate",
                "E": 1_767_571_200_000_i64,
                "s": "TESTTICKERUSDT",
                "p": "95120.50",
                "r": "0.00012500",
                "T": 1_767_600_000_000_i64
            },
            {
                "e": "markPriceUpdate",
                "E": 1_767_571_200_000_i64,
                "s": "BTCUSDT_260327",
                "p": "96000.00",
                "r": "",
                "T": 0
            }
        ]
    })
    .to_string();

    let count_mark = handle_ticker_ws_text_frame(&mark_frame, &active_symbols, &mut mark_prices).await?;
    assert_eq!(count_mark, 0);
    assert!(mark_prices.contains_key("TESTTICKERUSDT"));
    assert!(!mark_prices.contains_key("BTCUSDT_260327"));

    // 2. Feed !ticker@arr with active + inactive symbols
    let ticker_frame = serde_json::json!({
        "stream": "!ticker@arr",
        "data": [
            {
                "e": "24hrTicker",
                "E": 1_767_571_205_500_i64,
                "s": "TESTTICKERUSDT",
                "p": "1200.50",
                "P": "1.28",
                "c": "95110.00",
                "h": "96000.00",
                "l": "93500.00",
                "v": "15000.25",
                "q": "1426650000.00"
            },
            {
                "e": "24hrTicker",
                "E": 1_767_571_205_500_i64,
                "s": "IGNOREDUSDT",
                "p": "10.00",
                "P": "1.00",
                "c": "100.00",
                "h": "105.00",
                "l": "95.00",
                "v": "1000.00",
                "q": "100000.00"
            }
        ]
    })
    .to_string();

    let count_ticker = handle_ticker_ws_text_frame(&ticker_frame, &active_symbols, &mut mark_prices).await?;
    assert_eq!(count_ticker, 1);

    let pub_msg = task::timeout(5.seconds(), sub.next())
        .await
        .map_err(|_| laravel::Error::msg("timed out waiting for ticker pubsub message"))?
        .expect("ticker pubsub message");
    let pub_snapshot: TickerSnapshot = pub_msg.json()?;
    assert_eq!(pub_snapshot.symbol, "TESTTICKERUSDT");
    assert_eq!(pub_snapshot.last_price, dec("95110"));
    assert_eq!(pub_snapshot.mark_price, Some(dec("95120.5")));
    assert_eq!(pub_snapshot.funding_rate, Some(dec("0.000125")));
    assert_eq!(pub_snapshot.next_funding_time, Some(1_767_600_000_000));
    assert_eq!(pub_snapshot.updated_at, 1_767_571_205);

    let ttl: i64 = conn.command("TTL").arg(&ticker_key).await?;
    assert!(ttl > 0 && ttl <= 300, "unexpected ticker ttl: {ttl}");

    let cached_raw = redis::get(&ticker_key)
        .await?
        .expect("ticker key must be cached in Redis");
    let cached: TickerSnapshot = serde_json::from_str(&cached_raw)?;
    assert_eq!(cached, pub_snapshot);
    assert!(redis::get(&ignored_key).await?.is_none());

    let _: usize = conn.del(&ticker_key).await?;

    Ok(())
}

#[laravel::test]
async fn dynamic_subscribe_payload_and_notification_roundtrip(_app: Application) -> laravel::Result<()> {
    assert_eq!(STREAM_SUBSCRIBE_CHANNEL, "market:stream:subscribe");

    let mut sub = redis::default_connection()?
        .subscribe(redis_ns::channel(STREAM_SUBSCRIBE_CHANNEL))
        .await?;

    notify_stream_subscribe(9876).await?;

    let msg = task::timeout(2.seconds(), sub.next())
        .await
        .map_err(|_| laravel::Error::msg("timed out waiting for stream subscribe pubsub"))?
        .expect("stream subscribe message");
    assert_eq!(msg.text().trim(), "9876");

    let tickers: Vec<String> = (1..=55).map(|i| format!("COIN{i}USDT")).collect();
    let frames = build_kline_subscribe_frames(&tickers, 10);
    assert_eq!(frames.len(), 2);

    let first: serde_json::Value = serde_json::from_str(&frames[0])?;
    assert_eq!(first["method"], "SUBSCRIBE");
    assert_eq!(first["id"], 10);
    assert_eq!(first["params"].as_array().expect("params").len(), 50);
    assert_eq!(first["params"][0], "coin1usdt@kline_1m");

    let second: serde_json::Value = serde_json::from_str(&frames[1])?;
    assert_eq!(second["method"], "SUBSCRIBE");
    assert_eq!(second["id"], 11);
    assert_eq!(second["params"].as_array().expect("params").len(), 5);
    assert_eq!(second["params"][4], "coin55usdt@kline_1m");

    let now = "2026-12-12T00:00:00Z[UTC]"
        .parse::<laravel::time::ZonedDateTime>()
        .expect("valid timestamp");
    let day_ago_ms = now.minus(24.hours()).timestamp().as_second().div_euclid(60) * 60 * 1_000;
    let recent_epoch = now.minus(15.minutes()).timestamp().as_second();
    assert_eq!(
        compute_recent_backfill_start_ms(now.clone(), None, Some(recent_epoch)),
        (recent_epoch + 60) * 1_000
    );
    assert_eq!(
        compute_recent_backfill_start_ms(now, None, Some(recent_epoch - 10 * 86_400)),
        day_ago_ms
    );

    Ok(())
}
