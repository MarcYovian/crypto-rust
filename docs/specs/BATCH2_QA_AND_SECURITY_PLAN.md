# [COMPLETED] Batch 2 Plan: QA Expansion, Remaining AppSec Hardening & CI Security Gates

- **Status**: `[COMPLETED]` (Historical sprint plan; implemented in codebase & `.github/workflows/ci.yml`)
- **Target Branch**: `feat/batch2-qa-and-security` (merged)
- **Prerequisite**: Batch 1 (`APPSEC-01` .. `APPSEC-06`) already merged in `development`
- **Goal**: Close all remaining Rust unit/integration test gaps, expand Playwright E2E coverage across `/chart`, `/trades`, `/profile`, and `/login`, resolve remaining `[MEDIUM]`/`[LOW]` AppSec findings (`APPSEC-07` .. `APPSEC-10`), and add automated CI security & E2E gates in `.github/workflows/ci.yml`.

---

## 1. Work Package Overview

| ID | Scope | Primary Files | Track |
| :--- | :--- | :--- | :---: |
| **B2-1** | Remaining AppSec Hardening (`APPSEC-07` .. `APPSEC-10`) & Heartbeat Key Fix | `src/app.rs`, `src/http/middleware/`, `src/exchange/connectors/binance/stream.rs`, `src/console/autopilot_run.rs`, `Dockerfile`, `docker-compose.yml` | BE / Sec |
| **B2-2** | Backend IDOR, Policy, Live `/ws`, & Telegram Parity Integration Tests | `tests/m3_qa_suite.rs`, `tests/credentials.rs`, `tests/risk.rs`, `tests/telegram.rs`, `tests/chart_api.rs` | BE / QA |
| **B2-3** | `/chart` WCAG `<h1>` Fix & Modular Playwright E2E Suite | `resources/js/pages/Chart/Index.tsx`, `tests/e2e/*.spec.ts` | FE / QA |
| **B2-4** | CI Security Gates (`cargo audit`, `npm audit`, `gitleaks`) & CI E2E Job | `.github/workflows/ci.yml` | DevOps / QA |

---

## 2. Detailed Proposed Changes

### B2-1: Remaining AppSec Hardening (`APPSEC-07` .. `APPSEC-10`) & Heartbeat Consistency

1. **Security Headers Middleware (`APPSEC-08`)**:
   - Add a lightweight response middleware in `src/http/middleware/` (registered in `src/app.rs`) injecting:
     - `X-Content-Type-Options: nosniff`
     - `X-Frame-Options: DENY`
     - `Referrer-Policy: strict-origin-when-cross-origin`
     - `Permissions-Policy: camera=(), microphone=(), geolocation=()`
   - Ensure CORS is restrictive (same-origin by default, no wildcard `Access-Control-Allow-Origin: *` on credentialed routes).

2. **Production Cookie & Startup Guards (`APPSEC-07`)**:
   - Document `SESSION_SECURE_COOKIE=true`, `APP_DEBUG=false`, `APP_ENV=production` in `.env.example` / `docs/CUTOVER_RUNBOOK.md`.
   - Add startup validation in release/production (`APP_ENV=production`) rejecting `EXCHANGE_CONNECTOR_DRIVER=mock` or missing `VAULT_MASTER_KEY`.

3. **Log Redaction & Upstream Error Hygiene (`APPSEC-09`)**:
   - Redact Binance `listenKey` values in `tracing` logs (`src/exchange/connectors/binance/stream.rs`, `src/console/autopilot_run.rs`) to masked prefix/suffix (`abcd...wxyz`).
   - Ensure upstream Binance error payloads returned to Telegram or web flash messages are sanitized (code + safe summary, no raw internal URLs/headers).

4. **Infrastructure Hygiene & Heartbeat Alignment (`APPSEC-10`)**:
   - Pin `Dockerfile` `FROM rust:1.100-trixie AS dev` (matching `debian:trixie-slim` prod base) instead of floating `rust:latest`.
   - Align Redis heartbeat key written by `src/console/autopilot_run.rs` with the key read by `src/http/handlers/dashboard.rs` (`worker:heartbeat` / `stream:mark_price:last`), and add a unit/integration test for stale `> 60s` downgrade on `/dashboard`.

---

### B2-2: Backend IDOR, Policy, Live `/ws`, & Telegram Integration Tests

1. **Signals & Trades IDOR + `401` Coverage (`tests/m3_qa_suite.rs`)**:
   - Add `401` unauthenticated checks for `GET /api/v1/signals`, `GET /api/v1/signals/{id}`, `POST /api/v1/signals/parse`, `GET /api/v1/trades`, `GET /api/v1/trades/{id}`, `POST /api/v1/trades/{id}/approve`, `POST /api/v1/trades/{id}/reject`, and `POST /api/v1/trades/{id}/emergency-close`.
   - Add `GET /api/v1/signals/{id}` tests: `200` owner, `404` invalid UUID, `404` cross-user (`SignalPolicy::view`).
   - Add cross-user `404` tests on `POST /api/v1/trades/{id}/approve`, `POST /api/v1/trades/{id}/reject`, `POST /api/v1/signals/parse` (with another user's `exchange_account_id`), and `POST /signals` (with another user's `exchange_account_id`).
   - Add HTTP-level concurrent double-click race test (`tokio::join!` on two `POST /api/v1/trades/{id}/approve` requests) asserting only 1 execution succeeds.

2. **Web Credential & Circuit-Breaker Cross-User Tests (`tests/credentials.rs`, `tests/risk.rs`)**:
   - Verify cross-user `404` on `POST /credentials/{id}/default`, `DELETE /credentials/{id}`, and `POST /risk/circuit-breaker-resets`.
   - Verify `409 BOT_PAUSED` on `POST /api/v1/risk/reset-circuit-breaker` when `is_bot_paused = true`.

3. **Telegram Profile Parity (`tests/telegram.rs`)**:
   - Add authenticated happy-path tests for `POST /profile/telegram/link-token` (`302` back with `flash.telegram_link_token` + Redis `tg:link:{token}`), `DELETE /profile/telegram` (DB deletion + `TELEGRAM_UNLINKED` audit log), and `DELETE /api/v1/users/telegram` (`200`).

4. **Live WebSocket `/ws` Isolation Test (`tests/chart_api.rs` or `tests/ws_live.rs`)**:
   - Bind ephemeral `TcpListener` with `app` router and connect via `tokio-tungstenite`:
     - Verify `subscribe` / `unsubscribe` for `candle:BTCUSDT:1m` and `ticker:BTCUSDT`.
     - Verify `MAX_SUBSCRIPTIONS = 64` cap returns error frame on the 65th subscription.
     - Verify private channel injection (`{"action":"subscribe","channel":"alert:user:999"}` or `trade:user:999`) is rejected.
     - Verify User A's socket never receives `alert:user:{user_b}` or `trade:user:{user_b}` frames.

---

### B2-3: `/chart` WCAG Fix & Modular Playwright E2E Suite

1. **WCAG `<h1>` Fix (`resources/js/pages/Chart/Index.tsx`)**:
   - Add `<h1 className="sr-only">Chart Terminal</h1>` inside `<main>` (or `TerminalShell`) so `/chart` passes WCAG 2.2 AA heading landmark checks.

2. **Expand Playwright E2E (`tests/e2e/`)**:
   - Keep `tests/e2e/crypto-rust-m5.spec.ts` green and add focused specs (or split cleanly):
     - **`tests/e2e/auth-and-profile.spec.ts`**:
       - Visit `/` -> `/login` (test invalid password error + 429 throttle alert + valid login) -> `/profile` (update display name, update password, generate Telegram link token UI) -> `/logout` -> verify `/dashboard` redirects to `/login`.
     - **`tests/e2e/chart-terminal.spec.ts`**:
       - Open `/chart?symbol=SOLUSDT` -> verify `SOLUSDT` is active (not `BTCUSDT`).
       - Open symbol search modal, search lowercase `wif`, select `WIFUSDT`, verify chart updates.
       - Switch timeframe (`1m` -> `1d`), add/toggle an indicator, verify `/chart` passes `assertSecurityAndWcag` (`<h1>` visible, 0 secret leaks, 0 `console.error`, 0 `pageerror`).
     - **`tests/e2e/trading-lifecycle.spec.ts`**:
       - Connect Mock exchange key -> submit valid signal on `/signals` -> navigate to `/trades/{id}` -> approve trade -> verify `REGULAR` / `ALGO_CONDITIONAL` order badges & `trade_events` timeline -> trigger Emergency Close modal -> update `/risk` settings.

---

### B2-4: CI Security & E2E Gates (`.github/workflows/ci.yml`)

1. **Add `security` job to `.github/workflows/ci.yml`**:
   - `gitleaks/gitleaks-action@v2` (secret scanning on commits/PRs).
   - `rustsec/audit-check@v2` (or `cargo install cargo-audit && cargo audit`) checking `Cargo.lock` for known CVEs.
   - `npm audit --audit-level=critical` checking `package-lock.json` (adjusted from `high` in `.github/workflows/ci.yml` due to dev-only `vgpu@0.6.0` advisory).
2. **Add `e2e` job to `.github/workflows/ci.yml`**:
   - Services: `timescale/timescaledb:latest-pg17` + `redis:7-alpine`.
   - Build frontend (`npm ci && npm run build`) and Rust binary (`cargo build --release` or reuse cache), run `migrate`, start server in background (`APP_ENV=local`, `EXCHANGE_CONNECTOR_DRIVER=mock`, `BINANCE_FAPI_URL=""`), wait for `GET /api/v1/health/live`, and execute `npx playwright test` (uploading `playwright-report/` artifact on failure).
   - Add `Security` (and optionally `E2E` for `main`) to branch protection required checks once verified green.

---

## 3. Execution Order for Next Session

1. Checkout `development`, pull latest (`git pull origin development`), and create `feat/batch2-qa-and-security`.
2. Run **B2-1** (AppSec hardening + heartbeat fix) and **B2-3a** (`Chart/Index.tsx` `<h1>` fix) in parallel.
3. Run **B2-2** (Rust integration & live `/ws` tests) and **B2-3b** (Playwright E2E specs) in parallel.
4. Run **B2-4** (`.github/workflows/ci.yml` security + E2E jobs).
5. Verify everything locally inside Docker dev container:
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.dev.yml exec -T app cargo test
   docker compose -f docker-compose.yml -f docker-compose.dev.yml exec -T app cargo check --all-targets
   docker compose -f docker-compose.yml -f docker-compose.dev.yml exec -T app npm run check
   docker compose -f docker-compose.yml -f docker-compose.dev.yml exec -T app npm run types:check
   docker run --rm --network host -v "$(pwd):/work" -v crypto-rust_node_modules_cache:/work/node_modules -w /work mcr.microsoft.com/playwright:v1.50.0-noble npm run test:e2e
   ```
6. Commit, push `feat/batch2-qa-and-security`, and open PR to `development`.
