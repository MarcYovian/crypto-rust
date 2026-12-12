use std::collections::{HashMap, HashSet};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use laravel::console::Shutdown;
use laravel::db::{self, values};
use laravel::redis;
use laravel::task;
use laravel::time::{Dates, Timestamp, ToSpan, ZonedDateTime};
use rand::Rng;
use reqwest::StatusCode;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

use crate::services::kline_aggregator::{CandleBar, ChartTimeframe, MultiTfAggregator};
use crate::services::price_alert_evaluator::PriceAlertEvaluator;

const BINANCE_FAPI_KLINES_URL: &str = "https://fapi.binance.com/fapi/v1/klines";
const BINANCE_FSTREAM_BASE_URL: &str = "wss://fstream.binance.com/market/stream?streams=";
const MAX_STREAMS_PER_SHARD: usize = 1024;
pub const KLINES_PAGE_LIMIT: usize = 1500;
const UPSERT_CHUNK_SIZE: usize = 500;
const BACKFILL_CONCURRENCY: usize = 10;
const RATE_LIMIT_WEIGHT_THRESHOLD: u32 = 1800;
const REDIS_LIVE_TTL_SECS: u64 = 300;
const WS_READ_WATCHDOG_SECS: u64 = 240;
const WS_PROACTIVE_RECONNECT_SECS: u64 = 82_800;
const BINANCE_TICKER_STREAM_URL: &str = "wss://fstream.binance.com/market/stream?streams=!ticker@arr/!markPrice@arr@1s";
const ACTIVE_SYMBOL_REFRESH_SECS: u64 = 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveInstrument {
    pub id: i32,
    pub ticker: String,
    pub onboard_date: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedisCandlePayload {
    pub symbol: String,
    pub tf: String,
    pub time: i64,
    #[serde(with = "rust_decimal::serde::str")]
    pub open: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub high: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub low: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub close: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub volume: Decimal,
    pub is_closed: bool,
}

impl RedisCandlePayload {
    pub fn from_bar(symbol: &str, tf: ChartTimeframe, bar: CandleBar) -> Self {
        Self {
            symbol: symbol.to_string(),
            tf: tf.as_str().to_string(),
            time: bar.time,
            open: bar.open,
            high: bar.high,
            low: bar.low,
            close: bar.close,
            volume: bar.volume,
            is_closed: bar.is_closed,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TickerSnapshot {
    pub symbol: String,
    #[serde(with = "rust_decimal::serde::str")]
    pub last_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub price_change: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub price_change_pct: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub high_24h: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub low_24h: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub volume_24h: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub quote_volume_24h: Decimal,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub mark_price: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub funding_rate: Option<Decimal>,
    pub next_funding_time: Option<i64>,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkPriceInfo {
    pub mark_price: Decimal,
    pub funding_rate: Decimal,
    pub next_funding_time: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedRestKline {
    pub open_time_ms: i64,
    pub close_time_ms: i64,
    pub bar: CandleBar,
}

#[derive(Debug, Deserialize)]
struct WsCombinedStreamMessage {
    data: Option<WsKlineEnvelope>,
}

#[derive(Debug, Deserialize)]
struct WsKlineEnvelope {
    #[serde(rename = "e", default)]
    event_type: String,
    #[serde(rename = "s", default)]
    symbol: String,
    #[serde(rename = "k")]
    kline: Option<WsKlineData>,
}

#[derive(Debug, Deserialize)]
struct WsKlineData {
    #[serde(rename = "t")]
    start_time_ms: i64,
    #[serde(rename = "s")]
    symbol: String,
    #[serde(rename = "o")]
    open: String,
    #[serde(rename = "c")]
    close: String,
    #[serde(rename = "h")]
    high: String,
    #[serde(rename = "l")]
    low: String,
    #[serde(rename = "v")]
    volume: String,
    #[serde(rename = "x")]
    is_closed: bool,
}

#[derive(Debug, Deserialize)]
struct WsTickerCombinedMessage {
    #[serde(default)]
    stream: String,
    data: Option<Vec<serde_json::Value>>,
}

#[derive(Debug, Deserialize)]
struct WsMarkPriceItem {
    #[serde(rename = "e", default)]
    event_type: String,
    #[serde(rename = "s", default)]
    symbol: String,
    #[serde(rename = "p", default)]
    mark_price: String,
    #[serde(rename = "r", default)]
    funding_rate: String,
    #[serde(rename = "T", default)]
    next_funding_time: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct WsTickerItem {
    #[serde(rename = "e", default)]
    event_type: String,
    #[serde(rename = "E")]
    event_time_ms: Option<i64>,
    #[serde(rename = "s", default)]
    symbol: String,
    #[serde(rename = "p", default)]
    price_change: String,
    #[serde(rename = "P", default)]
    price_change_pct: String,
    #[serde(rename = "c", default)]
    last_price: String,
    #[serde(rename = "h", default)]
    high_24h: String,
    #[serde(rename = "l", default)]
    low_24h: String,
    #[serde(rename = "v", default)]
    volume_24h: String,
    #[serde(rename = "q", default)]
    quote_volume_24h: String,
}

pub async fn load_active_binance_instruments(instrument_ids: Option<&[i32]>) -> laravel::Result<Vec<ActiveInstrument>> {
    let rows = db::query!(
        "SELECT i.id, i.ticker, i.onboard_date
         FROM instruments i
         JOIN exchanges e ON e.id = i.exchange_id
         WHERE e.code = 'BINANCE_FUTURES' AND i.is_active = TRUE AND i.is_streaming = TRUE
         ORDER BY i.id ASC"
    )
    .select()
    .await?;

    let mut instruments = Vec::with_capacity(rows.len());
    for row in rows {
        let id: i32 = row.try_get("id")?;
        if let Some(filter) = instrument_ids
            && !filter.contains(&id)
        {
            continue;
        }
        let ticker: String = row.try_get("ticker")?;
        let onboard_date: Option<Timestamp> = row.try_get("onboard_date")?;
        instruments.push(ActiveInstrument {
            id,
            ticker,
            onboard_date,
        });
    }

    Ok(instruments)
}

pub async fn backfill_missing_1m(instrument_ids: Option<&[i32]>) -> laravel::Result<HashMap<i32, Vec<CandleBar>>> {
    let instruments = load_active_binance_instruments(instrument_ids).await?;
    if instruments.is_empty() {
        return Ok(HashMap::new());
    }

    let max_epochs = load_max_candle_epochs().await?;
    let now = laravel::now();

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(err_msg)?;

    let semaphore = Arc::new(Semaphore::new(BACKFILL_CONCURRENCY));
    let mut handles = Vec::with_capacity(instruments.len());

    for inst in instruments {
        let client = client.clone();
        let semaphore = Arc::clone(&semaphore);
        let start_ms = compute_backfill_start_ms(now.clone(), inst.onboard_date, max_epochs.get(&inst.id).copied());

        handles.push(task::spawn(async move {
            let _permit = semaphore.acquire().await.map_err(err_msg)?;

            let bars = fetch_and_upsert_instrument_klines(&client, &inst, start_ms).await?;
            Ok::<_, laravel::Error>((inst.id, bars))
        }));
    }

    let mut result = HashMap::new();
    for handle in handles {
        let (instrument_id, bars) = handle.await.map_err(err_msg)??;
        result.insert(instrument_id, bars);
    }

    Ok(result)
}

pub fn compute_backfill_start_ms(
    now: ZonedDateTime,
    onboard_date: Option<Timestamp>,
    last_candle_epoch_secs: Option<i64>,
) -> i64 {
    if let Some(max_sec) = last_candle_epoch_secs {
        return (max_sec + 60) * 1_000;
    }

    let two_years_start_ms = now.minus(2.years()).timestamp().as_second().div_euclid(60) * 60 * 1_000;

    match onboard_date {
        Some(onboard) => two_years_start_ms.max(onboard.as_millisecond()),
        None => two_years_start_ms,
    }
}

pub async fn warmup_aggregators(instruments: &[ActiveInstrument]) -> laravel::Result<HashMap<i32, MultiTfAggregator>> {
    let mut aggregators: HashMap<i32, MultiTfAggregator> = instruments
        .iter()
        .map(|inst| (inst.id, MultiTfAggregator::new()))
        .collect();

    if instruments.is_empty() {
        return Ok(aggregators);
    }

    let target_ids: Vec<i32> = instruments.iter().map(|i| i.id).collect();
    let ticker_by_id: HashMap<i32, &str> = instruments.iter().map(|i| (i.id, i.ticker.as_str())).collect();

    let rows = db::query!(
        "SELECT
            instrument_id,
            EXTRACT(EPOCH FROM time)::bigint AS epoch_secs,
            open,
            high,
            low,
            close,
            volume
         FROM candles_1m
         WHERE time >= (date_trunc('day', NOW() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC')
           AND instrument_id IN ({...target_ids})
         ORDER BY instrument_id ASC, time ASC"
    )
    .select()
    .await?;

    for row in rows {
        let instrument_id: i32 = row.try_get("instrument_id")?;
        let epoch_secs: i64 = row.try_get("epoch_secs")?;
        let open: laravel::numeric::Decimal = row.try_get("open")?;
        let high: laravel::numeric::Decimal = row.try_get("high")?;
        let low: laravel::numeric::Decimal = row.try_get("low")?;
        let close: laravel::numeric::Decimal = row.try_get("close")?;
        let volume: laravel::numeric::Decimal = row.try_get("volume")?;

        let bar = CandleBar {
            time: epoch_secs,
            open: from_db_decimal(&open)?,
            high: from_db_decimal(&high)?,
            low: from_db_decimal(&low)?,
            close: from_db_decimal(&close)?,
            volume: from_db_decimal(&volume)?,
            is_closed: true,
        };

        if let Some(agg) = aggregators.get_mut(&instrument_id) {
            agg.update(bar);
        }
    }

    let mut entries = Vec::new();
    for (instrument_id, agg) in &aggregators {
        let Some(ticker) = ticker_by_id.get(instrument_id) else {
            continue;
        };
        for tf in ChartTimeframe::ALL {
            if let Some(bar) = agg.current_bar(tf) {
                let payload = RedisCandlePayload::from_bar(ticker, tf, *bar);
                let key = format!("live:{ticker}:{}", tf.as_str());
                let json = serde_json::to_string(&payload).map_err(err_msg)?;
                entries.push((key, json));
            }
        }
    }

    if !entries.is_empty() {
        let () = redis::default_connection()?
            .pipeline(|pipe| {
                for (key, json) in &entries {
                    pipe.set_ex(key, json, REDIS_LIVE_TTL_SECS).ignore();
                }
            })
            .await?;
    }

    Ok(aggregators)
}

pub async fn run_market_stream(shutdown: Shutdown) -> laravel::Result<()> {
    backfill_missing_1m(None).await?;

    let instruments = load_active_binance_instruments(None).await?;
    if instruments.is_empty() {
        tracing::warn!("No active streaming BINANCE_FUTURES instruments found at startup.");
    }

    let shards = shard_instruments(&instruments, MAX_STREAMS_PER_SHARD);
    let mut handles = Vec::with_capacity(shards.len() + 1);

    for (shard_idx, shard) in shards.into_iter().enumerate() {
        let shard_shutdown = shutdown.clone();
        handles.push(task::spawn(async move {
            run_shard_loop(shard_idx, shard, shard_shutdown).await
        }));
    }

    let initial_symbols: HashSet<String> = instruments.iter().map(|i| i.ticker.to_ascii_uppercase()).collect();
    let ticker_shutdown = shutdown.clone();
    handles.push(task::spawn(async move {
        run_ticker_stream_loop(initial_symbols, ticker_shutdown).await
    }));

    shutdown.wait().await;

    for handle in handles {
        handle.await.map_err(err_msg)??;
    }

    Ok(())
}

async fn run_ticker_stream_loop(mut active_symbols: HashSet<String>, shutdown: Shutdown) -> laravel::Result<()> {
    let mut mark_prices: HashMap<String, MarkPriceInfo> = HashMap::new();
    let mut alert_evaluator = PriceAlertEvaluator::new().await?;
    let alert_reload_notify = Arc::new(tokio::sync::Notify::new());
    PriceAlertEvaluator::spawn_reload_listener(Arc::clone(&alert_reload_notify), shutdown.clone());
    let mut backoff_secs = 1_u64;
    let mut refresh_interval = tokio::time::interval(Duration::from_secs(ACTIVE_SYMBOL_REFRESH_SECS));
    refresh_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut alert_refresh_interval = tokio::time::interval(Duration::from_secs(60));
    alert_refresh_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    while !shutdown.is_requested() {
        match connect_async(BINANCE_TICKER_STREAM_URL).await {
            Ok((ws_stream, _)) => {
                backoff_secs = 1;
                tracing::info!(
                    active_symbols = active_symbols.len(),
                    "Connected to Binance USD-M Futures ticker & markPrice stream"
                );

                let (mut write, mut read) = ws_stream.split();
                let reconnect_deadline = tokio::time::Instant::now() + Duration::from_secs(WS_PROACTIVE_RECONNECT_SECS);
                let watchdog = tokio::time::sleep(Duration::from_secs(WS_READ_WATCHDOG_SECS));
                tokio::pin!(watchdog);

                loop {
                    task::select! {
                        _ = shutdown.wait() => {
                            let _ = write.send(Message::Close(None)).await;
                            return Ok(());
                        }
                        _ = tokio::time::sleep_until(reconnect_deadline) => {
                            tracing::info!("Proactive <24h Ticker WebSocket reconnect");
                            let _ = write.send(Message::Close(None)).await;
                            break;
                        }
                        _ = &mut watchdog => {
                            tracing::warn!("Ticker WebSocket read watchdog timeout (4m); reconnecting");
                            let _ = write.send(Message::Close(None)).await;
                            break;
                        }
                        _ = refresh_interval.tick() => {
                            match load_active_binance_instruments(None).await {
                                Ok(latest) => {
                                    active_symbols = latest
                                        .into_iter()
                                        .map(|i| i.ticker.to_ascii_uppercase())
                                        .collect();
                                }
                                Err(err) => {
                                    tracing::warn!(error = %err, "Failed refreshing active ticker symbols");
                                }
                            }
                        }
                        _ = alert_reload_notify.notified() => {
                            if let Err(err) = alert_evaluator.reload().await {
                                tracing::warn!(error = %err, "Failed reloading price alerts");
                            }
                        }
                        _ = alert_refresh_interval.tick() => {
                            if let Err(err) = alert_evaluator.reload().await {
                                tracing::warn!(error = %err, "Failed periodic price alert refresh");
                            }
                        }
                        maybe_msg = read.next() => {
                            watchdog.as_mut().reset(
                                tokio::time::Instant::now() + Duration::from_secs(WS_READ_WATCHDOG_SECS),
                            );

                            match maybe_msg {
                                Some(Ok(Message::Ping(payload))) => {
                                    if let Err(err) = write.send(Message::Pong(payload)).await {
                                        tracing::warn!(error = %err, "Failed to send Pong on ticker stream");
                                        break;
                                    }
                                }
                                Some(Ok(Message::Text(text))) => {
                                    match handle_ticker_ws_text_frame_with_snapshots(
                                        &text,
                                        &active_symbols,
                                        &mut mark_prices,
                                    )
                                    .await
                                    {
                                        Ok(snapshots) if !snapshots.is_empty() => {
                                            if let Err(err) = alert_evaluator.evaluate_snapshots(&snapshots).await {
                                                tracing::warn!(error = %err, "Failed evaluating price alerts");
                                            }
                                        }
                                        Ok(_) => {}
                                        Err(err) => {
                                            tracing::warn!(error = %err, "Failed handling WS ticker frame");
                                        }
                                    }
                                }
                                Some(Ok(Message::Close(_))) => {
                                    tracing::info!("Binance Ticker WebSocket closed by remote");
                                    break;
                                }
                                Some(Ok(_)) => {}
                                Some(Err(err)) => {
                                    tracing::warn!(error = %err, "Ticker WebSocket read error");
                                    break;
                                }
                                None => {
                                    tracing::warn!("Ticker WebSocket stream ended");
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "Ticker WebSocket connect failed");
            }
        }

        if shutdown.is_requested() {
            break;
        }

        let jitter_ms = rand::thread_rng().gen_range(0..500_u64);
        let delay = Duration::from_secs(backoff_secs) + Duration::from_millis(jitter_ms);
        backoff_secs = (backoff_secs * 2).min(60);

        task::select! {
            _ = shutdown.wait() => break,
            _ = task::sleep(delay) => {}
        }
    }

    Ok(())
}

pub async fn handle_ticker_ws_text_frame(
    text: &str,
    active_symbols: &HashSet<String>,
    mark_prices: &mut HashMap<String, MarkPriceInfo>,
) -> laravel::Result<usize> {
    let snapshots = handle_ticker_ws_text_frame_with_snapshots(text, active_symbols, mark_prices).await?;

    Ok(snapshots.len())
}

pub async fn handle_ticker_ws_text_frame_with_snapshots(
    text: &str,
    active_symbols: &HashSet<String>,
    mark_prices: &mut HashMap<String, MarkPriceInfo>,
) -> laravel::Result<Vec<TickerSnapshot>> {
    let Ok(msg) = serde_json::from_str::<WsTickerCombinedMessage>(text) else {
        return Ok(Vec::new());
    };
    let Some(items) = msg.data else {
        return Ok(Vec::new());
    };
    if items.is_empty() {
        return Ok(Vec::new());
    }

    let is_mark_price_stream = msg.stream.contains("markPrice");
    let is_ticker_stream = msg.stream.contains("ticker");
    let mut snapshots = Vec::new();
    let fallback_now = laravel::now().timestamp().as_second();

    for raw_item in items {
        let event_type = raw_item.get("e").and_then(|v| v.as_str()).unwrap_or_default();

        if is_mark_price_stream || event_type == "markPriceUpdate" {
            let Ok(item) = serde_json::from_value::<WsMarkPriceItem>(raw_item) else {
                continue;
            };
            if item.event_type != "markPriceUpdate" && !is_mark_price_stream {
                continue;
            }
            let symbol = item.symbol.trim().to_ascii_uppercase();
            if symbol.is_empty() {
                continue;
            }
            let Ok(mark_price) = Decimal::from_str(item.mark_price.trim()) else {
                continue;
            };
            let Ok(funding_rate) = Decimal::from_str(item.funding_rate.trim()) else {
                continue;
            };
            let next_funding_time = item.next_funding_time.filter(|&t| t > 0);
            mark_prices.insert(
                symbol,
                MarkPriceInfo {
                    mark_price: mark_price.normalize(),
                    funding_rate: funding_rate.normalize(),
                    next_funding_time,
                },
            );
        } else if is_ticker_stream || event_type == "24hrTicker" {
            let Ok(item) = serde_json::from_value::<WsTickerItem>(raw_item) else {
                continue;
            };
            if item.event_type != "24hrTicker" && !is_ticker_stream {
                continue;
            }
            let symbol = item.symbol.trim().to_ascii_uppercase();
            if symbol.is_empty() || !active_symbols.contains(&symbol) {
                continue;
            }
            let (
                Ok(last_price),
                Ok(price_change),
                Ok(price_change_pct),
                Ok(high_24h),
                Ok(low_24h),
                Ok(volume_24h),
                Ok(quote_volume_24h),
            ) = (
                Decimal::from_str(item.last_price.trim()),
                Decimal::from_str(item.price_change.trim()),
                Decimal::from_str(item.price_change_pct.trim()),
                Decimal::from_str(item.high_24h.trim()),
                Decimal::from_str(item.low_24h.trim()),
                Decimal::from_str(item.volume_24h.trim()),
                Decimal::from_str(item.quote_volume_24h.trim()),
            )
            else {
                continue;
            };

            let mark = mark_prices.get(&symbol);
            let snapshot = TickerSnapshot {
                symbol: symbol.clone(),
                last_price: last_price.normalize(),
                price_change: price_change.normalize(),
                price_change_pct: price_change_pct.normalize(),
                high_24h: high_24h.normalize(),
                low_24h: low_24h.normalize(),
                volume_24h: volume_24h.normalize(),
                quote_volume_24h: quote_volume_24h.normalize(),
                mark_price: mark.map(|m| m.mark_price),
                funding_rate: mark.map(|m| m.funding_rate),
                next_funding_time: mark.and_then(|m| m.next_funding_time),
                updated_at: item
                    .event_time_ms
                    .filter(|&ms| ms > 0)
                    .map(|ms| ms / 1000)
                    .unwrap_or(fallback_now),
            };
            snapshots.push(snapshot);
        }
    }

    if snapshots.is_empty() {
        return Ok(snapshots);
    }

    let mut published = Vec::with_capacity(snapshots.len());
    for snapshot in &snapshots {
        let json = serde_json::to_string(snapshot).map_err(err_msg)?;
        published.push((snapshot.symbol.clone(), json));
    }

    let () = redis::default_connection()?
        .pipeline(|pipe| {
            for (symbol, json) in &published {
                let key = format!("ticker:{symbol}");
                pipe.set_ex(&key, json, REDIS_LIVE_TTL_SECS).ignore();
                pipe.publish(&key, json).ignore();
            }
        })
        .await?;

    Ok(snapshots)
}

async fn run_shard_loop(shard_idx: usize, shard: Vec<ActiveInstrument>, shutdown: Shutdown) -> laravel::Result<()> {
    let mut aggregators = warmup_aggregators(&shard).await?;
    let instrument_by_ticker: HashMap<String, i32> =
        shard.iter().map(|i| (i.ticker.to_ascii_uppercase(), i.id)).collect();
    let shard_ids: Vec<i32> = shard.iter().map(|i| i.id).collect();
    let url = build_combined_stream_url(&shard);

    let mut backoff_secs = 1_u64;
    let mut needs_reconnect_backfill = false;

    while !shutdown.is_requested() {
        if needs_reconnect_backfill {
            match backfill_missing_1m(Some(&shard_ids)).await {
                Ok(fetched) => {
                    for (inst_id, bars) in fetched {
                        if let Some(agg) = aggregators.get_mut(&inst_id) {
                            for bar in bars {
                                agg.update(bar);
                            }
                        }
                    }
                    if let Err(err) = seed_aggregators_to_redis(&shard, &aggregators).await {
                        tracing::warn!(shard = shard_idx, error = %err, "Failed seeding Redis after reconnect backfill");
                    }
                }
                Err(err) => {
                    tracing::warn!(shard = shard_idx, error = %err, "Reconnect backfill failed");
                }
            }
        }
        needs_reconnect_backfill = true;

        match connect_async(&url).await {
            Ok((ws_stream, _)) => {
                backoff_secs = 1;
                tracing::info!(
                    shard = shard_idx,
                    streams = shard.len(),
                    "Connected to Binance USD-M Futures combined stream"
                );

                let (mut write, mut read) = ws_stream.split();
                let reconnect_deadline = tokio::time::Instant::now() + Duration::from_secs(WS_PROACTIVE_RECONNECT_SECS);
                let watchdog = tokio::time::sleep(Duration::from_secs(WS_READ_WATCHDOG_SECS));
                tokio::pin!(watchdog);

                loop {
                    task::select! {
                        _ = shutdown.wait() => {
                            let _ = write.send(Message::Close(None)).await;
                            return Ok(());
                        }
                        _ = tokio::time::sleep_until(reconnect_deadline) => {
                            tracing::info!(shard = shard_idx, "Proactive <24h WebSocket reconnect");
                            let _ = write.send(Message::Close(None)).await;
                            break;
                        }
                        _ = &mut watchdog => {
                            tracing::warn!(shard = shard_idx, "WebSocket read watchdog timeout (4m); reconnecting");
                            let _ = write.send(Message::Close(None)).await;
                            break;
                        }
                        maybe_msg = read.next() => {
                            watchdog.as_mut().reset(
                                tokio::time::Instant::now() + Duration::from_secs(WS_READ_WATCHDOG_SECS),
                            );

                            match maybe_msg {
                                Some(Ok(Message::Ping(payload))) => {
                                    if let Err(err) = write.send(Message::Pong(payload)).await {
                                        tracing::warn!(shard = shard_idx, error = %err, "Failed to send Pong");
                                        break;
                                    }
                                }
                                Some(Ok(Message::Text(text))) => {
                                    if let Err(err) = handle_ws_text_frame(
                                        &text,
                                        &instrument_by_ticker,
                                        &mut aggregators,
                                    )
                                    .await
                                    {
                                        tracing::warn!(shard = shard_idx, error = %err, "Failed handling WS kline frame");
                                    }
                                }
                                Some(Ok(Message::Close(_))) => {
                                    tracing::info!(shard = shard_idx, "Binance WebSocket closed by remote");
                                    break;
                                }
                                Some(Ok(_)) => {}
                                Some(Err(err)) => {
                                    tracing::warn!(shard = shard_idx, error = %err, "WebSocket read error");
                                    break;
                                }
                                None => {
                                    tracing::warn!(shard = shard_idx, "WebSocket stream ended");
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            Err(err) => {
                tracing::warn!(shard = shard_idx, error = %err, "WebSocket connect failed");
            }
        }

        if shutdown.is_requested() {
            break;
        }

        let jitter_ms = rand::thread_rng().gen_range(0..500_u64);
        let delay = Duration::from_secs(backoff_secs) + Duration::from_millis(jitter_ms);
        backoff_secs = (backoff_secs * 2).min(60);

        task::select! {
            _ = shutdown.wait() => break,
            _ = task::sleep(delay) => {}
        }
    }

    Ok(())
}

pub async fn handle_ws_text_frame(
    text: &str,
    instrument_by_ticker: &HashMap<String, i32>,
    aggregators: &mut HashMap<i32, MultiTfAggregator>,
) -> laravel::Result<()> {
    let Some((symbol, bar_1m)) = parse_ws_kline_event(text)? else {
        return Ok(());
    };

    let Some(&instrument_id) = instrument_by_ticker.get(&symbol) else {
        return Ok(());
    };

    let Some(agg) = aggregators.get_mut(&instrument_id) else {
        return Ok(());
    };

    let updates = agg.update(bar_1m);
    if !updates.is_empty() {
        let mut items = Vec::with_capacity(updates.len());
        for (tf, bar) in updates {
            let tf_str = tf.as_str();
            let key = format!("live:{symbol}:{tf_str}");
            let channel = format!("candle:{symbol}:{tf_str}");
            let payload = RedisCandlePayload::from_bar(&symbol, tf, bar);
            let json = serde_json::to_string(&payload).map_err(err_msg)?;
            items.push((key, channel, json));
        }

        let () = redis::default_connection()?
            .pipeline(|pipe| {
                for (key, channel, json) in &items {
                    pipe.set_ex(key, json, REDIS_LIVE_TTL_SECS).ignore();
                    pipe.publish(channel, json).ignore();
                }
            })
            .await?;
    }

    if bar_1m.is_closed {
        upsert_candles_1m(instrument_id, &[bar_1m]).await?;
    }

    Ok(())
}

async fn seed_aggregators_to_redis(
    instruments: &[ActiveInstrument],
    aggregators: &HashMap<i32, MultiTfAggregator>,
) -> laravel::Result<()> {
    let mut entries = Vec::new();
    for inst in instruments {
        let Some(agg) = aggregators.get(&inst.id) else {
            continue;
        };
        for tf in ChartTimeframe::ALL {
            if let Some(bar) = agg.current_bar(tf) {
                let payload = RedisCandlePayload::from_bar(&inst.ticker, tf, *bar);
                let key = format!("live:{}:{}", inst.ticker, tf.as_str());
                let json = serde_json::to_string(&payload).map_err(err_msg)?;
                entries.push((key, json));
            }
        }
    }

    if !entries.is_empty() {
        let () = redis::default_connection()?
            .pipeline(|pipe| {
                for (key, json) in &entries {
                    pipe.set_ex(key, json, REDIS_LIVE_TTL_SECS).ignore();
                }
            })
            .await?;
    }

    Ok(())
}

async fn load_max_candle_epochs() -> laravel::Result<HashMap<i32, i64>> {
    let rows = db::query!(
        "SELECT instrument_id, EXTRACT(EPOCH FROM MAX(time))::bigint AS max_epoch
         FROM candles_1m
         GROUP BY instrument_id"
    )
    .select()
    .await?;

    let mut map = HashMap::with_capacity(rows.len());
    for row in rows {
        let instrument_id: i32 = row.try_get("instrument_id")?;
        let max_epoch: Option<i64> = row.try_get("max_epoch")?;
        if let Some(epoch) = max_epoch {
            map.insert(instrument_id, epoch);
        }
    }

    Ok(map)
}

async fn fetch_and_upsert_instrument_klines(
    client: &reqwest::Client,
    inst: &ActiveInstrument,
    mut start_ms: i64,
) -> laravel::Result<Vec<CandleBar>> {
    let mut all_closed = Vec::new();

    loop {
        let now_ms = laravel::now().timestamp().as_millisecond();
        if start_ms >= now_ms {
            break;
        }

        let raw_rows = fetch_klines_page(client, &inst.ticker, start_ms, None).await?;
        if raw_rows.is_empty() {
            break;
        }

        let raw_len = raw_rows.len();
        let parsed = parse_rest_klines(&raw_rows, now_ms)?;
        if parsed.is_empty() {
            break;
        }

        let last_open_ms = parsed.last().map(|k| k.open_time_ms).unwrap_or(start_ms);
        for item in parsed {
            all_closed.push(item.bar);
        }

        if raw_len < KLINES_PAGE_LIMIT {
            break;
        }

        start_ms = last_open_ms + 60_000;
    }

    if !all_closed.is_empty() {
        upsert_candles_1m(inst.id, &all_closed).await?;
    }

    Ok(all_closed)
}

pub async fn fetch_klines_page(
    client: &reqwest::Client,
    ticker: &str,
    start_ms: i64,
    end_ms: Option<i64>,
) -> laravel::Result<Vec<Vec<serde_json::Value>>> {
    let mut attempt = 0_u32;

    let mut params = vec![
        ("symbol", ticker.to_string()),
        ("interval", "1m".to_string()),
        ("startTime", start_ms.to_string()),
    ];
    if let Some(end) = end_ms {
        params.push(("endTime", end.to_string()));
    }
    params.push(("limit", KLINES_PAGE_LIMIT.to_string()));

    loop {
        let resp = client
            .get(BINANCE_FAPI_KLINES_URL)
            .query(&params)
            .send()
            .await
            .map_err(err_msg)?;

        if let Some(weight_val) = resp
            .headers()
            .get("x-mbx-used-weight-1m")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u32>().ok())
            && weight_val >= RATE_LIMIT_WEIGHT_THRESHOLD
        {
            tracing::warn!(
                ticker,
                weight = weight_val,
                "Binance REST 1m weight near limit; pausing 60s"
            );
            task::sleep(Duration::from_secs(60)).await;
        }

        let status = resp.status();
        if status == StatusCode::TOO_MANY_REQUESTS || status.as_u16() == 418 {
            attempt += 1;
            if attempt > 5 {
                return Err(laravel::Error::msg(format!(
                    "Binance REST rate limited ({status}) for {ticker} after {attempt} retries"
                )));
            }

            let retry_after_secs = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or_else(|| (1_u64 << attempt).min(60));

            tracing::warn!(
                ticker,
                status = %status,
                retry_after_secs,
                "Binance REST 429/418; backing off"
            );
            task::sleep(Duration::from_secs(retry_after_secs)).await;
            continue;
        }

        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(laravel::Error::msg(format!(
                "Binance klines error {status} for {ticker}: {body}"
            )));
        }

        let rows: Vec<Vec<serde_json::Value>> = resp.json().await.map_err(err_msg)?;
        return Ok(rows);
    }
}

fn build_candle_rows(instrument_id: i32, bars: &[CandleBar]) -> laravel::Result<Vec<laravel::db::Values>> {
    let mut rows = Vec::with_capacity(bars.len());
    for bar in bars {
        let time = Timestamp::from_second(bar.time).map_err(err_msg)?;
        rows.push(values! {
            time: time,
            instrument_id: instrument_id,
            open: to_db_decimal(bar.open)?,
            high: to_db_decimal(bar.high)?,
            low: to_db_decimal(bar.low)?,
            close: to_db_decimal(bar.close)?,
            volume: to_db_decimal(bar.volume)?,
        });
    }
    Ok(rows)
}

pub async fn upsert_candles_1m(instrument_id: i32, bars: &[CandleBar]) -> laravel::Result<()> {
    for chunk in bars.chunks(UPSERT_CHUNK_SIZE) {
        let rows = build_candle_rows(instrument_id, chunk)?;

        db::table("candles_1m")
            .upsert(
                rows,
                ["instrument_id", "time"],
                ["open", "high", "low", "close", "volume"],
            )
            .await?;
    }

    Ok(())
}

pub async fn insert_candles_1m_ignore(instrument_id: i32, bars: &[CandleBar]) -> laravel::Result<u64> {
    let mut inserted = 0_u64;
    for chunk in bars.chunks(UPSERT_CHUNK_SIZE) {
        let rows = build_candle_rows(instrument_id, chunk)?;
        inserted += db::table("candles_1m").insert_or_ignore(rows).await?;
    }

    Ok(inserted)
}

pub fn parse_rest_klines(raw: &[Vec<serde_json::Value>], now_ms: i64) -> laravel::Result<Vec<ParsedRestKline>> {
    let mut parsed = Vec::with_capacity(raw.len());

    for entry in raw {
        if entry.len() < 7 {
            continue;
        }

        let open_time_ms = entry[0]
            .as_i64()
            .ok_or_else(|| laravel::Error::msg("invalid kline open_time_ms"))?;
        let close_time_ms = entry[6]
            .as_i64()
            .ok_or_else(|| laravel::Error::msg("invalid kline close_time_ms"))?;

        if close_time_ms >= now_ms {
            continue;
        }

        let bar = CandleBar {
            time: open_time_ms.div_euclid(1_000),
            open: parse_json_decimal(&entry[1], "open")?,
            high: parse_json_decimal(&entry[2], "high")?,
            low: parse_json_decimal(&entry[3], "low")?,
            close: parse_json_decimal(&entry[4], "close")?,
            volume: parse_json_decimal(&entry[5], "volume")?,
            is_closed: true,
        };

        parsed.push(ParsedRestKline {
            open_time_ms,
            close_time_ms,
            bar,
        });
    }

    Ok(parsed)
}

pub fn parse_ws_kline_event(text: &str) -> laravel::Result<Option<(String, CandleBar)>> {
    let msg: WsCombinedStreamMessage = serde_json::from_str(text).map_err(err_msg)?;
    let Some(envelope) = msg.data else {
        return Ok(None);
    };
    if !envelope.event_type.is_empty() && envelope.event_type != "kline" {
        return Ok(None);
    }
    let Some(kline) = envelope.kline else {
        return Ok(None);
    };

    let symbol = if kline.symbol.is_empty() {
        envelope.symbol
    } else {
        kline.symbol
    }
    .to_ascii_uppercase();

    let bar = CandleBar {
        time: kline.start_time_ms.div_euclid(1_000),
        open: Decimal::from_str(&kline.open).map_err(err_msg)?,
        high: Decimal::from_str(&kline.high).map_err(err_msg)?,
        low: Decimal::from_str(&kline.low).map_err(err_msg)?,
        close: Decimal::from_str(&kline.close).map_err(err_msg)?,
        volume: Decimal::from_str(&kline.volume).map_err(err_msg)?,
        is_closed: kline.is_closed,
    };

    Ok(Some((symbol, bar)))
}

pub fn shard_instruments(instruments: &[ActiveInstrument], max_per_shard: usize) -> Vec<Vec<ActiveInstrument>> {
    let size = max_per_shard.max(1);
    instruments.chunks(size).map(|c| c.to_vec()).collect()
}

pub fn build_combined_stream_url(instruments: &[ActiveInstrument]) -> String {
    let streams: Vec<String> = instruments
        .iter()
        .map(|i| format!("{}@kline_1m", i.ticker.to_ascii_lowercase()))
        .collect();
    format!("{BINANCE_FSTREAM_BASE_URL}{}", streams.join("/"))
}

fn err_msg(err: impl std::error::Error) -> laravel::Error {
    let mut parts = vec![err.to_string()];
    let mut current = err.source();
    while let Some(source) = current {
        parts.push(source.to_string());
        current = source.source();
    }
    laravel::Error::msg(parts.join(": "))
}

fn parse_json_decimal(value: &serde_json::Value, field: &str) -> laravel::Result<Decimal> {
    let raw = value
        .as_str()
        .ok_or_else(|| laravel::Error::msg(format!("kline {field} must be a decimal string")))?;
    Decimal::from_str(raw).map_err(err_msg)
}

fn to_db_decimal(val: Decimal) -> laravel::Result<laravel::numeric::Decimal> {
    val.to_string().parse::<laravel::numeric::Decimal>().map_err(err_msg)
}

fn from_db_decimal(val: &laravel::numeric::Decimal) -> laravel::Result<Decimal> {
    let parsed = Decimal::from_str(&val.to_string()).map_err(err_msg)?;
    Ok(parsed.normalize())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn rest_kline_parsing_filters_unclosed_bars_and_preserves_precision() {
        let now_ms = 1_700_000_120_000_i64;
        let raw = vec![
            vec![
                json!(1_700_000_040_000_i64),
                json!("42123.45000000"),
                json!("42150.00000000"),
                json!("42100.10000000"),
                json!("42140.25000000"),
                json!("15.12340000"),
                json!(1_700_000_099_999_i64),
            ],
            vec![
                json!(1_700_000_100_000_i64),
                json!("42140.25000000"),
                json!("42160.00000000"),
                json!("42130.00000000"),
                json!("42155.00000000"),
                json!("3.50000000"),
                json!(1_700_000_159_999_i64), // >= now_ms -> open bar, excluded
            ],
        ];

        let parsed = parse_rest_klines(&raw, now_ms).expect("parse klines");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].bar.time, 1_700_000_040);
        assert_eq!(parsed[0].bar.open.to_string(), "42123.45000000");
        assert_eq!(parsed[0].bar.volume.to_string(), "15.12340000");
        assert!(parsed[0].bar.is_closed);
    }

    #[test]
    fn ws_combined_event_parsing() {
        let raw = r#"{
            "stream": "btcusdt@kline_1m",
            "data": {
                "e": "kline",
                "E": 1700000105123,
                "s": "BTCUSDT",
                "k": {
                    "t": 1700000100000,
                    "T": 1700000159999,
                    "s": "BTCUSDT",
                    "i": "1m",
                    "o": "42140.25",
                    "c": "42155.80",
                    "h": "42160.00",
                    "l": "42130.00",
                    "v": "8.4321",
                    "x": false
                }
            }
        }"#;

        let (symbol, bar) = parse_ws_kline_event(raw).expect("parse ws").expect("some event");
        assert_eq!(symbol, "BTCUSDT");
        assert_eq!(bar.time, 1_700_000_100);
        assert_eq!(bar.open.to_string(), "42140.25");
        assert_eq!(bar.close.to_string(), "42155.80");
        assert_eq!(bar.volume.to_string(), "8.4321");
        assert!(!bar.is_closed);
    }

    #[test]
    fn stream_sharding_splits_above_1024() {
        let instruments: Vec<ActiveInstrument> = (1..=1030)
            .map(|id| ActiveInstrument {
                id,
                ticker: format!("SYM{id}USDT"),
                onboard_date: None,
            })
            .collect();

        let shards = shard_instruments(&instruments, MAX_STREAMS_PER_SHARD);
        assert_eq!(shards.len(), 2);
        assert_eq!(shards[0].len(), 1024);
        assert_eq!(shards[1].len(), 6);

        let url = build_combined_stream_url(&shards[1][..2]);
        assert_eq!(
            url,
            "wss://fstream.binance.com/market/stream?streams=sym1025usdt@kline_1m/sym1026usdt@kline_1m"
        );
    }

    fn test_now() -> ZonedDateTime {
        "2026-12-05T00:00:00Z[UTC]"
            .parse::<ZonedDateTime>()
            .expect("valid timestamp")
    }

    #[test]
    fn backfill_starts_at_two_years_when_onboard_date_is_older() {
        let now = test_now();
        let onboard = Timestamp::from_millisecond(1_600_000_000_000).expect("onboard timestamp");
        let two_years_start_ms = now.minus(2.years()).timestamp().as_second().div_euclid(60) * 60 * 1_000;

        assert_eq!(compute_backfill_start_ms(now, Some(onboard), None), two_years_start_ms);
    }

    #[test]
    fn backfill_starts_at_onboard_date_when_newer_than_two_years() {
        let now = test_now();
        let onboard = now.minus(30.days()).timestamp();

        assert_eq!(
            compute_backfill_start_ms(now, Some(onboard), None),
            onboard.as_millisecond()
        );
    }

    #[test]
    fn backfill_starts_at_two_years_when_onboard_date_is_missing() {
        let now = test_now();
        let two_years_start_ms = now.minus(2.years()).timestamp().as_second().div_euclid(60) * 60 * 1_000;

        assert_eq!(compute_backfill_start_ms(now, None, None), two_years_start_ms);
    }

    #[test]
    fn backfill_resumes_after_last_candle_regardless_of_onboard_date() {
        let now = test_now();
        let onboard = now.minus(30.days()).timestamp();

        assert_eq!(
            compute_backfill_start_ms(now.clone(), Some(onboard), Some(1_700_000_040)),
            1_700_000_100_000
        );
        assert_eq!(
            compute_backfill_start_ms(now, None, Some(1_700_000_040)),
            1_700_000_100_000
        );
    }

    #[test]
    fn redis_payload_json_shape_uses_string_decimals() {
        let bar = CandleBar {
            time: 1_700_000_100,
            open: Decimal::from_str("42140.25").unwrap(),
            high: Decimal::from_str("42160.00").unwrap(),
            low: Decimal::from_str("42130.00").unwrap(),
            close: Decimal::from_str("42155.80").unwrap(),
            volume: Decimal::from_str("8.4321").unwrap(),
            is_closed: true,
        };

        let payload = RedisCandlePayload::from_bar("BTCUSDT", ChartTimeframe::M15, bar);
        let val: serde_json::Value = serde_json::from_str(&serde_json::to_string(&payload).unwrap()).unwrap();

        assert_eq!(val["symbol"], "BTCUSDT");
        assert_eq!(val["tf"], "15m");
        assert_eq!(val["time"], 1_700_000_100);
        assert_eq!(val["open"], "42140.25");
        assert_eq!(val["high"], "42160.00");
        assert_eq!(val["low"], "42130.00");
        assert_eq!(val["close"], "42155.80");
        assert_eq!(val["volume"], "8.4321");
        assert_eq!(val["is_closed"], true);
    }
}
