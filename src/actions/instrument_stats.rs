use std::str::FromStr;

use laravel::db;
use laravel::redis;
use laravel::time::ToSpan;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::actions::instruments::InstrumentDto;
use crate::services::binance_market_stream::TickerSnapshot;
use crate::services::redis_ns;

const STATS_CACHE_TTL_SECS: i64 = 300;

#[derive(Clone, Debug, Serialize)]
pub struct InstrumentStatsDto {
    pub instrument_id: i32,
    pub ticker: String,
    pub ticker_snapshot: Option<TickerSnapshot>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub high_52w: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub low_52w: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub avg_volume_30d: Option<Decimal>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CachedStats52w {
    #[serde(with = "rust_decimal::serde::str_option")]
    high_52w: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    low_52w: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    avg_volume_30d: Option<Decimal>,
}

#[derive(Debug, db::FromRow)]
struct DailyCandleRow {
    time: i64,
    open: laravel::numeric::Decimal,
    high: laravel::numeric::Decimal,
    low: laravel::numeric::Decimal,
    close: laravel::numeric::Decimal,
    volume: laravel::numeric::Decimal,
}

#[derive(Debug, db::FromRow)]
struct Stats52wRow {
    high_52w: Option<laravel::numeric::Decimal>,
    low_52w: Option<laravel::numeric::Decimal>,
    avg_volume_30d: Option<laravel::numeric::Decimal>,
}

pub async fn load_stats(instrument: &InstrumentDto) -> laravel::Result<InstrumentStatsDto> {
    let symbol = instrument.ticker.to_ascii_uppercase();
    let ticker_key = redis_ns::key(&format!("ticker:{symbol}"));
    let stats_key = redis_ns::key(&format!("stats52w:{symbol}"));

    let cached: Vec<Option<String>> = redis::default_connection()?
        .pipeline(|pipe| {
            pipe.get(&ticker_key);
            pipe.get(&stats_key);
        })
        .await?;

    let raw_ticker = cached.first().and_then(|v| v.as_deref());
    let raw_stats = cached.get(1).and_then(|v| v.as_deref());

    let ticker_snapshot = match raw_ticker.and_then(|json| serde_json::from_str::<TickerSnapshot>(json).ok()) {
        Some(snapshot) => Some(snapshot),
        None => build_fallback_ticker_snapshot(instrument.id, &symbol).await?,
    };

    let stats_52w = match raw_stats.and_then(|json| serde_json::from_str::<CachedStats52w>(json).ok()) {
        Some(cached) => cached,
        None => {
            let computed = compute_stats_52w(instrument.id).await?;
            if let Ok(json) = serde_json::to_string(&computed) {
                let _ = redis::set_ex(&stats_key, &json, STATS_CACHE_TTL_SECS.seconds()).await;
            }
            computed
        }
    };

    Ok(InstrumentStatsDto {
        instrument_id: instrument.id,
        ticker: instrument.ticker.clone(),
        ticker_snapshot,
        high_52w: stats_52w.high_52w,
        low_52w: stats_52w.low_52w,
        avg_volume_30d: stats_52w.avg_volume_30d,
    })
}

async fn build_fallback_ticker_snapshot(instrument_id: i32, symbol: &str) -> laravel::Result<Option<TickerSnapshot>> {
    let rows = db::query!(
        "SELECT EXTRACT(EPOCH FROM time)::bigint AS time, open, high, low, close, volume
         FROM candles_1d
         WHERE instrument_id = {instrument_id}
         ORDER BY time DESC
         LIMIT 2"
    )
    .select_as::<DailyCandleRow>()
    .await?;

    let Some(latest) = rows.first() else {
        return Ok(None);
    };

    let open = to_decimal(&latest.open)?;
    let high = to_decimal(&latest.high)?;
    let low = to_decimal(&latest.low)?;
    let close = to_decimal(&latest.close)?;
    let volume = to_decimal(&latest.volume)?;

    let (price_change, price_change_pct) = match rows.get(1) {
        Some(prev) => {
            let prev_close = to_decimal(&prev.close)?;
            let change = (close - prev_close).normalize();
            let pct = if prev_close.is_zero() {
                Decimal::ZERO
            } else {
                ((change / prev_close) * Decimal::from(100)).round_dp(2).normalize()
            };
            (change, pct)
        }
        None => {
            let change = (close - open).normalize();
            let pct = if open.is_zero() {
                Decimal::ZERO
            } else {
                ((change / open) * Decimal::from(100)).round_dp(2).normalize()
            };
            (change, pct)
        }
    };

    Ok(Some(TickerSnapshot {
        symbol: symbol.to_owned(),
        last_price: close,
        price_change,
        price_change_pct,
        high_24h: high,
        low_24h: low,
        volume_24h: volume,
        quote_volume_24h: Decimal::ZERO,
        mark_price: None,
        funding_rate: None,
        next_funding_time: None,
        updated_at: latest.time,
    }))
}

async fn compute_stats_52w(instrument_id: i32) -> laravel::Result<CachedStats52w> {
    let row = db::query!(
        "SELECT
            MAX(high) AS high_52w,
            MIN(low) AS low_52w,
            AVG(volume) FILTER (WHERE time >= NOW() - INTERVAL '30 days') AS avg_volume_30d
         FROM candles_1d
         WHERE instrument_id = {instrument_id}
           AND time >= NOW() - INTERVAL '365 days'"
    )
    .select_one_as::<Stats52wRow>()
    .await?;

    let Some(row) = row else {
        return Ok(CachedStats52w {
            high_52w: None,
            low_52w: None,
            avg_volume_30d: None,
        });
    };

    let high_52w = row.high_52w.as_ref().map(to_decimal).transpose()?;
    let low_52w = row.low_52w.as_ref().map(to_decimal).transpose()?;
    let avg_volume_30d = row
        .avg_volume_30d
        .as_ref()
        .map(to_decimal)
        .transpose()?
        .map(|d| d.round_dp(8).normalize());

    Ok(CachedStats52w {
        high_52w,
        low_52w,
        avg_volume_30d,
    })
}

fn to_decimal(value: &laravel::numeric::Decimal) -> laravel::Result<Decimal> {
    let parsed = Decimal::from_str(&value.to_string())
        .map_err(|err| laravel::Error::msg(format!("invalid decimal from database: {err}")))?;

    Ok(parsed.normalize())
}
