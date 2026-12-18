use std::collections::BTreeMap;
use std::str::FromStr;
use std::time::Duration;

use laravel::db;
use laravel::model::update;
use laravel::redis;
use laravel::task;
use rust_decimal::Decimal;

use crate::actions::instruments::InstrumentDto;
use crate::models::Instrument;
use crate::services::binance_market_stream::{
    KLINES_PAGE_LIMIT, RedisCandlePayload, binance_fapi_klines_url_for_hydration, build_http_client,
    fetch_klines_with_options, is_binance_weight_cooldown_active, notify_stream_subscribe, parse_rest_klines,
    parse_rest_klines_preserving_open, upsert_candles_1m,
};
use crate::services::kline_aggregator::{CandleBar, ChartTimeframe};
use crate::services::{redis_lock, redis_ns};

const HYDRATION_LOCK_TTL_SECS: u64 = 15;
const HYDRATION_LOCK_WAIT_ATTEMPTS: usize = 5;
const HYDRATION_LOCK_WAIT_INTERVAL: Duration = Duration::from_millis(200);
const FAST_PATH_CACHE_TTL_SECS: u64 = 15;
const HYDRATED_MARKER_TTL_SECS: u64 = 10;
const MAX_1M_HYDRATION_REQUESTS: usize = 3;
const DEFAULT_MAX_STREAMING_INSTRUMENTS: i64 = 100;
const STREAM_VIEWED_TTL_SECS: u64 = 3_600;
const MIN_DB_EPOCH_SECS: i64 = -62_135_596_800;
const MAX_DB_EPOCH_SECS: i64 = 253_402_300_799;

#[derive(Debug, db::FromRow)]
struct InstrumentIdRow {
    id: i32,
}

#[derive(Debug, db::FromRow)]
struct CandleRow {
    time: i64,
    open: laravel::numeric::Decimal,
    high: laravel::numeric::Decimal,
    low: laravel::numeric::Decimal,
    close: laravel::numeric::Decimal,
    volume: laravel::numeric::Decimal,
}

pub async fn load_bars(
    instrument: &InstrumentDto,
    tf: ChartTimeframe,
    to: Option<i64>,
    limit: i64,
) -> laravel::Result<Vec<CandleBar>> {
    let now_secs = laravel::now().timestamp().as_second();
    let current_bucket_time = tf.bucket_start(now_secs);

    touch_stream_viewed(instrument.id).await;
    if !instrument.is_streaming {
        let _ = activate_instrument_streaming(instrument.id).await?;
    }

    let mut bars = query_db_bars(instrument.id, tf, to, limit, now_secs).await?;

    let is_before_onboard = instrument
        .onboard_date
        .is_some_and(|onboard| to.is_some_and(|to_ts| to_ts <= onboard.as_second()));
    if (bars.len() as i64) < limit
        && instrument.exchange_code == "BINANCE_FUTURES"
        && !is_before_onboard
        && let Some(klines_url) = binance_fapi_klines_url_for_hydration()
    {
        bars = hydrate_bars_with_single_flight(instrument, tf, to, limit, now_secs, &klines_url, bars).await?;
    }

    if to.is_none() || to.is_some_and(|to_ts| to_ts > current_bucket_time) {
        merge_live_redis_bar(&instrument.ticker, tf, to, &mut bars).await?;
    }

    Ok(bars)
}

pub fn max_streaming_instruments() -> i64 {
    if laravel::context::Context::current().is_some()
        && let Some(cap) = laravel::config()
            .section::<crate::config::services::Binance>()
            .max_streaming_instruments
            .filter(|&cap| cap > 0)
    {
        return cap;
    }

    std::env::var("MAX_STREAMING_INSTRUMENTS")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|&cap| cap > 0)
        .unwrap_or(DEFAULT_MAX_STREAMING_INSTRUMENTS)
}

pub async fn active_streaming_count() -> laravel::Result<i64> {
    let count = Instrument::query()
        .filter(Instrument::is_active.eq(true) & Instrument::is_streaming.eq(true))
        .count()
        .await?;
    Ok(count as i64)
}

pub async fn activate_instrument_streaming(instrument_id: i32) -> laravel::Result<bool> {
    let cap = max_streaming_instruments();
    let active = active_streaming_count().await?;
    if active >= cap {
        tracing::warn!(
            instrument_id,
            active_streaming = active,
            cap,
            "Skipping is_streaming activation because active stream cap is reached"
        );
        return Ok(false);
    }

    let updated = update!(Instrument::query().filter(
        Instrument::id.eq(instrument_id) & Instrument::is_streaming.eq(false)
    ) {
        is_streaming: true,
    })
    .await?;

    if updated > 0
        && let Err(err) = notify_stream_subscribe(instrument_id).await
    {
        tracing::warn!(instrument_id, error = %err, "Failed publishing market stream subscribe notification");
    }

    Ok(updated > 0)
}

/// Disables `is_streaming` on instruments with no active trades, no active
/// price alerts, no watchlist references, and no recent chart view marker.
pub async fn prune_idle_streaming_instruments() -> laravel::Result<u64> {
    let candidates: Vec<InstrumentIdRow> = db::query!(
        "SELECT i.id
         FROM instruments i
         WHERE i.is_streaming = TRUE
           AND NOT EXISTS (
               SELECT 1 FROM trades t
               WHERE t.instrument_id = i.id
                 AND t.status IN ('PENDING_APPROVAL', 'EXECUTING', 'WAITING_ENTRY', 'OPEN', 'PARTIALLY_CLOSED')
           )
           AND NOT EXISTS (
               SELECT 1 FROM price_alerts pa
               WHERE pa.instrument_id = i.id
                 AND pa.is_active = TRUE
           )
           AND NOT EXISTS (
               SELECT 1 FROM watchlist_items wi
               WHERE wi.instrument_id = i.id
           )"
    )
    .select_as::<InstrumentIdRow>()
    .await?;

    let mut idle_ids = Vec::with_capacity(candidates.len());
    for row in candidates {
        let viewed_key = stream_viewed_key(row.id);
        if !redis_lock::key_exists(&viewed_key).await {
            idle_ids.push(row.id);
        }
    }

    if idle_ids.is_empty() {
        return Ok(0);
    }

    let pruned = update!(Instrument::query().filter(
        Instrument::id.is_in(idle_ids) & Instrument::is_streaming.eq(true)
    ) {
        is_streaming: false,
    })
    .await?;

    Ok(pruned)
}

fn stream_viewed_key(instrument_id: i32) -> String {
    redis_ns::key(&format!("stream:viewed:{instrument_id}"))
}

async fn touch_stream_viewed(instrument_id: i32) {
    let key = stream_viewed_key(instrument_id);
    redis_lock::set_flag(&key, STREAM_VIEWED_TTL_SECS).await;
}

async fn query_db_bars(
    instrument_id: i32,
    tf: ChartTimeframe,
    to: Option<i64>,
    limit: i64,
    now_secs: i64,
) -> laravel::Result<Vec<CandleBar>> {
    let to = to.map(|ts| ts.clamp(MIN_DB_EPOCH_SECS, MAX_DB_EPOCH_SECS));
    let rows = match tf {
        ChartTimeframe::M1 => load_1m(instrument_id, to, limit).await?,
        ChartTimeframe::M3 => load_3m(instrument_id, to, limit).await?,
        ChartTimeframe::M5 => load_5m(instrument_id, to, limit).await?,
        ChartTimeframe::M15 => load_15m(instrument_id, to, limit).await?,
        ChartTimeframe::M30 => load_30m(instrument_id, to, limit).await?,
        ChartTimeframe::H1 => load_1h(instrument_id, to, limit).await?,
        ChartTimeframe::H2 => load_2h(instrument_id, to, limit).await?,
        ChartTimeframe::H4 => load_4h(instrument_id, to, limit).await?,
        ChartTimeframe::D1 => load_1d(instrument_id, to, limit).await?,
        ChartTimeframe::W1 => load_1w(instrument_id, to, limit).await?,
    };

    rows.into_iter()
        .rev()
        .map(|row| to_candle_bar(row, tf, now_secs))
        .collect()
}

async fn hydrate_bars_with_single_flight(
    instrument: &InstrumentDto,
    tf: ChartTimeframe,
    to: Option<i64>,
    limit: i64,
    now_secs: i64,
    klines_url: &str,
    current_bars: Vec<CandleBar>,
) -> laravel::Result<Vec<CandleBar>> {
    let end_secs = to.unwrap_or(now_secs);
    let end_ms = match to {
        Some(ts) => ts.saturating_mul(1_000).saturating_sub(1),
        None => now_secs.saturating_mul(1_000),
    };
    let window_secs = limit.saturating_mul(tf.seconds());
    let start_secs = tf.bucket_start(end_secs.saturating_sub(window_secs));
    let mut start_ms = start_secs.saturating_mul(1_000);
    if let Some(onboard) = instrument.onboard_date {
        start_ms = start_ms.max(onboard.as_millisecond());
    }
    if start_ms > end_ms {
        return Ok(current_bars);
    }

    let total_minutes = ((end_ms.saturating_sub(start_ms) / 60_000).saturating_add(1)).max(1) as usize;
    let est_1m_reqs = total_minutes.div_ceil(KLINES_PAGE_LIMIT);
    let hydrate_1m = tf == ChartTimeframe::M1
        || (tf.seconds() < ChartTimeframe::H1.seconds() && est_1m_reqs <= MAX_1M_HYDRATION_REQUESTS);

    let to_bucket = tf.bucket_start(end_secs);
    let lock_key = build_candle_fetch_lock_key(instrument.id, tf, to_bucket);
    let fast_cache_key = redis_ns::key(&format!(
        "candle_fast:{}:{}:{to_bucket}:{limit}",
        instrument.id,
        tf.as_str()
    ));
    let done_marker_key = redis_ns::key(&format!(
        "candle_hydrated:{}:{}:{to_bucket}:{limit}",
        instrument.id,
        tf.as_str()
    ));

    if !hydrate_1m && let Some(cached) = read_cached_bars(&fast_cache_key).await {
        return Ok(merge_bar_slices(current_bars, cached, limit));
    }

    if let Some(lock_token) = redis_lock::acquire_lock(&lock_key, HYDRATION_LOCK_TTL_SECS).await? {
        let outcome = execute_hydration_fetch(
            instrument,
            tf,
            to,
            limit,
            now_secs,
            klines_url,
            start_ms,
            end_ms,
            hydrate_1m,
            &fast_cache_key,
            &done_marker_key,
            current_bars,
        )
        .await;
        redis_lock::release_lock_quietly(&lock_key, &lock_token).await;
        return outcome;
    }

    for _ in 0..HYDRATION_LOCK_WAIT_ATTEMPTS {
        task::sleep(HYDRATION_LOCK_WAIT_INTERVAL).await;
        if !redis_lock::key_exists(&lock_key).await {
            break;
        }
    }

    if !hydrate_1m && let Some(cached) = read_cached_bars(&fast_cache_key).await {
        return Ok(merge_bar_slices(current_bars, cached, limit));
    }

    let refreshed = query_db_bars(instrument.id, tf, to, limit, now_secs).await?;
    if (refreshed.len() as i64) >= limit
        || redis_lock::key_exists(&done_marker_key).await
        || redis_lock::key_exists(&lock_key).await
    {
        return Ok(refreshed);
    }

    if let Some(lock_token) = redis_lock::acquire_lock(&lock_key, HYDRATION_LOCK_TTL_SECS).await? {
        let outcome = execute_hydration_fetch(
            instrument,
            tf,
            to,
            limit,
            now_secs,
            klines_url,
            start_ms,
            end_ms,
            hydrate_1m,
            &fast_cache_key,
            &done_marker_key,
            refreshed,
        )
        .await;
        redis_lock::release_lock_quietly(&lock_key, &lock_token).await;
        return outcome;
    }

    Ok(refreshed)
}

#[allow(clippy::too_many_arguments)]
async fn execute_hydration_fetch(
    instrument: &InstrumentDto,
    tf: ChartTimeframe,
    to: Option<i64>,
    limit: i64,
    now_secs: i64,
    klines_url: &str,
    start_ms: i64,
    end_ms: i64,
    hydrate_1m: bool,
    fast_cache_key: &str,
    done_marker_key: &str,
    current_bars: Vec<CandleBar>,
) -> laravel::Result<Vec<CandleBar>> {
    if is_binance_weight_cooldown_active(klines_url).await {
        tracing::warn!(
            ticker = %instrument.ticker,
            tf = tf.as_str(),
            "Skipping on-demand Binance kline hydration during rate-limit cooldown"
        );
        return Ok(current_bars);
    }

    let client = build_http_client()?;
    let now_ms = now_secs * 1_000;

    if hydrate_1m {
        let mut cursor_start_ms = start_ms;
        let mut fetched_closed = Vec::new();
        let max_pages = MAX_1M_HYDRATION_REQUESTS;

        for _ in 0..max_pages {
            if cursor_start_ms > end_ms {
                break;
            }
            let raw_rows = fetch_klines_with_options(
                &client,
                klines_url,
                &instrument.ticker,
                "1m",
                Some(cursor_start_ms),
                Some(end_ms),
                KLINES_PAGE_LIMIT,
                false,
            )
            .await?;
            if raw_rows.is_empty() {
                break;
            }
            let raw_len = raw_rows.len();
            let parsed = parse_rest_klines(&raw_rows, now_ms)?;
            if parsed.is_empty() {
                break;
            }
            let last_open_ms = parsed.last().map(|k| k.open_time_ms).unwrap_or(cursor_start_ms);
            for item in parsed {
                fetched_closed.push(item.bar);
            }
            if raw_len < KLINES_PAGE_LIMIT {
                break;
            }
            cursor_start_ms = last_open_ms + 60_000;
        }

        if !fetched_closed.is_empty() {
            upsert_candles_1m(instrument.id, &fetched_closed).await?;
        }

        let mut db_bars = query_db_bars(instrument.id, tf, to, limit, now_secs).await?;
        if tf != ChartTimeframe::M1 && (db_bars.len() as i64) < limit && !fetched_closed.is_empty() {
            let aggregated = aggregate_1m_bars(tf, &fetched_closed, now_secs);
            if db_bars.len() < aggregated.len() {
                db_bars = merge_bar_slices(aggregated, db_bars, limit);
            }
        }

        redis_lock::set_flag(done_marker_key, HYDRATED_MARKER_TTL_SECS).await;
        return Ok(db_bars);
    }

    let fetch_limit = (limit.max(1) as usize).min(KLINES_PAGE_LIMIT);
    let raw_rows = fetch_klines_with_options(
        &client,
        klines_url,
        &instrument.ticker,
        tf.as_str(),
        None,
        Some(end_ms),
        fetch_limit,
        false,
    )
    .await?;

    let mut fetched: Vec<CandleBar> = parse_rest_klines_preserving_open(&raw_rows, now_ms)?
        .into_iter()
        .map(|item| item.bar)
        .filter(|bar| to.is_none_or(|to_ts| bar.time < to_ts))
        .collect();

    if fetched.is_empty() {
        redis_lock::set_flag(done_marker_key, HYDRATED_MARKER_TTL_SECS).await;
        return Ok(current_bars);
    }

    fetched.sort_by_key(|bar| bar.time);
    fetched.dedup_by_key(|bar| bar.time);
    write_cached_bars(fast_cache_key, &fetched, FAST_PATH_CACHE_TTL_SECS).await;
    redis_lock::set_flag(done_marker_key, HYDRATED_MARKER_TTL_SECS).await;

    Ok(merge_bar_slices(current_bars, fetched, limit))
}

async fn merge_live_redis_bar(
    ticker: &str,
    tf: ChartTimeframe,
    to: Option<i64>,
    bars: &mut Vec<CandleBar>,
) -> laravel::Result<()> {
    let key = redis_ns::key(&format!("live:{ticker}:{}", tf.as_str()));

    if let Some(payload) = redis::get(&key).await?
        && let Ok(live) = serde_json::from_str::<RedisCandlePayload>(&payload)
    {
        let redis_bar = CandleBar {
            time: live.time,
            open: live.open,
            high: live.high,
            low: live.low,
            close: live.close,
            volume: live.volume,
            is_closed: live.is_closed,
        };

        if to.is_none_or(|to_ts| redis_bar.time < to_ts) {
            match bars.last_mut() {
                Some(last) if last.time == redis_bar.time => *last = redis_bar,
                Some(last) if redis_bar.time > last.time => bars.push(redis_bar),
                Some(_) => {}
                None => bars.push(redis_bar),
            }
        }
    }

    Ok(())
}

pub fn build_candle_fetch_lock_key(instrument_id: i32, tf: ChartTimeframe, to_bucket: i64) -> String {
    redis_ns::key(&format!("candle_fetch:{instrument_id}:{}:{to_bucket}", tf.as_str()))
}

async fn read_cached_bars(key: &str) -> Option<Vec<CandleBar>> {
    let raw = redis::get(redis_ns::key(key)).await.ok().flatten()?;
    serde_json::from_str::<Vec<CandleBar>>(&raw).ok()
}

async fn write_cached_bars(key: &str, bars: &[CandleBar], ttl_secs: u64) {
    let key = redis_ns::key(key);
    let Ok(json) = serde_json::to_string(bars) else {
        return;
    };
    let Ok(conn) = redis::default_connection() else {
        return;
    };
    let _: laravel::Result<()> = conn.command("SET").arg(&key).arg(json).arg("EX").arg(ttl_secs).await;
}

fn aggregate_1m_bars(tf: ChartTimeframe, bars_1m: &[CandleBar], now_secs: i64) -> Vec<CandleBar> {
    let mut grouped: BTreeMap<i64, CandleBar> = BTreeMap::new();
    for bar in bars_1m {
        let bucket = tf.bucket_start(bar.time);
        let is_closed = bucket + tf.seconds() <= now_secs;
        grouped
            .entry(bucket)
            .and_modify(|agg| {
                agg.high = agg.high.max(bar.high);
                agg.low = agg.low.min(bar.low);
                agg.close = bar.close;
                agg.volume += bar.volume;
            })
            .or_insert(CandleBar {
                time: bucket,
                open: bar.open,
                high: bar.high,
                low: bar.low,
                close: bar.close,
                volume: bar.volume,
                is_closed,
            });
    }
    grouped.into_values().collect()
}

fn merge_bar_slices(base: Vec<CandleBar>, override_bars: Vec<CandleBar>, limit: i64) -> Vec<CandleBar> {
    let mut by_time: BTreeMap<i64, CandleBar> = BTreeMap::new();
    for bar in base {
        by_time.insert(bar.time, bar);
    }
    for bar in override_bars {
        by_time.insert(bar.time, bar);
    }
    let mut merged: Vec<CandleBar> = by_time.into_values().collect();
    let max_len = limit.max(0) as usize;
    if merged.len() > max_len {
        let drop_count = merged.len() - max_len;
        merged.drain(..drop_count);
    }
    merged
}

macro_rules! define_candle_loader {
    ($fn_name:ident, $with_to:literal, $without_to:literal) => {
        async fn $fn_name(instrument_id: i32, to: Option<i64>, limit: i64) -> laravel::Result<Vec<CandleRow>> {
            match to {
                Some(to_ts) => db::query!($with_to).select_as::<CandleRow>().await,
                None => db::query!($without_to).select_as::<CandleRow>().await,
            }
        }
    };
}

define_candle_loader!(
    load_1m,
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_1m
     WHERE instrument_id = {instrument_id} AND time < to_timestamp({to_ts})
     ORDER BY time DESC LIMIT {limit}",
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_1m
     WHERE instrument_id = {instrument_id}
     ORDER BY time DESC LIMIT {limit}"
);

define_candle_loader!(
    load_3m,
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_3m
     WHERE instrument_id = {instrument_id} AND time < to_timestamp({to_ts})
     ORDER BY time DESC LIMIT {limit}",
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_3m
     WHERE instrument_id = {instrument_id}
     ORDER BY time DESC LIMIT {limit}"
);

define_candle_loader!(
    load_5m,
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_5m
     WHERE instrument_id = {instrument_id} AND time < to_timestamp({to_ts})
     ORDER BY time DESC LIMIT {limit}",
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_5m
     WHERE instrument_id = {instrument_id}
     ORDER BY time DESC LIMIT {limit}"
);

define_candle_loader!(
    load_15m,
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_15m
     WHERE instrument_id = {instrument_id} AND time < to_timestamp({to_ts})
     ORDER BY time DESC LIMIT {limit}",
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_15m
     WHERE instrument_id = {instrument_id}
     ORDER BY time DESC LIMIT {limit}"
);

define_candle_loader!(
    load_30m,
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_30m
     WHERE instrument_id = {instrument_id} AND time < to_timestamp({to_ts})
     ORDER BY time DESC LIMIT {limit}",
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_30m
     WHERE instrument_id = {instrument_id}
     ORDER BY time DESC LIMIT {limit}"
);

define_candle_loader!(
    load_1h,
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_1h
     WHERE instrument_id = {instrument_id} AND time < to_timestamp({to_ts})
     ORDER BY time DESC LIMIT {limit}",
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_1h
     WHERE instrument_id = {instrument_id}
     ORDER BY time DESC LIMIT {limit}"
);

define_candle_loader!(
    load_2h,
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_2h
     WHERE instrument_id = {instrument_id} AND time < to_timestamp({to_ts})
     ORDER BY time DESC LIMIT {limit}",
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_2h
     WHERE instrument_id = {instrument_id}
     ORDER BY time DESC LIMIT {limit}"
);

define_candle_loader!(
    load_4h,
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_4h
     WHERE instrument_id = {instrument_id} AND time < to_timestamp({to_ts})
     ORDER BY time DESC LIMIT {limit}",
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_4h
     WHERE instrument_id = {instrument_id}
     ORDER BY time DESC LIMIT {limit}"
);

define_candle_loader!(
    load_1d,
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_1d
     WHERE instrument_id = {instrument_id} AND time < to_timestamp({to_ts})
     ORDER BY time DESC LIMIT {limit}",
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_1d
     WHERE instrument_id = {instrument_id}
     ORDER BY time DESC LIMIT {limit}"
);

define_candle_loader!(
    load_1w,
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_1w
     WHERE instrument_id = {instrument_id} AND time < to_timestamp({to_ts})
     ORDER BY time DESC LIMIT {limit}",
    "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
     FROM candles_1w
     WHERE instrument_id = {instrument_id}
     ORDER BY time DESC LIMIT {limit}"
);

fn to_candle_bar(row: CandleRow, tf: ChartTimeframe, now_secs: i64) -> laravel::Result<CandleBar> {
    Ok(CandleBar {
        time: row.time,
        open: from_db_decimal(&row.open)?,
        high: from_db_decimal(&row.high)?,
        low: from_db_decimal(&row.low)?,
        close: from_db_decimal(&row.close)?,
        volume: from_db_decimal(&row.volume)?,
        is_closed: match tf {
            ChartTimeframe::M1 => true,
            _ => row.time + tf.seconds() <= now_secs,
        },
    })
}

fn from_db_decimal(value: &laravel::numeric::Decimal) -> laravel::Result<Decimal> {
    let parsed = Decimal::from_str(&value.to_string())
        .map_err(|err| laravel::Error::msg(format!("invalid decimal from database: {err}")))?;

    Ok(parsed.normalize())
}
