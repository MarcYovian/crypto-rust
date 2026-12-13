use std::time::{SystemTime, UNIX_EPOCH};

use laravel::redis;
use laravel::time::ToSpan;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::exchange::errors::ExchangeError;
use crate::exchange::traits::ExchangeConnector;
use crate::exchange::types::{ExchangeProvider, OrderType};
use crate::services::binance_market_stream::TickerSnapshot;
use crate::services::redis_ns;
use crate::services::signal_parser::SignalSide;

pub const TICKER_CACHE_TTL_SECS: i64 = 120;
pub const TICKER_STALENESS_MS: i64 = 1_500;
pub const MARKET_ORDER_MAX_DEVIATION_PCT: Decimal = Decimal::from_parts(20, 0, 0, false, 2);

const EPOCH_MS_THRESHOLD: i64 = 1_000_000_000_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedTickerPrice {
    #[serde(rename = "p", with = "rust_decimal::serde::str")]
    pub price: Decimal,
    #[serde(rename = "t")]
    pub timestamp_ms: i64,
    #[serde(rename = "src")]
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveMarkPrice {
    pub symbol: String,
    pub provider: ExchangeProvider,
    #[serde(with = "rust_decimal::serde::str")]
    pub mark_price: Decimal,
    pub timestamp_ms: i64,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviationEvaluation {
    pub side: SignalSide,
    #[serde(with = "rust_decimal::serde::str")]
    pub entry_target: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub effective_entry_target: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub live_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub adverse_deviation_pct: Decimal,
    pub within_entry_range: bool,
    pub recommended_order_type: OrderType,
}

#[derive(Debug, Error)]
pub enum DeviationError {
    #[error("invalid deviation input: {0}")]
    InvalidInput(String),

    #[error("entry range is inverted: min ({min}) > max ({max})")]
    InvalidEntryRange { min: Decimal, max: Decimal },

    #[error("exchange returned non-positive mark price: {0}")]
    InvalidMarkPrice(Decimal),

    #[error(transparent)]
    Exchange(#[from] ExchangeError),
}

pub fn ticker_cache_key(provider: ExchangeProvider, symbol: &str) -> String {
    redis_ns::key(&format!(
        "ticker:{}:{}",
        provider.as_str(),
        symbol.trim().to_ascii_uppercase()
    ))
}

pub fn binance_ticker_snapshot_key(symbol: &str) -> String {
    redis_ns::key(&format!("ticker:{}", symbol.trim().to_ascii_uppercase()))
}

pub fn current_epoch_ms() -> i64 {
    if laravel::context::Context::current().is_some() {
        return laravel::now().timestamp().as_millisecond();
    }

    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

pub const fn is_quote_fresh(timestamp_ms: i64, now_ms: i64) -> bool {
    timestamp_ms > 0 && now_ms.saturating_sub(timestamp_ms) < TICKER_STALENESS_MS
}

pub fn parse_cached_ticker_if_fresh(
    raw_json: &str,
    provider: ExchangeProvider,
    symbol: &str,
    now_ms: i64,
) -> Option<LiveMarkPrice> {
    let cached: CachedTickerPrice = serde_json::from_str(raw_json).ok()?;
    if cached.price <= Decimal::ZERO || !is_quote_fresh(cached.timestamp_ms, now_ms) {
        return None;
    }

    Some(LiveMarkPrice {
        symbol: symbol.trim().to_ascii_uppercase(),
        provider,
        mark_price: cached.price,
        timestamp_ms: cached.timestamp_ms,
        source: cached.source,
    })
}

pub fn parse_binance_snapshot_if_fresh(raw_json: &str, symbol: &str, now_ms: i64) -> Option<LiveMarkPrice> {
    let snapshot: TickerSnapshot = serde_json::from_str(raw_json).ok()?;
    let mark_price = snapshot.mark_price?;
    if mark_price <= Decimal::ZERO {
        return None;
    }

    let timestamp_ms = if snapshot.updated_at > 0 && snapshot.updated_at < EPOCH_MS_THRESHOLD {
        snapshot.updated_at.saturating_mul(1_000)
    } else {
        snapshot.updated_at
    };

    if !is_quote_fresh(timestamp_ms, now_ms) {
        return None;
    }

    Some(LiveMarkPrice {
        symbol: symbol.trim().to_ascii_uppercase(),
        provider: ExchangeProvider::BinanceFutures,
        mark_price,
        timestamp_ms,
        source: "binance_ticker_snapshot".to_owned(),
    })
}

pub async fn fetch_live_mark_price(
    provider: ExchangeProvider,
    symbol: &str,
    connector: &dyn ExchangeConnector,
) -> Result<LiveMarkPrice, DeviationError> {
    let normalized_symbol = normalize_symbol(symbol)?;
    let now_ms = current_epoch_ms();
    let cache_key = ticker_cache_key(provider, &normalized_symbol);

    if laravel::context::Context::current().is_some() {
        match redis::get(&cache_key).await {
            Ok(Some(raw)) => {
                if let Some(live) = parse_cached_ticker_if_fresh(&raw, provider, &normalized_symbol, now_ms) {
                    return Ok(live);
                }
            }
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(key = %cache_key, error = %err, "Failed reading ticker cache from Redis");
            }
        }

        if provider == ExchangeProvider::BinanceFutures {
            let snapshot_key = binance_ticker_snapshot_key(&normalized_symbol);
            match redis::get(&snapshot_key).await {
                Ok(Some(raw)) => {
                    if let Some(live) = parse_binance_snapshot_if_fresh(&raw, &normalized_symbol, now_ms) {
                        return Ok(live);
                    }
                }
                Ok(None) => {}
                Err(err) => {
                    tracing::warn!(key = %snapshot_key, error = %err, "Failed reading Binance ticker snapshot from Redis");
                }
            }
        }
    }

    let quote = connector.get_mark_price(&normalized_symbol).await?;
    if quote.mark_price <= Decimal::ZERO {
        return Err(DeviationError::InvalidMarkPrice(quote.mark_price));
    }

    let fetched_at_ms = current_epoch_ms();
    let timestamp_ms = if is_quote_fresh(quote.timestamp_ms, fetched_at_ms) {
        quote.timestamp_ms
    } else {
        fetched_at_ms
    };

    let cached = CachedTickerPrice {
        price: quote.mark_price,
        timestamp_ms,
        source: "exchange_rest".to_owned(),
    };

    if laravel::context::Context::current().is_some() {
        match serde_json::to_string(&cached) {
            Ok(payload) => {
                if let Err(err) = redis::set_ex(&cache_key, &payload, TICKER_CACHE_TTL_SECS.seconds()).await {
                    tracing::warn!(key = %cache_key, error = %err, "Failed caching ticker mark price to Redis");
                }
            }
            Err(err) => {
                tracing::warn!(key = %cache_key, error = %err, "Failed serializing CachedTickerPrice");
            }
        }
    }

    Ok(LiveMarkPrice {
        symbol: normalized_symbol,
        provider,
        mark_price: quote.mark_price,
        timestamp_ms,
        source: cached.source,
    })
}

pub fn compute_adverse_deviation_pct(
    side: SignalSide,
    entry_target: Decimal,
    live_price: Decimal,
) -> Result<Decimal, DeviationError> {
    if entry_target <= Decimal::ZERO {
        return Err(DeviationError::InvalidInput(format!(
            "entry_target must be positive, got {entry_target}"
        )));
    }
    if live_price <= Decimal::ZERO {
        return Err(DeviationError::InvalidInput(format!(
            "live_price must be positive, got {live_price}"
        )));
    }

    let diff = match side {
        SignalSide::Long => live_price - entry_target,
        SignalSide::Short => entry_target - live_price,
    };

    Ok(diff * Decimal::ONE_HUNDRED / entry_target)
}

pub fn is_within_entry_range(
    live_price: Decimal,
    entry_min: Option<Decimal>,
    entry_max: Option<Decimal>,
) -> Result<bool, DeviationError> {
    if live_price <= Decimal::ZERO {
        return Err(DeviationError::InvalidInput(format!(
            "live_price must be positive, got {live_price}"
        )));
    }
    if let Some(min) = entry_min
        && min <= Decimal::ZERO
    {
        return Err(DeviationError::InvalidInput(format!(
            "entry_min must be positive, got {min}"
        )));
    }
    if let Some(max) = entry_max
        && max <= Decimal::ZERO
    {
        return Err(DeviationError::InvalidInput(format!(
            "entry_max must be positive, got {max}"
        )));
    }

    match (entry_min, entry_max) {
        (Some(min), Some(max)) => {
            if min > max {
                return Err(DeviationError::InvalidEntryRange { min, max });
            }
            Ok(live_price >= min && live_price <= max)
        }
        _ => Ok(false),
    }
}

pub fn evaluate_deviation(
    side: SignalSide,
    entry_target: Decimal,
    entry_min: Option<Decimal>,
    entry_max: Option<Decimal>,
    live_price: Decimal,
) -> Result<DeviationEvaluation, DeviationError> {
    let within_entry_range = is_within_entry_range(live_price, entry_min, entry_max)?;
    let adverse_deviation_pct = compute_adverse_deviation_pct(side, entry_target, live_price)?;

    let (recommended_order_type, effective_entry_target) = if within_entry_range {
        (OrderType::Market, live_price)
    } else if adverse_deviation_pct <= MARKET_ORDER_MAX_DEVIATION_PCT {
        (OrderType::Market, entry_target)
    } else {
        (OrderType::Limit, entry_target)
    };

    Ok(DeviationEvaluation {
        side,
        entry_target,
        effective_entry_target,
        live_price,
        adverse_deviation_pct,
        within_entry_range,
        recommended_order_type,
    })
}

fn normalize_symbol(symbol: &str) -> Result<String, DeviationError> {
    let normalized = symbol.trim().to_ascii_uppercase();
    if normalized.is_empty() {
        return Err(DeviationError::InvalidInput("symbol must not be empty".to_owned()));
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exchange::connectors::mock::MockConnector;

    fn dec(val: i64, scale: u32) -> Decimal {
        Decimal::new(val, scale)
    }

    #[test]
    fn compute_adverse_deviation_long_and_short() {
        // LONG: adverse (live > entry), favorable (live < entry), zero
        let long_adverse = compute_adverse_deviation_pct(SignalSide::Long, dec(100, 0), dec(102, 0)).unwrap();
        assert_eq!(long_adverse, dec(200, 2));

        let long_favorable = compute_adverse_deviation_pct(SignalSide::Long, dec(100, 0), dec(99, 0)).unwrap();
        assert_eq!(long_favorable, dec(-100, 2));

        let long_zero = compute_adverse_deviation_pct(SignalSide::Long, dec(100, 0), dec(100, 0)).unwrap();
        assert_eq!(long_zero, Decimal::ZERO);

        // SHORT: adverse (live < entry), favorable (live > entry), zero
        let short_adverse = compute_adverse_deviation_pct(SignalSide::Short, dec(100, 0), dec(98, 0)).unwrap();
        assert_eq!(short_adverse, dec(200, 2));

        let short_favorable = compute_adverse_deviation_pct(SignalSide::Short, dec(100, 0), dec(101, 0)).unwrap();
        assert_eq!(short_favorable, dec(-100, 2));

        let short_zero = compute_adverse_deviation_pct(SignalSide::Short, dec(100, 0), dec(100, 0)).unwrap();
        assert_eq!(short_zero, Decimal::ZERO);
    }

    #[test]
    fn entry_range_handling_and_inverted_error() {
        // Inside range even with >0.20% adverse deviation -> MARKET + effective_entry_target = live_price
        let eval = evaluate_deviation(
            SignalSide::Long,
            dec(100, 0),
            Some(dec(99, 0)),
            Some(dec(101, 0)),
            dec(1005, 1), // 100.5 -> +0.50% > 0.20%, but inside [99, 101]
        )
        .unwrap();
        assert!(eval.within_entry_range);
        assert_eq!(eval.recommended_order_type, OrderType::Market);
        assert_eq!(eval.effective_entry_target, dec(1005, 1));
        assert_eq!(eval.adverse_deviation_pct, dec(50, 2));

        // Outside range with >0.20% -> LIMIT + effective_entry_target = entry_target
        let eval_outside = evaluate_deviation(
            SignalSide::Long,
            dec(100, 0),
            Some(dec(99, 0)),
            Some(dec(101, 0)),
            dec(1015, 1), // 101.5 -> +1.50%
        )
        .unwrap();
        assert!(!eval_outside.within_entry_range);
        assert_eq!(eval_outside.recommended_order_type, OrderType::Limit);
        assert_eq!(eval_outside.effective_entry_target, dec(100, 0));

        // Inverted range error
        let err = evaluate_deviation(
            SignalSide::Long,
            dec(100, 0),
            Some(dec(105, 0)),
            Some(dec(100, 0)),
            dec(100, 0),
        )
        .unwrap_err();
        assert!(matches!(
            err,
            DeviationError::InvalidEntryRange { min, max } if min == dec(105, 0) && max == dec(100, 0)
        ));
    }

    #[test]
    fn market_vs_limit_threshold_boundaries() {
        // Exact 0.20% -> MARKET
        let at_limit = evaluate_deviation(SignalSide::Long, dec(100, 0), None, None, dec(10020, 2)).unwrap();
        assert_eq!(at_limit.adverse_deviation_pct, dec(20, 2));
        assert_eq!(at_limit.recommended_order_type, OrderType::Market);

        // 0.2001% -> LIMIT
        let just_over = evaluate_deviation(SignalSide::Long, dec(100, 0), None, None, dec(1002001, 4)).unwrap();
        assert_eq!(just_over.adverse_deviation_pct, dec(2001, 4));
        assert_eq!(just_over.recommended_order_type, OrderType::Limit);

        // 0.21% SHORT -> LIMIT
        let short_over = evaluate_deviation(SignalSide::Short, dec(100, 0), None, None, dec(9979, 2)).unwrap();
        assert_eq!(short_over.adverse_deviation_pct, dec(21, 2));
        assert_eq!(short_over.recommended_order_type, OrderType::Limit);
    }

    #[test]
    fn staleness_boundary_1499_fresh_vs_1500_stale() {
        let now = 1_767_300_000_000_i64;
        assert!(is_quote_fresh(now - 1_499, now));
        assert!(!is_quote_fresh(now - 1_500, now));
        assert!(!is_quote_fresh(0, now));
        assert!(!is_quote_fresh(-100, now));
    }

    #[test]
    fn cached_ticker_price_json_parsing() {
        let now = 1_767_300_000_000_i64;
        let fresh_json = format!(r#"{{"p":"64123.45","t":{},"src":"ws_mark"}}"#, now - 1_499);
        let parsed = parse_cached_ticker_if_fresh(&fresh_json, ExchangeProvider::BinanceFutures, " btcusdt ", now)
            .expect("fresh cached ticker should parse");
        assert_eq!(parsed.symbol, "BTCUSDT");
        assert_eq!(parsed.provider, ExchangeProvider::BinanceFutures);
        assert_eq!(parsed.mark_price, dec(6412345, 2));
        assert_eq!(parsed.source, "ws_mark");

        let stale_json = format!(r#"{{"p":"64123.45","t":{},"src":"ws_mark"}}"#, now - 1_500);
        assert!(parse_cached_ticker_if_fresh(&stale_json, ExchangeProvider::BinanceFutures, "BTCUSDT", now).is_none());
    }

    #[test]
    fn binance_futures_ticker_snapshot_fallback_parsing() {
        let now_secs = 1_767_300_000_i64;
        let now_ms = now_secs * 1_000 + 1_499;
        let snapshot = TickerSnapshot {
            symbol: "BTCUSDT".to_owned(),
            last_price: dec(64000, 0),
            price_change: dec(100, 0),
            price_change_pct: dec(15, 2),
            high_24h: dec(65000, 0),
            low_24h: dec(63000, 0),
            volume_24h: dec(1000, 0),
            quote_volume_24h: dec(64000000, 0),
            mark_price: Some(dec(640105, 1)),
            funding_rate: Some(dec(1, 4)),
            next_funding_time: None,
            updated_at: now_secs,
        };

        let raw = serde_json::to_string(&snapshot).unwrap();
        let parsed = parse_binance_snapshot_if_fresh(&raw, "btcusdt", now_ms).expect("fresh snapshot should parse");
        assert_eq!(parsed.mark_price, dec(640105, 1));
        assert_eq!(parsed.timestamp_ms, now_secs * 1_000);
        assert_eq!(parsed.provider, ExchangeProvider::BinanceFutures);

        // At 1500ms delta it must be rejected as stale
        assert!(parse_binance_snapshot_if_fresh(&raw, "btcusdt", now_secs * 1_000 + 1_500).is_none());
    }

    #[tokio::test]
    async fn fetch_live_mark_price_uses_mock_connector() {
        let connector = MockConnector::new(false);
        connector.set_mark_price("BTCUSDT", dec(642505, 1));

        let quote = fetch_live_mark_price(ExchangeProvider::Mock, " btcusdt ", &connector)
            .await
            .expect("mock connector mark price");

        assert_eq!(quote.symbol, "BTCUSDT");
        assert_eq!(quote.provider, ExchangeProvider::Mock);
        assert_eq!(quote.mark_price, dec(642505, 1));
        assert_eq!(quote.source, "exchange_rest");
    }
}
