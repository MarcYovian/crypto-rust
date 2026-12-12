use std::str::FromStr;

use laravel::db;
use laravel::redis;
use rust_decimal::Decimal;

use crate::actions::instruments::InstrumentDto;
use crate::services::binance_market_stream::RedisCandlePayload;
use crate::services::kline_aggregator::{CandleBar, ChartTimeframe};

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

    let rows = match tf {
        ChartTimeframe::M1 => load_1m(instrument.id, to, limit).await?,
        ChartTimeframe::M3 => load_3m(instrument.id, to, limit).await?,
        ChartTimeframe::M5 => load_5m(instrument.id, to, limit).await?,
        ChartTimeframe::M15 => load_15m(instrument.id, to, limit).await?,
        ChartTimeframe::M30 => load_30m(instrument.id, to, limit).await?,
        ChartTimeframe::H1 => load_1h(instrument.id, to, limit).await?,
        ChartTimeframe::H2 => load_2h(instrument.id, to, limit).await?,
        ChartTimeframe::H4 => load_4h(instrument.id, to, limit).await?,
        ChartTimeframe::D1 => load_1d(instrument.id, to, limit).await?,
        ChartTimeframe::W1 => load_1w(instrument.id, to, limit).await?,
    };

    let mut bars: Vec<CandleBar> = rows
        .into_iter()
        .rev()
        .map(|row| to_candle_bar(row, tf, now_secs))
        .collect::<laravel::Result<_>>()?;

    if to.is_none() || to.is_some_and(|to_ts| to_ts > current_bucket_time) {
        let key = format!("live:{}:{}", instrument.ticker, tf.as_str());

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
    }

    Ok(bars)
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
