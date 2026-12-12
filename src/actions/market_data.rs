use std::str::FromStr;

use laravel::db;
use laravel::numeric::Decimal as LaravelDecimal;
use rust_decimal::Decimal;
use serde::Serialize;

use crate::exchange::registry::ConnectorRegistry;
use crate::exchange::types::{ExchangeProvider, FundingRateRequest, OpenInterestRequest};

const DEFAULT_LIMIT: i64 = 100;
const MAX_LIMIT: i64 = 500;

#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct FundingRateDto {
    pub instrument_id: i32,
    pub ticker: String,
    pub funding_time_ms: i64,
    pub funding_rate: LaravelDecimal,
    pub mark_price: LaravelDecimal,
}

#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct OpenInterestDto {
    pub instrument_id: i32,
    pub ticker: String,
    pub sampled_at_ms: i64,
    pub sum_open_interest: LaravelDecimal,
    pub sum_open_interest_val: LaravelDecimal,
}

#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct MarketDataIssueDto {
    pub id: i64,
    pub instrument_id: i32,
    pub ticker: String,
    pub tf: String,
    pub issue_type: String,
    pub start_time_ms: Option<i64>,
    pub end_time_ms: Option<i64>,
    pub detail: Option<String>,
    pub resolved_at_ms: Option<i64>,
    pub detected_at_ms: i64,
}

struct ActiveInstrument {
    id: i32,
    ticker: String,
}

/// Fetches recent funding-rate history for every streaming Binance instrument
/// and upserts the snapshots. Returns the number of rows written.
pub async fn sync_funding_rates(registry: &ConnectorRegistry) -> laravel::Result<usize> {
    let connector = registry.resolve(ExchangeProvider::BinanceFutures).map_err(to_error)?;
    let instruments = load_active_instruments().await?;

    let mut written = 0usize;
    for instrument in instruments {
        let instrument_id = instrument.id;
        let request = FundingRateRequest {
            symbol: Some(instrument.ticker.clone()),
            start_time_ms: None,
            end_time_ms: None,
            limit: Some(50),
        };
        let points = match connector.get_funding_rates(request).await {
            Ok(points) => points,
            Err(err) => {
                tracing::warn!(instrument_id, symbol = %instrument.ticker, error = %err, "Funding rate fetch failed");
                continue;
            }
        };

        for point in points {
            let Some(mark_price) = point.mark_price.filter(|price| *price > Decimal::ZERO) else {
                continue;
            };
            let funding_time_ms = point.funding_time_ms;
            let funding_rate = to_laravel_decimal(point.funding_rate);
            let mark_price = to_laravel_decimal(mark_price);
            db::query!(
                "INSERT INTO market_funding_rates (instrument_id, funding_time, funding_rate, mark_price)
                 VALUES ({instrument_id}, to_timestamp({funding_time_ms} / 1000.0), {funding_rate}, {mark_price})
                 ON CONFLICT (instrument_id, funding_time) DO NOTHING"
            )
            .statement()
            .await?;
            written += 1;
        }
    }

    Ok(written)
}

/// Fetches recent 5m open-interest history for every streaming Binance
/// instrument and upserts the snapshots.
pub async fn sync_open_interest(registry: &ConnectorRegistry) -> laravel::Result<usize> {
    let connector = registry.resolve(ExchangeProvider::BinanceFutures).map_err(to_error)?;
    let instruments = load_active_instruments().await?;

    let mut written = 0usize;
    for instrument in instruments {
        let instrument_id = instrument.id;
        let request = OpenInterestRequest {
            symbol: instrument.ticker.clone(),
            period: "5m".to_owned(),
            start_time_ms: None,
            end_time_ms: None,
            limit: Some(50),
        };
        let points = match connector.get_open_interest_hist(request).await {
            Ok(points) => points,
            Err(err) => {
                tracing::warn!(instrument_id, symbol = %instrument.ticker, error = %err, "Open interest fetch failed");
                continue;
            }
        };

        for point in points {
            let sampled_at_ms = point.timestamp_ms;
            let sum_open_interest = to_laravel_decimal(point.sum_open_interest);
            let sum_open_interest_val = to_laravel_decimal(point.sum_open_interest_value);
            db::query!(
                "INSERT INTO market_open_interest
                    (instrument_id, sampled_at, sum_open_interest, sum_open_interest_val)
                 VALUES ({instrument_id}, to_timestamp({sampled_at_ms} / 1000.0),
                         {sum_open_interest}, {sum_open_interest_val})
                 ON CONFLICT (instrument_id, sampled_at) DO NOTHING"
            )
            .statement()
            .await?;
            written += 1;
        }
    }

    Ok(written)
}

pub async fn record_issue(
    instrument_id: i32,
    tf: &str,
    issue_type: &str,
    start_time_ms: Option<i64>,
    end_time_ms: Option<i64>,
    detail: Option<&str>,
) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO market_data_issues
            (instrument_id, tf, issue_type, start_time, end_time, detail)
         VALUES ({instrument_id}, {tf}, {issue_type},
                 to_timestamp({start_time_ms} / 1000.0),
                 to_timestamp({end_time_ms} / 1000.0),
                 {detail})"
    )
    .statement()
    .await?;
    Ok(())
}

pub async fn list_funding_rates(
    instrument_id: Option<i32>,
    symbol: Option<&str>,
    limit: Option<i64>,
) -> laravel::Result<Vec<FundingRateDto>> {
    let limit = clamp_limit(limit);
    let symbol = symbol.map(|value| value.trim().to_ascii_uppercase());

    db::query!(
        "SELECT f.instrument_id, i.ticker,
                (EXTRACT(EPOCH FROM f.funding_time) * 1000)::bigint AS funding_time_ms,
                f.funding_rate, f.mark_price
         FROM market_funding_rates f
         JOIN instruments i ON i.id = f.instrument_id
         WHERE ({instrument_id}::int IS NULL OR f.instrument_id = {instrument_id})
           AND ({symbol}::text IS NULL OR i.ticker = {symbol})
         ORDER BY f.funding_time DESC
         LIMIT {limit}"
    )
    .select_as::<FundingRateDto>()
    .await
}

pub async fn list_open_interest(
    instrument_id: Option<i32>,
    symbol: Option<&str>,
    limit: Option<i64>,
) -> laravel::Result<Vec<OpenInterestDto>> {
    let limit = clamp_limit(limit);
    let symbol = symbol.map(|value| value.trim().to_ascii_uppercase());

    db::query!(
        "SELECT o.instrument_id, i.ticker,
                (EXTRACT(EPOCH FROM o.sampled_at) * 1000)::bigint AS sampled_at_ms,
                o.sum_open_interest, o.sum_open_interest_val
         FROM market_open_interest o
         JOIN instruments i ON i.id = o.instrument_id
         WHERE ({instrument_id}::int IS NULL OR o.instrument_id = {instrument_id})
           AND ({symbol}::text IS NULL OR i.ticker = {symbol})
         ORDER BY o.sampled_at DESC
         LIMIT {limit}"
    )
    .select_as::<OpenInterestDto>()
    .await
}

pub async fn list_issues(instrument_id: Option<i32>, limit: Option<i64>) -> laravel::Result<Vec<MarketDataIssueDto>> {
    let limit = clamp_limit(limit);

    db::query!(
        "SELECT d.id, d.instrument_id, i.ticker, d.tf, d.issue_type,
                (EXTRACT(EPOCH FROM d.start_time) * 1000)::bigint AS start_time_ms,
                (EXTRACT(EPOCH FROM d.end_time) * 1000)::bigint AS end_time_ms,
                d.detail,
                (EXTRACT(EPOCH FROM d.resolved_at) * 1000)::bigint AS resolved_at_ms,
                (EXTRACT(EPOCH FROM d.detected_at) * 1000)::bigint AS detected_at_ms
         FROM market_data_issues d
         JOIN instruments i ON i.id = d.instrument_id
         WHERE ({instrument_id}::int IS NULL OR d.instrument_id = {instrument_id})
         ORDER BY d.detected_at DESC, d.id DESC
         LIMIT {limit}"
    )
    .select_as::<MarketDataIssueDto>()
    .await
}

async fn load_active_instruments() -> laravel::Result<Vec<ActiveInstrument>> {
    let rows = db::query!(
        "SELECT i.id, i.ticker
         FROM instruments i
         JOIN exchanges e ON e.id = i.exchange_id
         WHERE e.code = 'BINANCE_FUTURES' AND i.is_active = TRUE AND i.is_streaming = TRUE
         ORDER BY i.id ASC"
    )
    .select()
    .await?;

    let mut instruments = Vec::with_capacity(rows.len());
    for row in rows {
        instruments.push(ActiveInstrument {
            id: row.try_get("id")?,
            ticker: row.try_get("ticker")?,
        });
    }
    Ok(instruments)
}

fn clamp_limit(limit: Option<i64>) -> i64 {
    limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
}

fn to_laravel_decimal(value: Decimal) -> LaravelDecimal {
    LaravelDecimal::from_str(&value.round_dp(8).to_string()).unwrap_or_default()
}

fn to_error(err: crate::exchange::errors::ExchangeError) -> laravel::Error {
    laravel::Error::msg(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::clamp_limit;

    #[test]
    fn limit_is_clamped_to_safe_range() {
        assert_eq!(clamp_limit(None), super::DEFAULT_LIMIT);
        assert_eq!(clamp_limit(Some(0)), 1);
        assert_eq!(clamp_limit(Some(10_000)), super::MAX_LIMIT);
    }
}
