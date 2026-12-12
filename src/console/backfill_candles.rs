use std::time::Duration;

use laravel::console::{Console, Shutdown, command};
use laravel::db;
use laravel::time::{Timestamp, ToSpan, ZonedDateTime};

use crate::services::binance_market_stream::{
    ActiveInstrument, KLINES_PAGE_LIMIT, fetch_klines_page, insert_candles_1m_ignore, load_active_binance_instruments,
    parse_rest_klines,
};
use crate::services::kline_aggregator::CandleBar;

/// Backfill historical 1m candles for active streaming Binance USD-M Futures instruments.
#[command("candles:backfill")]
pub async fn backfill_candles(
    /// Number of days of history to backfill from now.
    #[arg(long, default_value_t = 730)]
    days: u32,
    console: &mut Console,
) -> laravel::Result<()> {
    let shutdown = console.trap_shutdown()?;
    let instruments = load_active_binance_instruments(None).await?;

    if instruments.is_empty() {
        console.info("No active streaming Binance Futures instruments found.");
        return Ok(());
    }

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|err| laravel::Error::msg(err.to_string()))?;

    let mut total_instruments_processed = 0_u64;
    let mut total_instruments_skipped = 0_u64;
    let mut total_pages_fetched = 0_u64;
    let mut total_rows_inserted = 0_u64;

    for inst in &instruments {
        if shutdown.is_requested() {
            console.info("Shutdown requested; stopping backfill cleanly.");
            return Ok(());
        }

        let min_time = load_min_candle_time(inst.id).await?;
        let Some(range) = compute_backfill_range(laravel::now(), days, inst.onboard_date, min_time)? else {
            total_instruments_skipped += 1;
            console.info(format!(
                "[{}] Skipping backfill (existing history already covers target range).",
                inst.ticker
            ));
            continue;
        };

        console.info(format!(
            "[{}] Backfilling 1m candles from {} ms to {} ms...",
            inst.ticker, range.start_ms, range.end_ms
        ));

        match backfill_instrument(&client, inst, range, &shutdown).await? {
            BackfillOutcome::Interrupted {
                pages_fetched,
                rows_inserted,
            } => {
                console.info(format!(
                    "[{}] Shutdown requested during backward fill ({pages_fetched} pages, {rows_inserted} rows inserted); leaving first page unwritten to preserve contiguous MIN(time).",
                    inst.ticker
                ));
                return Ok(());
            }
            BackfillOutcome::Empty => {
                total_instruments_skipped += 1;
                console.info(format!(
                    "[{}] No closed 1m klines returned in target range.",
                    inst.ticker
                ));
            }
            BackfillOutcome::Completed {
                pages_fetched,
                rows_inserted,
            } => {
                total_instruments_processed += 1;
                total_pages_fetched += pages_fetched;
                total_rows_inserted += rows_inserted;
                console.success(format!(
                    "[{}] Backfill complete: {pages_fetched} pages fetched, {rows_inserted} rows inserted.",
                    inst.ticker
                ));
            }
        }
    }

    console.success(format!(
        "Backfill finished: {total_instruments_processed} instruments backfilled, {total_instruments_skipped} skipped, {total_pages_fetched} pages fetched, {total_rows_inserted} rows inserted."
    ));

    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackfillRange {
    pub start_ms: i64,
    pub end_ms: i64,
}

enum BackfillOutcome {
    Empty,
    Completed { pages_fetched: u64, rows_inserted: u64 },
    Interrupted { pages_fetched: u64, rows_inserted: u64 },
}

pub fn compute_backfill_range(
    now: ZonedDateTime,
    days: u32,
    onboard_date: Option<Timestamp>,
    min_time: Option<Timestamp>,
) -> laravel::Result<Option<BackfillRange>> {
    let lookback_dt = now
        .checked_sub(i64::from(days).days())
        .map_err(|err| laravel::Error::msg(format!("invalid backfill lookback days ({days}): {err}")))?;
    let lookback_ms = lookback_dt.timestamp().as_second().div_euclid(60) * 60 * 1_000;

    let target_start_ms = match onboard_date {
        Some(onboard) => lookback_ms.max(onboard.as_millisecond()),
        None => lookback_ms,
    };
    let target_end_ms = min_time.unwrap_or_else(|| now.timestamp()).as_millisecond();

    if target_start_ms >= target_end_ms {
        return Ok(None);
    }

    Ok(Some(BackfillRange {
        start_ms: target_start_ms,
        end_ms: target_end_ms,
    }))
}

async fn load_min_candle_time(instrument_id: i32) -> laravel::Result<Option<Timestamp>> {
    let Some(row) = db::query!("SELECT MIN(time) AS min_time FROM candles_1m WHERE instrument_id = {instrument_id}")
        .select_one()
        .await?
    else {
        return Ok(None);
    };

    row.try_get::<Option<Timestamp>>("min_time").map_err(Into::into)
}

async fn backfill_instrument(
    client: &reqwest::Client,
    inst: &ActiveInstrument,
    range: BackfillRange,
    shutdown: &Shutdown,
) -> laravel::Result<BackfillOutcome> {
    const WINDOW_MS: i64 = (KLINES_PAGE_LIMIT as i64) * 60_000;

    let query_end_ms = range.end_ms - 1;
    let first_raw = fetch_klines_page(client, &inst.ticker, range.start_ms, Some(query_end_ms)).await?;
    if first_raw.is_empty() {
        return Ok(BackfillOutcome::Empty);
    }

    let mut pages_fetched = 1_u64;
    let mut rows_inserted = 0_u64;

    let now_ms = laravel::now().timestamp().as_millisecond();
    let first_bars: Vec<CandleBar> = parse_rest_klines(&first_raw, now_ms)?
        .into_iter()
        .map(|item| item.bar)
        .collect();

    if first_raw.len() < KLINES_PAGE_LIMIT {
        if !first_bars.is_empty() {
            rows_inserted += insert_candles_1m_ignore(inst.id, &first_bars).await?;
        }
        return Ok(BackfillOutcome::Completed {
            pages_fetched,
            rows_inserted,
        });
    }

    // Hold `first_bars` in memory until backward fill finishes so `MIN(time)` stays contiguous on interruption.
    let resume_floor_ms = first_raw
        .last()
        .and_then(|row| row.first())
        .and_then(|val| val.as_i64())
        .map(|ms| ms + 1)
        .unwrap_or(range.start_ms);

    let mut cursor_end_ms = query_end_ms;
    while cursor_end_ms >= resume_floor_ms {
        if shutdown.is_requested() {
            return Ok(BackfillOutcome::Interrupted {
                pages_fetched,
                rows_inserted,
            });
        }

        let chunk_start_ms = resume_floor_ms.max(cursor_end_ms.saturating_sub(WINDOW_MS - 1));
        let raw_rows = fetch_klines_page(client, &inst.ticker, chunk_start_ms, Some(cursor_end_ms)).await?;
        pages_fetched += 1;

        if !raw_rows.is_empty() {
            let chunk_now_ms = laravel::now().timestamp().as_millisecond();
            let bars: Vec<CandleBar> = parse_rest_klines(&raw_rows, chunk_now_ms)?
                .into_iter()
                .map(|item| item.bar)
                .collect();
            if !bars.is_empty() {
                rows_inserted += insert_candles_1m_ignore(inst.id, &bars).await?;
            }
        }

        if chunk_start_ms <= resume_floor_ms {
            break;
        }
        cursor_end_ms = chunk_start_ms - 1;
    }

    if !first_bars.is_empty() {
        rows_inserted += insert_candles_1m_ignore(inst.id, &first_bars).await?;
    }

    Ok(BackfillOutcome::Completed {
        pages_fetched,
        rows_inserted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_now() -> ZonedDateTime {
        "2026-12-05T00:00:00Z[UTC]"
            .parse::<ZonedDateTime>()
            .expect("valid timestamp")
    }

    #[test]
    fn no_candles_without_onboard_date_uses_lookback_to_now() {
        let now = test_now();
        let expected_start_ms = now
            .checked_sub(730_i64.days())
            .unwrap()
            .timestamp()
            .as_second()
            .div_euclid(60)
            * 60
            * 1_000;
        let expected_end_ms = now.timestamp().as_millisecond();

        let range = compute_backfill_range(now, 730, None, None).unwrap();
        assert_eq!(
            range,
            Some(BackfillRange {
                start_ms: expected_start_ms,
                end_ms: expected_end_ms,
            })
        );
    }

    #[test]
    fn no_candles_clamps_start_to_newer_onboard_date() {
        let now = test_now();
        let onboard = now.checked_sub(30_i64.days()).unwrap().timestamp();

        let range = compute_backfill_range(now.clone(), 730, Some(onboard), None).unwrap();
        assert_eq!(
            range,
            Some(BackfillRange {
                start_ms: onboard.as_millisecond(),
                end_ms: now.timestamp().as_millisecond(),
            })
        );
    }

    #[test]
    fn no_candles_uses_lookback_when_onboard_date_is_older() {
        let now = test_now();
        let onboard = Timestamp::from_millisecond(1_600_000_000_000).expect("valid onboard");
        let expected_start_ms = now
            .checked_sub(730_i64.days())
            .unwrap()
            .timestamp()
            .as_second()
            .div_euclid(60)
            * 60
            * 1_000;

        let range = compute_backfill_range(now.clone(), 730, Some(onboard), None).unwrap();
        assert_eq!(
            range,
            Some(BackfillRange {
                start_ms: expected_start_ms,
                end_ms: now.timestamp().as_millisecond(),
            })
        );
    }

    #[test]
    fn existing_candles_uses_min_time_as_target_end() {
        let now = test_now();
        let min_time = now.checked_sub(10_i64.days()).unwrap().timestamp();
        let expected_start_ms = now
            .checked_sub(30_i64.days())
            .unwrap()
            .timestamp()
            .as_second()
            .div_euclid(60)
            * 60
            * 1_000;

        let range = compute_backfill_range(now, 30, None, Some(min_time)).unwrap();
        assert_eq!(
            range,
            Some(BackfillRange {
                start_ms: expected_start_ms,
                end_ms: min_time.as_millisecond(),
            })
        );
    }

    #[test]
    fn returns_none_when_min_time_is_at_or_before_target_start() {
        let now = test_now();
        let at_start = now.checked_sub(30_i64.days()).unwrap().timestamp();
        let before_start = now.checked_sub(31_i64.days()).unwrap().timestamp();

        assert_eq!(
            compute_backfill_range(now.clone(), 30, None, Some(at_start)).unwrap(),
            None
        );
        assert_eq!(compute_backfill_range(now, 30, None, Some(before_start)).unwrap(), None);
    }

    #[test]
    fn aligns_lookback_start_down_to_minute_boundary() {
        let now = "2026-12-05T12:34:45.789Z[UTC]"
            .parse::<ZonedDateTime>()
            .expect("valid timestamp");
        let expected_start = "2026-12-04T12:34:00Z[UTC]"
            .parse::<ZonedDateTime>()
            .expect("valid expected start")
            .timestamp()
            .as_millisecond();

        let range = compute_backfill_range(now.clone(), 1, None, None).unwrap();
        assert_eq!(
            range,
            Some(BackfillRange {
                start_ms: expected_start,
                end_ms: now.timestamp().as_millisecond(),
            })
        );
    }

    #[test]
    fn zero_days_with_aligned_now_returns_none() {
        let now = test_now();
        assert_eq!(compute_backfill_range(now, 0, None, None).unwrap(), None);
    }
}
