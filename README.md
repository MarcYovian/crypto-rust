# `crypto-rust`

Multi-tenant crypto futures risk governance, non-custodial API vault, Telegram account linking, and real-time **Obsidian Pro Charting Terminal (`/chart`)** built on **Laravel for Rust (`laravel-rust`)**, **TimescaleDB (PostgreSQL 17)**, **Redis 7**, **Inertia v3**, and **React 19**.

---

## Overview

### Implemented Foundations & Features
- **Multi-Tenant Auth & Profile (`/login`, `/register`, `/profile`):** Session-based authentication (`laravel::auth`), nullable email/password schema supporting Telegram linking (`/start <token>` / `/unlink` webhook with constant-time secret verification and Redis replay guard), and audit logging (`trade_events` + `audit_logs` view).
- **Non-Custodial Cryptographic Vault (`/credentials`, `/api/v1/users/credentials`):** AES-256-GCM encryption (`CryptoVault`) with PBKDF2-HMAC-SHA256 (600,000 iterations), HKDF-SHA256 per-field subkeys, 32-byte random salts, distinct 96-bit IVs, per-field auth tags bound to `user_id` AAD, `SecretString` memory zeroization (`zeroize`), and cryptographic key shredding.
- **Risk Governance & Circuit Breaker (`/risk`, `/api/v1/risk/*`):** Per-user trading risk profiles (`user_trading_profiles`), daily risk ledgers (`daily_risk_ledgers`), rolling 24h Redis Sorted Set loss tracking (`user_losses:{id}`), and distributed-locked manual circuit breaker resets.
- **Live Active Exchange Balance & PnL (`/dashboard`, `GET /api/v1/exchanges/balance`):** Real-time USDT balance summary (`Wallet Balance`, `Available Balance`, `Margin Balance`, `Unrealized PnL`), dual **Gross & Net Realized PnL** (with/without `COMMISSION` + `FUNDING_FEE` across `24h`/`7d`/`30d` via Binance `/fapi/v1/income`, 15s Redis TTL cache + manual refresh), account switcher, and live open positions table (`ROE%`, entry/mark/liq prices).
- **Obsidian Pro Charting Terminal (`/chart`, `/ws`):**
  - Full-viewport `TerminalShell` (`100dvh`) with desktop & responsive mobile ergonomics (Tools Bottom Sheet, `Range` popover, slide-over drawers).
  - `lightweight-charts` canvas supporting 7 chart styles (`Candlestick`, `Hollow Candles`, `Heikin Ashi`, `OHLC Bars`, `Line`, `Area`, `Baseline`), Volume histogram, live candle countdown, UTC/locale timezone clock, PNG screenshot export, and fullscreen mode.
  - 10 TimescaleDB-backed timeframes (`candles_1m` hypertable + 9 continuous aggregates: `3m`, `5m`, `15m`, `30m`, `1h`, `2h`, `4h`, `1d`, `1w`) with infinite-scroll lookback and real-time Redis + WebSocket tick streaming.
  - 9 technical indicators (`EMA`, `SMA`, `RSI`, `MACD`, `BB`, `VWAP`, `ATR`, `STOCH`, `SUPERTREND`) with Web Worker calculation offload (`> 5000` bars) and on-canvas interactive legend.
  - 9 persisted `ISeriesPrimitive` drawing tools (`trendline`, `ray`, `hline`, `vline`, `fib_retracement`, `rectangle`, `long_position`, `short_position`, `text`) plus temporary `ruler`, magnet crosshair snap, and Undo/Redo history.
  - Multi-watchlist management, real-time 24h Ticker / Mark Price / Funding Rate / 52w Range Symbol Details, Price Alerts (`crossing_up`, `crossing_down`, `crossing`) with WebSocket toast + Telegram notifications, Bar Replay mode, and keyboard shortcuts.

### In Progress (Next Milestones)
- Production Binance USD-M Futures OpenAPI 3.0.2 execution connector, signal parser & Anti-FOMO guard, 2% dynamic position sizer, and 24/7 autopilot lifecycle daemon (tracked in [docs/WBS_AND_ROADMAP.md](docs/WBS_AND_ROADMAP.md)).

---

## Tech Stack

- **Backend:** Rust (Edition 2024, `rust-version = "1.99"`), `laravel-rust 0.1`, Tokio, Axum `0.8` (HTTP + `/ws`), `mimalloc`, `rust_decimal`, `aes-gcm`, `pbkdf2`, `hkdf`, `hmac`, `sha2`, `zeroize`, `tokio-tungstenite`, `reqwest`.
- **Frontend:** Inertia v3 (`@inertiajs/react ^3.8.0`), React `19.3`, TypeScript `5.9`, Tailwind CSS v4 (`@tailwindcss/vite 4.3`), `lightweight-charts ^5.3.0`, Vite Plus (`1.8.0`).
- **Database & Cache:** TimescaleDB on PostgreSQL 17 (`timescale/timescaledb:latest-pg17`), Redis 7 (`redis:7-alpine`).
- **Market Data Source:** Binance USD-M Futures (`wss://fstream.binance.com` kline/ticker/markPrice streams + `https://fapi.binance.com` REST exchangeInfo & klines).

---

## Docker Compose Setup

Production uses `docker-compose.yml` (`target: prod`). Local development uses `docker-compose.yml` + `docker-compose.dev.yml` (`target: dev`) with live bind-mounts, Vite+ HMR (`5173`), `nodemon` auto-restart for Rust (`8095`), and pre-built debug workers (`market_worker`, `scheduler`) without Cargo lock contention.

### Services (Dev: `docker compose -f docker-compose.yml -f docker-compose.dev.yml`)
| Service | Image / Target | Port | Purpose |
| :--- | :--- | :--- | :--- |
| `app` | `Dockerfile` (`dev`) | `127.0.0.1:${APP_PORT:-8095}:8000`, `5173` | Vite+ HMR + `nodemon` (`cargo run -- serve`) for Inertia v3 SPA, REST `/api/v1/*`, and `/ws` |
| `market_worker` | `Dockerfile` (`dev`) | Internal | Runs `/app/target/debug/crypto-rust market:ingest` (non-blocking Binance WS + 24h bg micro-backfill + dynamic `SUBSCRIBE` + alert evaluator) |
| `scheduler` | `Dockerfile` (`dev`) | Internal | Runs `/app/target/debug/crypto-rust schedule:work` (`market:sync-funding` hourly, `market:sync-open-interest` every 5m) |
| `postgres` | `timescale/timescaledb:latest-pg17` | Internal `5432` | PostgreSQL 17 + TimescaleDB hypertable & continuous aggregates |
| `redis` | `redis:7-alpine` | Internal `6379` | Live candle/ticker cache, Pub/Sub fan-out, single-flight locks, 24h loss sets |

*(Production worker services `queue` and `autopilot` are scoped to `profiles: ["workers"]` in `docker-compose.dev.yml`.)*

### Quick Start (Dev)
1. Copy `.env.example` to `.env` and configure `APP_KEY`, `DATABASE_URL`, `REDIS_URL`, `VAULT_MASTER_KEY`, and optional `TELEGRAM_BOT_TOKEN` / `TELEGRAM_WEBHOOK_SECRET`.
2. Start the dev stack:
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.dev.yml up -d --build
   ```
3. Run migrations and optional seed (`test@example.com` / `password`):
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo run -- migrate
   docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo run -- db:seed
   ```
4. Access the app at `http://127.0.0.1:8095` (or `${APP_PORT}`). Opening `/chart` or searching pairs (`?all=true`) automatically triggers lazy Binance pair sync and on-demand candle hydration + dynamic WS subscription.

---

## Key Commands

Execute project commands inside the `app` container (`docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app ...`):

```bash
# Database migrations & seed
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo run -- migrate
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo run -- db:seed

# Optional manual market data CLI commands (already automated lazily / via workers)
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo run -- instruments:sync-binance-usdm
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo run -- candles:backfill --days 730
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo run -- market:sync-funding
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo run -- market:sync-open-interest

# Rust verification
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo test
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo check --all-targets

# Frontend build, typecheck, lint & Playwright E2E
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app npm run build
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app npm run types:check
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app npm run check
docker run --rm --network host -v "$(pwd):/work" -v crypto-rust_node_modules_cache:/work/node_modules -w /work mcr.microsoft.com/playwright:v1.50.0-noble npm run test:e2e
```

---

## Documentation

- [Product Requirements Document (PRD)](docs/PRD.md)
- [System Architecture & Real-Time Pipeline](docs/ARCHITECTURE.md)
- [Data Model, TimescaleDB Schema & API Contract](docs/DATA_AND_API_SPEC.md)
- [WBS, Roadmap & Sprint Plan](docs/WBS_AND_ROADMAP.md)
- [ADR-001: Laravel for Rust & Pluggable Exchange Connector](docs/ADR-001-exchange-connector-laravel-rust.md)
- [Risk Register & Mitigation Plan](docs/RISK_REGISTER.md)
- [Obsidian Nebula Design System](DESIGN.md)
