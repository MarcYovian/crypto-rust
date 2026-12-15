# Architecture Decision Records (ADRs)

Immutable log of significant architectural decisions in `crypto-rust` following the [MADR](https://adr.github.io/madr/) convention. Read this index before proposing architectural refactors or introducing new infrastructure dependencies.

| ID | Status | Date | Title | Summary |
| :--- | :---: | :---: | :--- | :--- |
| [0001](0001-exchange-connector-laravel-rust.md) | Accepted | 2026-12-04 | `laravel-rust` & Pluggable 3-Layer Exchange Connector | Full-stack Rust rewrite with `ExchangeConnector` + `StreamAdapter` traits isolating Binance OpenAPI 3.0.2 quirks. |
| [0002](0002-crypto-vault-v2-non-custodial.md) | Accepted | 2026-12-04 | Non-Custodial `CryptoVault` v2 Envelope Encryption | Per-user PBKDF2 + HKDF + AES-256-GCM + `user_id` AAD + `zeroize` + mandatory `can_withdraw = FALSE`. |
| [0003](0003-axum-ws-hub-over-broadcast-channels.md) | Accepted | 2026-12-05 | Unified Axum `/ws` `CandlePubSubHub` over Broadcast Channels | Direct Axum `/ws` + Redis Pub/Sub hub replacing unused `src/routes/channels.rs` stub for low-latency chart & trade events. |
| [0004](0004-timescaledb-caggs-and-single-flight-hydration.md) | Accepted | 2026-12-05 | TimescaleDB Hypertable, 9 CAgGs & Single-Flight Hydration | Store 1m candles once in TimescaleDB, derive 9 higher timeframes via continuous aggregates, hydrate cold ranges under Redis lock. |
| [0005](0005-single-writer-lifecycle-fsm-and-redis-locks.md) | Accepted | 2026-12-07 | Single-Writer Lifecycle FSM & Distributed Redis Locks | Guard all trade state transitions with `SET NX EX` + Lua locks, deterministic `client_order_id`, and fail-closed `SL_PLACEMENT_FLATTEN`. |
| [0006](0006-dual-pk-strategy-and-encrypted-queue-envelopes.md) | Accepted | 2026-12-07 | Dual Primary Key Strategy & Encrypted Queue Envelopes | Keep `users.id BIGINT` for `laravel::auth`, use `UUID` PKs + composite tenant FKs for domain tables, and seal Telegram queue payloads. |
| [0007](0007-step-risk-sizing-daily-snapshot.md) | Accepted | 2026-12-15 | Step-Based Risk Sizing & Daily 00:00 UTC Snapshots | Add `risk_sizing_mode` (`PERCENT` \| `STEP`), `risk_balance_step`, and `risk:snapshot-equity` storing daily 00:00 UTC equity in `daily_risk_ledgers`. |
