use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::str::FromStr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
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
use tokio::sync::{Semaphore, mpsc};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

use crate::config::services::Binance as BinanceServiceConfig;
use crate::services::kline_aggregator::{CandleBar, ChartTimeframe, MultiTfAggregator};
use crate::services::price_alert_evaluator::PriceAlertEvaluator;
use crate::services::redis_ns;

const BINANCE_FAPI_KLINES_URL: &str = "https://fapi.binance.com/fapi/v1/klines";
const BINANCE_FSTREAM_BASE_URL: &str = "wss://fstream.binance.com/market/stream?streams=";
const MAX_STREAMS_PER_SHARD: usize = 1024;
pub const KLINES_PAGE_LIMIT: usize = 1500;
const UPSERT_CHUNK_SIZE: usize = 500;
const BACKFILL_CONCURRENCY: usize = 10;
pub const RATE_LIMIT_WEIGHT_THRESHOLD: u32 = 1800;
const REDIS_LIVE_TTL_SECS: u64 = 300;
const WS_READ_WATCHDOG_SECS: u64 = 240;
const WS_PROACTIVE_RECONNECT_SECS: u64 = 82_800;
const BINANCE_TICKER_STREAM_URL: &str = "wss://fstream.binance.com/market/stream?streams=!ticker@arr/!markPrice@arr@1s";
const ACTIVE_SYMBOL_REFRESH_SECS: u64 = 30;
pub const STREAM_SUBSCRIBE_CHANNEL: &str = "market:stream:subscribe";
pub const MARK_PRICE_HEARTBEAT_KEY: &str = "stream:mark_price:last";
const MAX_SUBSCRIBE_BATCH_SIZE: usize = 50;
const SUBSCRIBE_FRAME_INTERVAL: Duration = Duration::from_millis(250);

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WsSubscribeRequest {
    pub method: &'static str,
    pub params: Vec<String>,
    pub id: u64,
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

pub async fn notify_stream_subscribe(instrument_id: i32) -> laravel::Result<()> {
    let _: usize = redis::default_connection()?
        .publish(&redis_ns::channel(STREAM_SUBSCRIBE_CHANNEL), instrument_id.to_string())
        .await?;
    Ok(())
}

pub async fn backfill_missing_1m(instrument_ids: Option<&[i32]>) -> laravel::Result<HashMap<i32, Vec<CandleBar>>> {
    backfill_1m_with_mode(instrument_ids, false).await
}

pub async fn backfill_recent_1m(instrument_ids: Option<&[i32]>) -> laravel::Result<HashMap<i32, Vec<CandleBar>>> {
    backfill_1m_with_mode(instrument_ids, true).await
}

async fn backfill_1m_with_mode(
    instrument_ids: Option<&[i32]>,
    recent_only: bool,
) -> laravel::Result<HashMap<i32, Vec<CandleBar>>> {
    let instruments = load_active_binance_instruments(instrument_ids).await?;
    if instruments.is_empty() {
        return Ok(HashMap::new());
    }

    let max_epochs = load_max_candle_epochs().await?;
    let now = laravel::now();
    let client = build_http_client()?;

    let semaphore = Arc::new(Semaphore::new(BACKFILL_CONCURRENCY));
    let mut handles = Vec::with_capacity(instruments.len());

    for inst in instruments {
        let client = client.clone();
        let semaphore = Arc::clone(&semaphore);
        let last_epoch = max_epochs.get(&inst.id).copied();
        let start_ms = if recent_only {
            compute_recent_backfill_start_ms(now.clone(), inst.onboard_date, last_epoch)
        } else {
            compute_backfill_start_ms(now.clone(), inst.onboard_date, last_epoch)
        };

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

pub fn compute_recent_backfill_start_ms(
    now: ZonedDateTime,
    onboard_date: Option<Timestamp>,
    last_candle_epoch_secs: Option<i64>,
) -> i64 {
    let day_ago_ms = now.minus(24.hours()).timestamp().as_second().div_euclid(60) * 60 * 1_000;
    let floor_ms = match onboard_date {
        Some(onboard) => day_ago_ms.max(onboard.as_millisecond()),
        None => day_ago_ms,
    };

    match last_candle_epoch_secs {
        Some(max_sec) => ((max_sec + 60) * 1_000).max(floor_ms),
        None => floor_ms,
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
                let key = redis_ns::key(&format!("live:{ticker}:{}", tf.as_str()));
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
    let instruments = load_active_binance_instruments(None).await?;
    if instruments.is_empty() {
        tracing::warn!("No active streaming BINANCE_FUTURES instruments found at startup.");
    }

    let assigned_ids = Arc::new(StdMutex::new(
        instruments.iter().map(|i| i.id).collect::<HashSet<i32>>(),
    ));
    let mut shards = shard_instruments(&instruments, MAX_STREAMS_PER_SHARD);
    if shards.is_empty() {
        shards.push(Vec::new());
    }

    let mut next_shard_idx = shards.len();
    let tail_shard_idx = Arc::new(AtomicUsize::new(shards.len().saturating_sub(1)));
    let (overflow_tx, mut overflow_rx) = mpsc::unbounded_channel::<Vec<ActiveInstrument>>();
    let mut handles = Vec::with_capacity(shards.len() + 2);

    for (shard_idx, shard) in shards.into_iter().enumerate() {
        let shard_shutdown = shutdown.clone();
        let shard_assigned = Arc::clone(&assigned_ids);
        let shard_tail = Arc::clone(&tail_shard_idx);
        let shard_overflow = overflow_tx.clone();
        handles.push(task::spawn(async move {
            run_shard_loop(
                shard_idx,
                shard,
                shard_assigned,
                shard_tail,
                shard_overflow,
                shard_shutdown,
            )
            .await
        }));
    }

    let initial_symbols: HashSet<String> = instruments.iter().map(|i| i.ticker.to_ascii_uppercase()).collect();
    let ticker_shutdown = shutdown.clone();
    handles.push(task::spawn(async move {
        run_ticker_stream_loop(initial_symbols, ticker_shutdown).await
    }));

    let backfill_shutdown = shutdown.clone();
    handles.push(task::spawn(async move {
        task::select! {
            _ = backfill_shutdown.wait() => Ok(()),
            res = run_startup_micro_backfill() => res,
        }
    }));

    loop {
        task::select! {
            _ = shutdown.wait() => break,
            maybe_overflow = overflow_rx.recv() => {
                let Some(overflow) = maybe_overflow else { break; };
                let overflow_chunks = shard_instruments(&overflow, MAX_STREAMS_PER_SHARD);
                if overflow_chunks.is_empty() {
                    continue;
                }
                let final_tail_idx = next_shard_idx + overflow_chunks.len() - 1;
                tail_shard_idx.store(final_tail_idx, Ordering::Release);

                for chunk in overflow_chunks {
                    let shard_idx = next_shard_idx;
                    next_shard_idx += 1;
                    let shard_shutdown = shutdown.clone();
                    let shard_assigned = Arc::clone(&assigned_ids);
                    let shard_tail = Arc::clone(&tail_shard_idx);
                    let shard_overflow = overflow_tx.clone();
                    handles.push(task::spawn(async move {
                        run_shard_loop(
                            shard_idx,
                            chunk,
                            shard_assigned,
                            shard_tail,
                            shard_overflow,
                            shard_shutdown,
                        )
                        .await
                    }));
                }
            }
        }
    }

    drop(overflow_tx);
    for handle in handles {
        handle.await.map_err(err_msg)??;
    }

    Ok(())
}

async fn run_startup_micro_backfill() -> laravel::Result<()> {
    match backfill_recent_1m(None).await {
        Ok(fetched) => {
            let updated_ids: Vec<i32> = fetched
                .into_iter()
                .filter_map(|(id, bars)| (!bars.is_empty()).then_some(id))
                .collect();
            if updated_ids.is_empty() {
                return Ok(());
            }

            let updated_instruments = load_active_binance_instruments(Some(&updated_ids)).await?;
            if updated_instruments.is_empty() {
                return Ok(());
            }

            let mut aggregators = warmup_aggregators(&updated_instruments).await?;
            for inst in &updated_instruments {
                overlay_live_redis_bar(inst, &mut aggregators).await;
            }
            seed_aggregators_to_redis(&updated_instruments, &aggregators).await?;
        }
        Err(err) => {
            tracing::warn!(error = %err, "Non-blocking startup 24h micro-backfill failed");
        }
    }

    Ok(())
}

async fn overlay_live_redis_bar(inst: &ActiveInstrument, aggregators: &mut HashMap<i32, MultiTfAggregator>) {
    let key = redis_ns::key(&format!("live:{}:1m", inst.ticker));
    let Ok(Some(payload)) = redis::get(&key).await else {
        return;
    };
    let Ok(live) = serde_json::from_str::<RedisCandlePayload>(&payload) else {
        return;
    };
    let live_bar = CandleBar {
        time: live.time,
        open: live.open,
        high: live.high,
        low: live.low,
        close: live.close,
        volume: live.volume,
        is_closed: live.is_closed,
    };

    if let Some(agg) = aggregators.get_mut(&inst.id) {
        let warmed_time = agg.current_bar(ChartTimeframe::M1).map(|b| b.time).unwrap_or(i64::MIN);
        if live_bar.time > warmed_time || (!live_bar.is_closed && live_bar.time == warmed_time) {
            agg.update(live_bar);
        }
    }
}

pub async fn write_mark_price_heartbeat() -> laravel::Result<()> {
    let now_secs = laravel::now().timestamp().as_second().to_string();
    redis::set_ex(redis_ns::key(MARK_PRICE_HEARTBEAT_KEY), now_secs, 2.minutes()).await
}

pub async fn clear_mark_price_heartbeat() -> laravel::Result<()> {
    let _ = redis::del(redis_ns::key(MARK_PRICE_HEARTBEAT_KEY)).await;
    Ok(())
}

async fn run_ticker_stream_loop(mut active_symbols: HashSet<String>, shutdown: Shutdown) -> laravel::Result<()> {
    let mut mark_prices: HashMap<String, MarkPriceInfo> = HashMap::new();
    let mut alert_evaluator = PriceAlertEvaluator::new().await?;
    let alert_reload_notify = Arc::new(tokio::sync::Notify::new());
    PriceAlertEvaluator::spawn_reload_listener(Arc::clone(&alert_reload_notify), shutdown.clone());
    let (subscribe_tx, mut subscribe_rx) = mpsc::unbounded_channel::<i32>();
    spawn_stream_subscribe_listener(subscribe_tx, shutdown.clone());
    let mut backoff_secs = 1_u64;
    let mut last_heartbeat_at: Option<i64> = None;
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
                            let _ = clear_mark_price_heartbeat().await;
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
                        Some(instrument_id) = subscribe_rx.recv() => {
                            match load_active_binance_instruments(Some(&[instrument_id])).await {
                                Ok(loaded) => {
                                    for inst in loaded {
                                        active_symbols.insert(inst.ticker.to_ascii_uppercase());
                                    }
                                }
                                Err(err) => {
                                    tracing::warn!(instrument_id, error = %err, "Failed loading dynamically subscribed ticker symbol");
                                }
                            }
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
                                    match handle_ticker_ws_text_frame_inner(
                                        &text,
                                        &active_symbols,
                                        &mut mark_prices,
                                    )
                                    .await
                                    {
                                        Ok((snapshots, saw_stream_activity)) => {
                                            if saw_stream_activity {
                                                let now_secs = laravel::now().timestamp().as_second();
                                                if last_heartbeat_at.is_none_or(|prev| now_secs > prev) {
                                                    if let Err(err) = write_mark_price_heartbeat().await {
                                                        tracing::warn!(error = %err, "Failed writing mark-price stream heartbeat");
                                                    } else {
                                                        last_heartbeat_at = Some(now_secs);
                                                    }
                                                }
                                            }
                                            if !snapshots.is_empty()
                                                && let Err(err) = alert_evaluator.evaluate_snapshots(&snapshots).await
                                            {
                                                tracing::warn!(error = %err, "Failed evaluating price alerts");
                                            }
                                        }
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

    let _ = clear_mark_price_heartbeat().await;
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
    let (snapshots, _) = handle_ticker_ws_text_frame_inner(text, active_symbols, mark_prices).await?;
    Ok(snapshots)
}

async fn handle_ticker_ws_text_frame_inner(
    text: &str,
    active_symbols: &HashSet<String>,
    mark_prices: &mut HashMap<String, MarkPriceInfo>,
) -> laravel::Result<(Vec<TickerSnapshot>, bool)> {
    let Ok(msg) = serde_json::from_str::<WsTickerCombinedMessage>(text) else {
        return Ok((Vec::new(), false));
    };
    let Some(items) = msg.data else {
        return Ok((Vec::new(), false));
    };
    if items.is_empty() {
        return Ok((Vec::new(), false));
    }

    let is_mark_price_stream = msg.stream.contains("markPrice");
    let is_ticker_stream = msg.stream.contains("ticker");
    let mut snapshots = Vec::new();
    let mut saw_mark_price_update = false;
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
            saw_mark_price_update = true;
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

    let saw_activity = saw_mark_price_update || !snapshots.is_empty();
    if snapshots.is_empty() {
        return Ok((snapshots, saw_activity));
    }

    let mut published = Vec::with_capacity(snapshots.len());
    for snapshot in &snapshots {
        let json = serde_json::to_string(snapshot).map_err(err_msg)?;
        published.push((snapshot.symbol.clone(), json));
    }

    let () = redis::default_connection()?
        .pipeline(|pipe| {
            for (symbol, json) in &published {
                let raw = format!("ticker:{symbol}");
                let key = redis_ns::key(&raw);
                let channel = redis_ns::channel(&raw);
                pipe.set_ex(&key, json, REDIS_LIVE_TTL_SECS).ignore();
                pipe.publish(&channel, json).ignore();
            }
        })
        .await?;

    Ok((snapshots, saw_activity))
}

struct ShardAdmitCtx<'a> {
    shard: &'a mut Vec<ActiveInstrument>,
    shard_ids: &'a mut Vec<i32>,
    instrument_by_ticker: &'a mut HashMap<String, i32>,
    aggregators: &'a mut HashMap<i32, MultiTfAggregator>,
    assigned_ids: &'a StdMutex<HashSet<i32>>,
    overflow_tx: &'a mpsc::UnboundedSender<Vec<ActiveInstrument>>,
    backfill_done_tx: &'a mpsc::UnboundedSender<(ActiveInstrument, Vec<CandleBar>)>,
    pending_subscribe_tickers: &'a mut VecDeque<String>,
    queued_subscribe_tickers: &'a mut HashSet<String>,
    http_client: &'a reqwest::Client,
}

async fn admit_new_instruments(candidates: Vec<ActiveInstrument>, queue_ws_subscribe: bool, ctx: ShardAdmitCtx<'_>) {
    if candidates.is_empty() {
        return;
    }

    let mut accepted = Vec::new();
    let mut overflow = Vec::new();
    {
        let mut assigned = ctx.assigned_ids.lock().unwrap_or_else(|e| e.into_inner());
        let remaining_capacity = MAX_STREAMS_PER_SHARD.saturating_sub(ctx.shard.len());

        for inst in candidates {
            if !assigned.insert(inst.id) {
                continue;
            }
            if accepted.len() < remaining_capacity {
                accepted.push(inst);
            } else {
                overflow.push(inst);
            }
        }
    }

    if !overflow.is_empty() {
        let _ = ctx.overflow_tx.send(overflow);
    }

    if accepted.is_empty() {
        return;
    }

    if let Ok(warmed) = warmup_aggregators(&accepted).await {
        for (inst_id, agg) in warmed {
            ctx.aggregators.insert(inst_id, agg);
        }
    }

    let max_epochs = load_max_candle_epochs().await.unwrap_or_default();
    let now = laravel::now();

    for inst in accepted {
        ctx.instrument_by_ticker
            .insert(inst.ticker.to_ascii_uppercase(), inst.id);
        ctx.shard_ids.push(inst.id);
        ctx.aggregators.entry(inst.id).or_default();

        if queue_ws_subscribe {
            let upper = inst.ticker.to_ascii_uppercase();
            if ctx.queued_subscribe_tickers.insert(upper.clone()) {
                ctx.pending_subscribe_tickers.push_back(upper);
            }
        }

        let client = ctx.http_client.clone();
        let done_tx = ctx.backfill_done_tx.clone();
        let start_ms =
            compute_recent_backfill_start_ms(now.clone(), inst.onboard_date, max_epochs.get(&inst.id).copied());
        let bg_inst = inst.clone();
        ctx.shard.push(inst);

        task::spawn(async move {
            match fetch_and_upsert_instrument_klines(&client, &bg_inst, start_ms).await {
                Ok(bars) => {
                    let _ = done_tx.send((bg_inst, bars));
                }
                Err(err) => {
                    tracing::warn!(ticker = %bg_inst.ticker, error = %err, "Dynamic instrument micro-backfill failed");
                }
            }
        });
    }
}

async fn refresh_instrument_after_backfill(inst: &ActiveInstrument, aggregators: &mut HashMap<i32, MultiTfAggregator>) {
    match warmup_aggregators(std::slice::from_ref(inst)).await {
        Ok(mut warmed) => {
            if let Some(mut fresh_agg) = warmed.remove(&inst.id) {
                if let Some(existing_agg) = aggregators.get(&inst.id)
                    && let Some(live_1m) = existing_agg.current_bar(ChartTimeframe::M1).copied()
                {
                    let warmed_1m_time = fresh_agg
                        .current_bar(ChartTimeframe::M1)
                        .map(|b| b.time)
                        .unwrap_or(i64::MIN);
                    if live_1m.time > warmed_1m_time || (!live_1m.is_closed && live_1m.time == warmed_1m_time) {
                        fresh_agg.update(live_1m);
                    }
                }
                aggregators.insert(inst.id, fresh_agg);
                if let Err(err) = seed_aggregators_to_redis(std::slice::from_ref(inst), aggregators).await {
                    tracing::warn!(ticker = %inst.ticker, error = %err, "Failed seeding Redis after dynamic backfill");
                }
            }
        }
        Err(err) => {
            tracing::warn!(ticker = %inst.ticker, error = %err, "Failed warming up aggregator after dynamic backfill");
        }
    }
}

fn spawn_stream_subscribe_listener(tx: mpsc::UnboundedSender<i32>, shutdown: Shutdown) {
    task::spawn(async move {
        let mut backoff_secs = 1_u64;

        while !shutdown.is_requested() {
            let subscription = match redis::default_connection() {
                Ok(connection) => match connection.subscribe(redis_ns::channel(STREAM_SUBSCRIBE_CHANNEL)).await {
                    Ok(subscription) => {
                        backoff_secs = 1;
                        Some(subscription)
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "Failed subscribing to market stream subscribe channel");
                        None
                    }
                },
                Err(err) => {
                    tracing::warn!(error = %err, "Failed opening Redis connection for stream subscribe listener");
                    None
                }
            };

            let Some(mut subscription) = subscription else {
                task::select! {
                    _ = shutdown.wait() => return,
                    _ = task::sleep(Duration::from_secs(backoff_secs)) => {}
                }
                backoff_secs = (backoff_secs * 2).min(60);
                continue;
            };

            loop {
                task::select! {
                    _ = shutdown.wait() => return,
                    message = subscription.next() => match message {
                        Some(msg) => {
                            if let Ok(id) = msg.text().trim().parse::<i32>()
                                && tx.send(id).is_err()
                            {
                                return;
                            }
                        }
                        None => break,
                    },
                }
            }

            if shutdown.is_requested() {
                return;
            }

            tracing::warn!("Market stream subscribe listener ended; reconnecting");
            task::select! {
                _ = shutdown.wait() => return,
                _ = task::sleep(Duration::from_secs(backoff_secs)) => {}
            }
            backoff_secs = (backoff_secs * 2).min(60);
        }
    });
}

async fn run_shard_loop(
    shard_idx: usize,
    mut shard: Vec<ActiveInstrument>,
    assigned_ids: Arc<StdMutex<HashSet<i32>>>,
    tail_shard_idx: Arc<AtomicUsize>,
    overflow_tx: mpsc::UnboundedSender<Vec<ActiveInstrument>>,
    shutdown: Shutdown,
) -> laravel::Result<()> {
    let mut aggregators = warmup_aggregators(&shard).await?;
    let mut instrument_by_ticker: HashMap<String, i32> =
        shard.iter().map(|i| (i.ticker.to_ascii_uppercase(), i.id)).collect();
    let mut shard_ids: Vec<i32> = shard.iter().map(|i| i.id).collect();
    let http_client = build_http_client()?;

    let (subscribe_tx, mut subscribe_rx) = mpsc::unbounded_channel::<i32>();
    if shard_idx == tail_shard_idx.load(Ordering::Acquire) {
        spawn_stream_subscribe_listener(subscribe_tx, shutdown.clone());
    }
    let (backfill_done_tx, mut backfill_done_rx) = mpsc::unbounded_channel::<(ActiveInstrument, Vec<CandleBar>)>();
    let mut refresh_interval = tokio::time::interval(Duration::from_secs(ACTIVE_SYMBOL_REFRESH_SECS));
    refresh_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let mut pending_subscribe_tickers: VecDeque<String> = VecDeque::new();
    let mut queued_subscribe_tickers: HashSet<String> = HashSet::new();
    let mut subscribe_seq_id = 1_u64;
    let mut backoff_secs = 1_u64;
    let mut needs_reconnect_backfill = false;

    while !shutdown.is_requested() {
        while shard.is_empty() && !shutdown.is_requested() {
            task::select! {
                _ = shutdown.wait() => return Ok(()),
                Some(instrument_id) = subscribe_rx.recv(), if shard_idx == tail_shard_idx.load(Ordering::Acquire) => {
                    if let Ok(candidates) = load_active_binance_instruments(Some(&[instrument_id])).await {
                        admit_new_instruments(
                            candidates,
                            false,
                            ShardAdmitCtx {
                                shard: &mut shard,
                                shard_ids: &mut shard_ids,
                                instrument_by_ticker: &mut instrument_by_ticker,
                                aggregators: &mut aggregators,
                                assigned_ids: &assigned_ids,
                                overflow_tx: &overflow_tx,
                                backfill_done_tx: &backfill_done_tx,
                                pending_subscribe_tickers: &mut pending_subscribe_tickers,
                                queued_subscribe_tickers: &mut queued_subscribe_tickers,
                                http_client: &http_client,
                            },
                        )
                        .await;
                    }
                }
                _ = refresh_interval.tick(), if shard_idx == tail_shard_idx.load(Ordering::Acquire) => {
                    if let Ok(candidates) = load_active_binance_instruments(None).await {
                        admit_new_instruments(
                            candidates,
                            false,
                            ShardAdmitCtx {
                                shard: &mut shard,
                                shard_ids: &mut shard_ids,
                                instrument_by_ticker: &mut instrument_by_ticker,
                                aggregators: &mut aggregators,
                                assigned_ids: &assigned_ids,
                                overflow_tx: &overflow_tx,
                                backfill_done_tx: &backfill_done_tx,
                                pending_subscribe_tickers: &mut pending_subscribe_tickers,
                                queued_subscribe_tickers: &mut queued_subscribe_tickers,
                                http_client: &http_client,
                            },
                        )
                        .await;
                    }
                }
                Some((inst, bars)) = backfill_done_rx.recv() => {
                    if !bars.is_empty() {
                        refresh_instrument_after_backfill(&inst, &mut aggregators).await;
                    }
                }
            }
        }

        if shutdown.is_requested() || shard.is_empty() {
            break;
        }

        if needs_reconnect_backfill {
            match backfill_recent_1m(Some(&shard_ids)).await {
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
                    tracing::warn!(shard = shard_idx, error = %err, "Reconnect micro-backfill failed");
                }
            }
        }
        needs_reconnect_backfill = true;

        pending_subscribe_tickers.clear();
        queued_subscribe_tickers.clear();
        let url = build_combined_stream_url(&shard);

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
                let mut next_subscribe_at = tokio::time::Instant::now();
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
                        Some(instrument_id) = subscribe_rx.recv(), if shard_idx == tail_shard_idx.load(Ordering::Acquire) => {
                            match load_active_binance_instruments(Some(&[instrument_id])).await {
                                Ok(candidates) => {
                                    admit_new_instruments(
                                        candidates,
                                        true,
                                        ShardAdmitCtx {
                                            shard: &mut shard,
                                            shard_ids: &mut shard_ids,
                                            instrument_by_ticker: &mut instrument_by_ticker,
                                            aggregators: &mut aggregators,
                                            assigned_ids: &assigned_ids,
                                            overflow_tx: &overflow_tx,
                                            backfill_done_tx: &backfill_done_tx,
                                            pending_subscribe_tickers: &mut pending_subscribe_tickers,
                                            queued_subscribe_tickers: &mut queued_subscribe_tickers,
                                            http_client: &http_client,
                                        },
                                    )
                                    .await;
                                }
                                Err(err) => {
                                    tracing::warn!(shard = shard_idx, instrument_id, error = %err, "Failed loading dynamic subscribe instrument");
                                }
                            }
                        }
                        _ = refresh_interval.tick(), if shard_idx == tail_shard_idx.load(Ordering::Acquire) => {
                            match load_active_binance_instruments(None).await {
                                Ok(candidates) => {
                                    admit_new_instruments(
                                        candidates,
                                        true,
                                        ShardAdmitCtx {
                                            shard: &mut shard,
                                            shard_ids: &mut shard_ids,
                                            instrument_by_ticker: &mut instrument_by_ticker,
                                            aggregators: &mut aggregators,
                                            assigned_ids: &assigned_ids,
                                            overflow_tx: &overflow_tx,
                                            backfill_done_tx: &backfill_done_tx,
                                            pending_subscribe_tickers: &mut pending_subscribe_tickers,
                                            queued_subscribe_tickers: &mut queued_subscribe_tickers,
                                            http_client: &http_client,
                                        },
                                    )
                                    .await;
                                }
                                Err(err) => {
                                    tracing::warn!(shard = shard_idx, error = %err, "Failed refreshing active kline instruments");
                                }
                            }
                        }
                        Some((inst, bars)) = backfill_done_rx.recv() => {
                            if !bars.is_empty() {
                                refresh_instrument_after_backfill(&inst, &mut aggregators).await;
                            }
                        }
                        _ = tokio::time::sleep_until(next_subscribe_at), if !pending_subscribe_tickers.is_empty() => {
                            let mut batch = Vec::with_capacity(MAX_SUBSCRIBE_BATCH_SIZE);
                            while batch.len() < MAX_SUBSCRIBE_BATCH_SIZE {
                                let Some(ticker) = pending_subscribe_tickers.pop_front() else {
                                    break;
                                };
                                queued_subscribe_tickers.remove(&ticker);
                                batch.push(ticker);
                            }
                            if let Some(frame) = build_kline_subscribe_frame(&batch, subscribe_seq_id) {
                                subscribe_seq_id += 1;
                                next_subscribe_at = tokio::time::Instant::now() + SUBSCRIBE_FRAME_INTERVAL;
                                if let Err(err) = write.send(Message::Text(frame.into())).await {
                                    tracing::warn!(shard = shard_idx, error = %err, "Failed sending dynamic WSS SUBSCRIBE frame");
                                    break;
                                }
                                tracing::info!(shard = shard_idx, streams = batch.len(), "Sent dynamic Binance WSS SUBSCRIBE frame");
                            }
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
            let key = redis_ns::key(&format!("live:{symbol}:{tf_str}"));
            let channel = redis_ns::channel(&format!("candle:{symbol}:{tf_str}"));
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
                let key = redis_ns::key(&format!("live:{}:{}", inst.ticker, tf.as_str()));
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

pub(crate) fn build_http_client() -> laravel::Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(err_msg)
}

fn is_test_environment() -> bool {
    if cfg!(test) {
        return true;
    }
    if std::env::var("APP_ENV")
        .map(|val| val.eq_ignore_ascii_case("testing"))
        .unwrap_or(false)
    {
        return true;
    }
    laravel::context::Context::current().is_some()
        && matches!(laravel::config().app.env, laravel::config::app::Environment::Testing)
}

fn configured_fapi_base_url() -> Option<String> {
    if laravel::context::Context::current().is_some() {
        return laravel::config()
            .section::<BinanceServiceConfig>()
            .fapi_url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(|url| url.trim_end_matches('/').to_owned());
    }

    std::env::var("BINANCE_FAPI_URL")
        .ok()
        .map(|url| url.trim().trim_end_matches('/').to_owned())
        .filter(|url| !url.is_empty())
}

pub(crate) fn resolve_binance_fapi_url_if_enabled(path: &str, default_url: &str) -> Option<String> {
    match configured_fapi_base_url() {
        Some(base) => Some(format!("{base}{path}")),
        None if is_test_environment() => None,
        None => Some(default_url.to_owned()),
    }
}

pub(crate) fn resolve_binance_fapi_url_with_default(path: &str, default_url: &str) -> String {
    configured_fapi_base_url()
        .map(|base| format!("{base}{path}"))
        .unwrap_or_else(|| default_url.to_owned())
}

pub(crate) fn binance_fapi_klines_url_for_hydration() -> Option<String> {
    resolve_binance_fapi_url_if_enabled("/fapi/v1/klines", BINANCE_FAPI_KLINES_URL)
}

pub(crate) fn resolve_binance_fapi_klines_url() -> String {
    resolve_binance_fapi_url_with_default("/fapi/v1/klines", BINANCE_FAPI_KLINES_URL)
}

fn binance_weight_cooldown_key(klines_url: &str) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    klines_url.hash(&mut hasher);
    redis_ns::key(&format!("binance:fapi:weight_cooldown:{:016x}", hasher.finish()))
}

pub(crate) async fn is_binance_weight_cooldown_active(klines_url: &str) -> bool {
    if laravel::context::Context::current().is_none() {
        return false;
    }
    let key = binance_weight_cooldown_key(klines_url);
    redis::exists(key).await.unwrap_or(false)
}

async fn record_binance_weight_cooldown(klines_url: &str, secs: u64) {
    if laravel::context::Context::current().is_none() {
        return;
    }
    let key = binance_weight_cooldown_key(klines_url);
    let result: laravel::Result<()> = match redis::default_connection() {
        Ok(conn) => conn.command("SET").arg(&key).arg("1").arg("EX").arg(secs.max(1)).await,
        Err(err) => Err(err),
    };
    if let Err(err) = result {
        tracing::warn!(error = %err, "Failed recording Binance weight cooldown in Redis");
    }
}

pub async fn fetch_klines_page(
    client: &reqwest::Client,
    ticker: &str,
    start_ms: i64,
    end_ms: Option<i64>,
) -> laravel::Result<Vec<Vec<serde_json::Value>>> {
    let url = resolve_binance_fapi_klines_url();
    fetch_klines_with_options(
        client,
        &url,
        ticker,
        "1m",
        Some(start_ms),
        end_ms,
        KLINES_PAGE_LIMIT,
        true,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn fetch_klines_with_options(
    client: &reqwest::Client,
    klines_url: &str,
    ticker: &str,
    interval: &str,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    limit: usize,
    sleep_on_weight_limit: bool,
) -> laravel::Result<Vec<Vec<serde_json::Value>>> {
    let mut attempt = 0_u32;

    let mut params = vec![("symbol", ticker.to_string()), ("interval", interval.to_string())];
    if let Some(start) = start_ms {
        params.push(("startTime", start.to_string()));
    }
    if let Some(end) = end_ms {
        params.push(("endTime", end.to_string()));
    }
    params.push(("limit", limit.clamp(1, KLINES_PAGE_LIMIT).to_string()));

    loop {
        let resp = client.get(klines_url).query(&params).send().await.map_err(err_msg)?;

        if let Some(weight_val) = resp
            .headers()
            .get("x-mbx-used-weight-1m")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u32>().ok())
            && weight_val >= RATE_LIMIT_WEIGHT_THRESHOLD
        {
            tracing::warn!(
                ticker,
                interval,
                weight = weight_val,
                "Binance REST 1m weight near limit; pausing/cooling down 60s"
            );
            record_binance_weight_cooldown(klines_url, 60).await;
            if sleep_on_weight_limit {
                task::sleep(Duration::from_secs(60)).await;
            }
        }

        let status = resp.status();
        if status == StatusCode::TOO_MANY_REQUESTS || status.as_u16() == 418 {
            attempt += 1;
            let retry_after_secs = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or_else(|| (1_u64 << attempt).min(60));

            record_binance_weight_cooldown(klines_url, retry_after_secs).await;

            if (!sleep_on_weight_limit && (attempt > 2 || retry_after_secs > 3)) || attempt > 5 {
                return Err(laravel::Error::msg(format!(
                    "Binance REST rate limited ({status}) for {ticker} after {attempt} retries"
                )));
            }

            tracing::warn!(
                ticker,
                interval,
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
    parse_rest_klines_inner(raw, now_ms, false)
}

pub fn parse_rest_klines_preserving_open(
    raw: &[Vec<serde_json::Value>],
    now_ms: i64,
) -> laravel::Result<Vec<ParsedRestKline>> {
    parse_rest_klines_inner(raw, now_ms, true)
}

fn parse_rest_klines_inner(
    raw: &[Vec<serde_json::Value>],
    now_ms: i64,
    include_open: bool,
) -> laravel::Result<Vec<ParsedRestKline>> {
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

        let is_closed = close_time_ms < now_ms;
        if !is_closed && !include_open {
            continue;
        }

        let bar = CandleBar {
            time: open_time_ms.div_euclid(1_000),
            open: parse_json_decimal(&entry[1], "open")?,
            high: parse_json_decimal(&entry[2], "high")?,
            low: parse_json_decimal(&entry[3], "low")?,
            close: parse_json_decimal(&entry[4], "close")?,
            volume: parse_json_decimal(&entry[5], "volume")?,
            is_closed,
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

pub fn build_kline_subscribe_frame(tickers: &[String], id: u64) -> Option<String> {
    let params: Vec<String> = tickers
        .iter()
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .take(MAX_SUBSCRIBE_BATCH_SIZE)
        .map(|t| format!("{t}@kline_1m"))
        .collect();
    if params.is_empty() {
        return None;
    }

    serde_json::to_string(&WsSubscribeRequest {
        method: "SUBSCRIBE",
        params,
        id,
    })
    .ok()
}

pub fn build_kline_subscribe_frames(tickers: &[String], start_id: u64) -> Vec<String> {
    let normalized: Vec<String> = tickers
        .iter()
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();

    normalized
        .chunks(MAX_SUBSCRIBE_BATCH_SIZE)
        .enumerate()
        .filter_map(|(idx, chunk)| build_kline_subscribe_frame(chunk, start_id + idx as u64))
        .collect()
}

pub(crate) fn err_msg(err: impl std::error::Error) -> laravel::Error {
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

    #[test]
    fn recent_backfill_caps_to_24h_or_resumes_from_recent_max() {
        let now = test_now();
        let day_ago_ms = now.minus(24.hours()).timestamp().as_second().div_euclid(60) * 60 * 1_000;

        // Empty DB -> 24h ago
        assert_eq!(compute_recent_backfill_start_ms(now.clone(), None, None), day_ago_ms);

        // Empty DB with newer onboard date -> onboard_date
        let recent_onboard = now.minus(6.hours()).timestamp();
        assert_eq!(
            compute_recent_backfill_start_ms(now.clone(), Some(recent_onboard), None),
            recent_onboard.as_millisecond()
        );

        // Recent MAX(time) within 24h -> MAX(time) + 60s
        let recent_max = now.minus(30.minutes()).timestamp().as_second();
        assert_eq!(
            compute_recent_backfill_start_ms(now.clone(), None, Some(recent_max)),
            (recent_max + 60) * 1_000
        );

        // Stale MAX(time) older than 24h -> capped at 24h ago
        let stale_max = now.minus(10.days()).timestamp().as_second();
        assert_eq!(compute_recent_backfill_start_ms(now, None, Some(stale_max)), day_ago_ms);
    }

    #[test]
    fn dynamic_subscribe_frames_batch_and_lowercase_streams() {
        let tickers: Vec<String> = (1..=53).map(|i| format!("PAIR{i}USDT")).collect();
        let frames = build_kline_subscribe_frames(&tickers, 7);
        assert_eq!(frames.len(), 2);

        let first: serde_json::Value = serde_json::from_str(&frames[0]).expect("valid json");
        assert_eq!(first["method"], "SUBSCRIBE");
        assert_eq!(first["id"], 7);
        let first_params = first["params"].as_array().expect("params");
        assert_eq!(first_params.len(), 50);
        assert_eq!(first_params[0], "pair1usdt@kline_1m");
        assert_eq!(first_params[49], "pair50usdt@kline_1m");

        let second: serde_json::Value = serde_json::from_str(&frames[1]).expect("valid json");
        assert_eq!(second["method"], "SUBSCRIBE");
        assert_eq!(second["id"], 8);
        let second_params = second["params"].as_array().expect("params");
        assert_eq!(second_params.len(), 3);
        assert_eq!(second_params[0], "pair51usdt@kline_1m");
        assert_eq!(second_params[2], "pair53usdt@kline_1m");

        assert!(build_kline_subscribe_frames(&[String::new(), "   ".to_owned()], 1).is_empty());
    }

    #[test]
    fn ws_kline_parser_ignores_subscribe_ack_frames() {
        assert_eq!(parse_ws_kline_event(r#"{"result":null,"id":1}"#).unwrap(), None);
    }
}
