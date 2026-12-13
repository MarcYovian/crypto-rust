# Local Development & Testing Guide

Step-by-step recipe for running `crypto-rust` locally, managing the database, and executing Rust, frontend, and Playwright E2E test suites.

---

## 1. Prerequisites

- **Recommended (Docker-first):** Docker Engine + Docker Compose v2.
- **Native (Optional):** Rust `1.99+` (Edition 2024), Node `22.18+`, PostgreSQL 17 with TimescaleDB extension, Redis 7.

---

## 2. Environment Setup

1. Copy `.env.example` to `.env`:
   ```bash
   cp .env.example .env
   ```
2. Populate required local values in `.env` (never commit `.env`):
   - `APP_KEY`: 32-byte base64 app key.
   - `VAULT_MASTER_KEY`: strong random secret for `CryptoVault` v2 (`APP_ENV=production` refuses to boot if empty).
   - `DATABASE_URL`: PostgreSQL/TimescaleDB DSN (in Docker: `postgres://...` pointing to service `postgres:5432`).
   - `REDIS_URL`: Redis DSN (in Docker: `redis://redis:6379`).
   - `EXCHANGE_CONNECTOR_DRIVER`: set to `mock` for offline/deterministic trading tests, or `binance` for live market/account calls.
   - Optional integrations: `TELEGRAM_BOT_TOKEN`, `TELEGRAM_WEBHOOK_SECRET`, `INTERNAL_API_TOKEN`, `BINANCE_FAPI_URL`, `BINANCE_SAPI_URL`.

---

## 3. Running the Docker Dev Stack

`docker-compose.yml` is production-first (`target: prod`). Always layer `docker-compose.dev.yml` for local development:

```bash
# Start core dev stack: app (8095 + Vite 5173), market_worker, scheduler, postgres, redis
docker compose -f docker-compose.yml -f docker-compose.dev.yml up -d --build

# Optional: also start background queue and autopilot daemons
docker compose -f docker-compose.yml -f docker-compose.dev.yml --profile workers up -d
```

### Initialize Database & Seed Data

```bash
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo run -- migrate
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo run -- db:seed
```

- Default seeded user: `test@example.com` / `password` (`database/seeders/mod.rs`).
- Web UI: `http://127.0.0.1:8095` (or `${APP_PORT}`).
- Health probes: `GET /up`, `GET /api/v1/health/live`, `GET /api/v1/health/ready`.

---

## 4. Useful Operational CLI Commands

Run inside `app` (`docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo run -- <cmd>`):

| Command | Purpose |
| :--- | :--- |
| `instruments:sync-binance-usdm` | Sync active perpetual USDT contracts from Binance `exchangeInfo` |
| `candles:backfill --days 730` | Contiguous backward historical 1m candle backfill |
| `market:sync-funding` | Snapshot current Binance USD-M funding rates |
| `market:sync-open-interest` | Snapshot current Binance USD-M open interest |
| `autopilot:reconcile` | One-shot reconciliation, pending approval expiry, and expired CB release |
| `route:list` | List all registered `laravel-rust` HTTP routes |

---

## 5. Verification & Test Suites

### Rust Unit & Integration Tests (23 Suites)

```bash
# Format & Clippy (matches CI)
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo fmt --check
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo clippy --all-targets -- -D warnings

# Run full suite (sets BINANCE_FAPI_URL="" like CI to keep tests deterministic)
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec -e BINANCE_FAPI_URL="" app cargo test

# Filter a single test suite
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app cargo test m3_qa_suite
```

### Frontend Typecheck, Lint & Build

```bash
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app npm run types:check
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app npm run check
docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app npm run build
```

### Playwright E2E Tests (`tests/e2e/`)

Requires the app running on `127.0.0.1:8095` with `EXCHANGE_CONNECTOR_DRIVER=mock`:

```bash
docker run --rm --network host \
  -v "$(pwd):/work" \
  -v crypto-rust_node_modules_cache:/work/node_modules \
  -w /work \
  mcr.microsoft.com/playwright:v1.50.0-noble \
  npm run test:e2e
```

### Documentation Gate

```bash
bash scripts/verify-docs.sh
```
