# `crypto-rust`

Multi-tenant crypto futures trading, risk governance, non-custodial API vault, Telegram bot, and real-time **Obsidian Pro Charting Terminal (`/chart`)** built on **Laravel for Rust (`laravel-rust 0.1`)**, **TimescaleDB (PostgreSQL 17)**, **Redis 7**, **Inertia v3**, and **React 19**.

---

## Key Capabilities

- **Multi-Tenant Auth, Profile & Telegram Linking (`/login`, `/register`, `/profile`):** Session + CSRF authentication (`laravel::auth`), nullable email/password schema, Telegram linking (`/start <token>` / `/unlink` webhook with constant-time secret verification and encrypted `ProcessTelegramUpdate` queue payloads), and immutable audit logging (`trade_events` + `audit_logs` view).
- **Non-Custodial Cryptographic Vault (`/credentials`):** `CryptoVault` v2 (AES-256-GCM, PBKDF2-HMAC-SHA256 600k iterations, HKDF-SHA256 per-field subkeys, distinct 96-bit IVs, `user_id` AAD, `zeroize` memory scrubbing), mandatory `can_withdraw = FALSE` gate, and cryptographic key shredding.
- **Pluggable Exchange Layer & Live Balance/PnL (`/dashboard`, `/api/v1/exchanges/balance`):** 3-layer `ExchangeConnector` + `StreamAdapter` architecture (`BinanceFutures` OpenAPI 3.0.2 + deterministic `MockConnector`), live USDT balance, Gross & Net Realized PnL (`24h`/`7d`/`30d`), and live open positions (`ROE%`, entry/mark/liq prices).
- **Signal Parsing, Execution & 24/7 Autopilot (`/signals`, `/trades`, `autopilot:run`):** NFKC/regex signal parser with 1000x symbol alias resolution, Pre-Flight Anti-FOMO guard, dynamic equity risk position sizing clamped by `leverageBracket`, fail-closed protective Algo SL (`SL_PLACEMENT_FLATTEN`), and 50/30/20 TP ladder FSM guarded by Redis distributed locks.
- **Risk Governance & Circuit Breaker (`/risk`):** Per-user risk profiles (`user_trading_profiles`), `daily_risk_ledgers`, rolling 24h Redis Sorted Set loss tracking (`user_losses:{account_id}`), and distributed-locked manual circuit breaker resets.
- **Obsidian Pro Charting Terminal & Market Data (`/chart`, `/market-data`, `/ws`):** Full-viewport `TerminalShell` (`lightweight-charts 5`), 10 TimescaleDB timeframes (`candles_1m` + 9 continuous aggregates), 9 Web Worker indicators, 9 persisted `ISeriesPrimitive` drawings, multi-watchlists, price alerts, funding rates, open interest, and data-gap monitoring.

---

## Tech Stack

- **Backend:** Rust (Edition 2024, `rust-version = "1.99"`), `laravel-rust 0.1`, Tokio, Axum `0.8` (HTTP + `/ws`), `mimalloc`, `rust_decimal`, `aes-gcm`, `pbkdf2`, `hkdf`, `hmac`, `sha2`, `zeroize`, `tokio-tungstenite`, `reqwest`.
- **Frontend:** Inertia v3 (`@inertiajs/react ^3.8.0`), React `19.3`, TypeScript `5.9`, Tailwind CSS v4 (`@tailwindcss/vite ^4.3`), `lightweight-charts ^5.3.0`, Vite Plus (`1.8.0`).
- **Infrastructure:** TimescaleDB on PostgreSQL 17 (`timescale/timescaledb:latest-pg17`), Redis 7 (`redis:7-alpine`), Docker Compose (prod-first `docker-compose.yml` + dev override `docker-compose.dev.yml`).

---

## Quick Start (Docker Dev)

1. Copy `.env.example` to `.env` and set `APP_KEY`, `DATABASE_URL`, `REDIS_URL`, `VAULT_MASTER_KEY`, and optional `TELEGRAM_BOT_TOKEN` / `TELEGRAM_WEBHOOK_SECRET`.
2. Start the local dev stack (Vite+ HMR on `5173`, Rust `nodemon` on `8095`, plus `market_worker`, `scheduler`, `postgres`, `redis`):
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.dev.yml up -d --build
   ```
   *(Add `--profile workers` to also run `queue` and `autopilot` daemons locally.)*
3. Run database migrations and optional seed (`test@example.com` / `password`):
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo run -- migrate
   docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo run -- db:seed
   ```
4. Open `http://127.0.0.1:8095`.

For full setup details, native commands, and Playwright E2E instructions, see [docs/guides/local-dev.md](docs/guides/local-dev.md).

---

## Verification Commands

```bash
# Rust format, lint & integration/unit tests (23 suites)
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo fmt --check
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo clippy --all-targets -- -D warnings
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo test

# Frontend typecheck, lint & production build
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app npm run types:check
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app npm run check
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app npm run build

# Documentation integrity check
bash scripts/verify-docs.sh
```

---

## Documentation

Start at [docs/INDEX.md](docs/INDEX.md) for the complete documentation routing table. Key entry points:

- [AGENTS.md](AGENTS.md) - AI coding agent entry point (commands, invariants, doc map)
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) - C4 diagrams, module boundaries, runtime workers, and `/ws` + Redis topology
- [docs/GLOSSARY.md](docs/GLOSSARY.md) - Ubiquitous language mapping domain concepts to code symbols and DB tables
- [docs/contracts/schema.sql](docs/contracts/schema.sql) & [docs/contracts/openapi.yaml](docs/contracts/openapi.yaml) - Machine-readable DB & API contracts
- [docs/adr/README.md](docs/adr/README.md) - Architecture Decision Records (the "why" behind core technical choices)
- [docs/guides/local-dev.md](docs/guides/local-dev.md), [docs/guides/adding-a-feature.md](docs/guides/adding-a-feature.md), [docs/guides/cutover-runbook.md](docs/guides/cutover-runbook.md) - Developer & operational runbooks
- [DESIGN.md](DESIGN.md) - Obsidian Nebula UI & `/chart` design system
