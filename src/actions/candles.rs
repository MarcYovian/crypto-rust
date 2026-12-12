use std::collections::BTreeMap;
use std::str::FromStr;
use std::time::Duration;

use laravel::db;
use laravel::model::update;
use laravel::redis;
use laravel::task;
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::actions::instruments::InstrumentDto;
use crate::models::Instrument;
use crate::services::binance_market_stream::{
    KLINES_PAGE_LIMIT, RedisCandlePayload, binance_fapi_klines_url_for_hydration, build_http_client,
    fetch_klines_with_options, is_binance_weight_cooldown_active, notify_stream_subscribe, parse_rest_klines,
    parse_rest_klines_preserving_open, upsert_candles_1m,
};
use crate::services::kline_aggregator::{CandleBar, ChartTimeframe};

const HYDRATION_LOCK_TTL_SECS: u64 = 15;
const HYDRATION_LOCK_WAIT_ATTEMPTS: usize = 5;
const HYDRATION_LOCK_WAIT_INTERVAL: Duration = Duration::from_millis(200);
const FAST_PATH_CACHE_TTL_SECS: u64 = 15;
const HYDRATED_MARKER_TTL_SECS: u64 = 10;
const MAX_1M_HYDRATION_REQUESTS: usize = 3;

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

    if !instrument.is_streaming {
        activate_instrument_streaming(instrument.id).await?;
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

async fn activate_instrument_streaming(instrument_id: i32) -> laravel::Result<()> {
    update!(Instrument::query().filter(
        Instrument::id.eq(instrument_id) & Instrument::is_streaming.eq(false)
    ) {
        is_streaming: true,
    })
    .await?;

    if let Err(err) = notify_stream_subscribe(instrument_id).await {
        tracing::warn!(instrument_id, error = %err, "Failed publishing market stream subscribe notification");
    }

    Ok(())
}

async fn query_db_bars(
    instrument_id: i32,
    tf: ChartTimeframe,
    to: Option<i64>,
    limit: i64,
    now_secs: i64,
) -> laravel::Result<Vec<CandleBar>> {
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
        Some(ts) => ts * 1_000 - 1,
        None => now_secs * 1_000,
    };
    let window_secs = limit.saturating_mul(tf.seconds());
    let start_secs = tf.bucket_start(end_secs.saturating_sub(window_secs));
    let mut start_ms = start_secs * 1_000;
    if let Some(onboard) = instrument.onboard_date {
        start_ms = start_ms.max(onboard.as_millisecond());
    }
    if start_ms > end_ms {
        return Ok(current_bars);
    }

    let total_minutes = (((end_ms - start_ms) / 60_000) + 1).max(1) as usize;
    let est_1m_reqs = total_minutes.div_ceil(KLINES_PAGE_LIMIT);
    let hydrate_1m = tf == ChartTimeframe::M1
        || (tf.seconds() < ChartTimeframe::H1.seconds() && est_1m_reqs <= MAX_1M_HYDRATION_REQUESTS);

    let to_bucket = tf.bucket_start(end_secs);
    let lock_key = format!("candle_fetch:{}:{}:{to_bucket}", instrument.id, tf.as_str());
    let fast_cache_key = format!("candle_fast:{}:{}:{to_bucket}:{limit}", instrument.id, tf.as_str());
    let done_marker_key = format!("candle_hydrated:{}:{}:{to_bucket}:{limit}", instrument.id, tf.as_str());

    if !hydrate_1m && let Some(cached) = read_cached_bars(&fast_cache_key).await {
        return Ok(merge_bar_slices(current_bars, cached, limit));
    }

    let lock_token = Uuid::new_v4().to_string();
    if try_acquire_fetch_lock(&lock_key, &lock_token).await? {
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
        release_fetch_lock(&lock_key, &lock_token).await;
        return outcome;
    }

    for _ in 0..HYDRATION_LOCK_WAIT_ATTEMPTS {
        task::sleep(HYDRATION_LOCK_WAIT_INTERVAL).await;
        if !redis_key_exists(&lock_key).await {
            break;
        }
    }

    if !hydrate_1m && let Some(cached) = read_cached_bars(&fast_cache_key).await {
        return Ok(merge_bar_slices(current_bars, cached, limit));
    }

    let refreshed = query_db_bars(instrument.id, tf, to, limit, now_secs).await?;
    if (refreshed.len() as i64) >= limit
        || redis_key_exists(&done_marker_key).await
        || redis_key_exists(&lock_key).await
    {
        return Ok(refreshed);
    }

    if try_acquire_fetch_lock(&lock_key, &lock_token).await? {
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
        release_fetch_lock(&lock_key, &lock_token).await;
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
        let max_pages = if tf == ChartTimeframe::M1 {
            usize::MAX
        } else {
            MAX_1M_HYDRATION_REQUESTS
        };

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

        set_redis_flag(done_marker_key, HYDRATED_MARKER_TTL_SECS).await;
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
        set_redis_flag(done_marker_key, HYDRATED_MARKER_TTL_SECS).await;
        return Ok(current_bars);
    }

    fetched.sort_by_key(|bar| bar.time);
    fetched.dedup_by_key(|bar| bar.time);
    write_cached_bars(fast_cache_key, &fetched, FAST_PATH_CACHE_TTL_SECS).await;
    set_redis_flag(done_marker_key, HYDRATED_MARKER_TTL_SECS).await;

    Ok(merge_bar_slices(current_bars, fetched, limit))
}

async fn merge_live_redis_bar(
    ticker: &str,
    tf: ChartTimeframe,
    to: Option<i64>,
    bars: &mut Vec<CandleBar>,
) -> laravel::Result<()> {
    let key = format!("live:{ticker}:{}", tf.as_str());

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
    format!("candle_fetch:{instrument_id}:{}:{to_bucket}", tf.as_str())
}

async fn try_acquire_fetch_lock(lock_key: &str, token: &str) -> laravel::Result<bool> {
    let acquired: Option<String> = redis::default_connection()?
        .command("SET")
        .arg(lock_key)
        .arg(token)
        .arg("NX")
        .arg("EX")
        .arg(HYDRATION_LOCK_TTL_SECS)
        .await?;
    Ok(acquired.is_some())
}

async fn release_fetch_lock(lock_key: &str, token: &str) {
    let Ok(conn) = redis::default_connection() else {
        return;
    };
    let result: laravel::Result<i64> = conn
        .eval(
            r#"if redis.call("GET", KEYS[1]) == ARGV[1] then return redis.call("DEL", KEYS[1]) else return 0 end"#,
        )
        .key(lock_key)
        .arg(token)
        .await;
    if let Err(err) = result {
        tracing::warn!(lock_key, error = %err, "Failed releasing candle hydration lock");
    }
}

async fn redis_key_exists(key: &str) -> bool {
    redis::exists(key).await.unwrap_or(false)
}

async fn set_redis_flag(key: &str, ttl_secs: u64) {
    let Ok(conn) = redis::default_connection() else {
        return;
    };
    let _: laravel::Result<()> = conn.command("SET").arg(key).arg("1").arg("EX").arg(ttl_secs).await;
}

async fn read_cached_bars(key: &str) -> Option<Vec<CandleBar>> {
    let raw = redis::get(key).await.ok().flatten()?;
    serde_json::from_str::<Vec<CandleBar>>(&raw).ok()
}

async fn write_cached_bars(key: &str, bars: &[CandleBar], ttl_secs: u64) {
    let Ok(json) = serde_json::to_string(bars) else {
        return;
    };
    let Ok(conn) = redis::default_connection() else {
        return;
    };
    let _: laravel::Result<()> = conn.command("SET").arg(key).arg(json).arg("EX").arg(ttl_secs).await;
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
