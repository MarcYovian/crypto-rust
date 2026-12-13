# ADR-0006: Dual Primary Key Strategy & Encrypted Queue Envelopes

- **Status:** Accepted
- **Date:** 2026-12-07
- **Deciders:** Core Engineering & AppSec

## Context

Two structural security constraints emerged during the `laravel-rust` build:
1. `laravel::auth` and `sessions` expect `users.id` to be `BIGSERIAL` (`u64` / `BIGINT`), whereas exposing sequential integer IDs on public trading resources (`signals`, `trades`, `exchange_accounts`, `chart_layouts`, `watchlists`) increases enumeration and IDOR risk.
2. `laravel::queue` persists serialized job payloads in PostgreSQL (`jobs` and `failed_jobs`). Storing raw Telegram webhook JSON (containing user chat text, linking tokens, or `/start` payloads) in plaintext DB columns risks accidental secret leakage in `failed_jobs`.

## Decision

1. **Dual Primary Key + Composite Tenant Foreign Keys:**
   - Keep `users.id` as `BIGSERIAL` (`BIGINT`) for native compatibility with `laravel::auth` and `sessions`.
   - Use `UUID` primary keys on all domain tables (`exchange_accounts`, `signals`, `trades`, `orders`, `chart_layouts`, `watchlists`, `chart_drawings`, `price_alerts`).
   - Enforce tenant ownership at both the database layer (composite FKs such as `(exchange_account_id, user_id)` on `daily_risk_ledgers` and `(trade_id, user_id)` on `trade_events`) and the application layer (`#[policy]` structs returning `404` on cross-tenant access).
2. **Encrypted Queue Envelopes (`src/jobs/process_telegram_update.rs`):**
   - Seal incoming Telegram webhook payloads using `CryptoVault::encrypt_system_json` into `ProcessTelegramUpdate { sealed_update: String }` before dispatching to `jobs`, and decrypt inside the worker via `CryptoVault::decrypt_system_json`.

## Consequences

- **Positive:** Zero friction with `laravel::auth`; unguessable resource URLs (`/trades/{uuid}`); database-enforced tenant integrity; zero plaintext Telegram payloads in `jobs`/`failed_jobs`.
- **Negative:** Queue workers (`queue:work`) require `VAULT_MASTER_KEY` in their environment to decrypt `ProcessTelegramUpdate` jobs.
