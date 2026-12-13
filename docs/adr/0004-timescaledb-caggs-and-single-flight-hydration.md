# ADR-0004: TimescaleDB Hypertable, 9 Continuous Aggregates & Single-Flight Hydration

- **Status:** Accepted
- **Date:** 2026-12-05
- **Deciders:** Core Engineering

## Context

The Obsidian Pro Charting Terminal (`/chart`) supports 10 timeframes (`1m`, `3m`, `5m`, `15m`, `30m`, `1h`, `2h`, `4h`, `1d`, `1w`), infinite-scroll historical lookback, and hundreds of Binance USD-M perpetual symbols. Pre-backfilling 2 years of candles for all 10 timeframes across all symbols would waste gigabytes of storage and trigger Binance REST rate limits, while aggregating raw ticks on every HTTP request would overload PostgreSQL.

## Decision

1. **Single Base Hypertable (`candles_1m`):** Store only 1-minute OHLCV candles in a TimescaleDB hypertable partitioned in 7-day chunks (`2026_12_05_000001_enable_timescaledb_and_chart_tables.rs`).
2. **9 Real-Time Continuous Aggregates:** Materialize `candles_3m`, `candles_5m`, `candles_15m`, `candles_30m`, `candles_1h`, `candles_2h`, `candles_4h`, `candles_1d`, and `candles_1w` with `materialized_only = false` and automated refresh policies (`2026_12_05_000001` & `2026_12_06_000001`), combining pre-aggregated history with real-time 1m tail data.
3. **On-Demand Single-Flight Hydration:** When `/api/v1/candles` serves a cold symbol or historical lookback range, `src/actions/candles.rs` acquires a Redis `candle_fetch:*` lock so only one request fetches from Binance `/fapi/v1/klines` while concurrent callers wait/read from DB.
4. **Live In-Progress Candle Merging:** `market_worker` (`src/services/kline_aggregator.rs`) maintains in-memory `MultiTfAggregator` state in Redis (`live:{SYMBOL}:{tf}`) for sub-minute visual updates without churning PostgreSQL writes.

## Consequences

- **Positive:** 10x lower write amplification vs storing 10 separate tables; instant cold-start on new symbols without pre-backfilling every Binance pair; zero thundering-herd REST bans.
- **Negative:** Requires `timescale/timescaledb:latest-pg17` with `shared_preload_libraries=timescaledb` in all environments (local, CI, production).
