# ADR-0007: Step-Based Risk Sizing Using Daily 00:00 UTC Equity Snapshots

- **Status:** Accepted
- **Date:** 2026-12-15
- **Deciders:** Core Engineering

## Context

By default, position sizing computes trade risk from live `total_margin_balance * risk_per_trade_pct / 100`. When an account experiences a minor drawdown, the dollar risk per trade shrinks immediately with live equity. Some traders prefer fixed step-based risk tiers anchored to a daily balance snapshot so intraday drawdowns do not reduce trade size, while stepping up risk immediately once the next day's snapshot crosses into a higher multiple.

## Decision

1. **Extensible Mode Enum (`user_trading_profiles.risk_sizing_mode`):**
   - Store `risk_sizing_mode` (`'PERCENT'` | `'STEP'`, defaulting to `'PERCENT'`) alongside nullable `risk_balance_step` (`1.00..=1000000.00` USDT, required when `'STEP'`).
   - Using an enum string instead of a boolean leaves room for future sizing filters without schema rewrites.
2. **Reuse `daily_risk_ledgers.starting_equity` for 00:00 UTC Snapshots:**
   - A daily console command (`risk:snapshot-equity`, scheduled `.daily()` at 00:00 UTC) records `total_margin_balance` for every active `exchange_accounts` row via `risk::ensure_daily_equity_snapshot` (`INSERT ... ON CONFLICT DO NOTHING`, first writer wins).
   - Reusing `daily_risk_ledgers.starting_equity` avoids a redundant snapshot table and simultaneously improves accuracy for the rolling 24h circuit breaker.
   - If an account executes a `STEP` trade before the 00:00 UTC snapshot exists (e.g., newly linked mid-day), execution captures live `total_margin_balance` into `daily_risk_ledgers` via `ensure_daily_equity_snapshot` and locks that basis for the remainder of the UTC day.
3. **Pure Rounding Formula (`position_sizer::step_risk_basis`):**
   - Rounds the daily snapshot UP to the nearest multiple of `risk_balance_step`, then feeds the result into `compute_position_size(..., Some(basis))`.
   - Web, API, and Telegram all mutate settings via `settings::update_trading_profile` and execute via `execution::approve_and_execute_trade`.

## Consequences

- **Positive:** Identical risk calculation across Web and Telegram; race-safe daily lock via DB unique constraint + transaction; zero extra tables.
- **Negative:** Rounding up means actual dollar risk relative to current equity can exceed `risk_per_trade_pct` (e.g., `$100.01` with step `$100` and `2%` produces `$4` risk, ~4% of balance), which can bring a single trade closer to `daily_loss_limit_pct`.
