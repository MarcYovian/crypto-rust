# Cutover, Testnet Soak & Migration Runbook - `crypto-rust`

- **Document Version:** 1.0.0
- **Status:** Operational Runbook (M5 Execution: `WBS-5.6` .. `WBS-5.8`)
- **Target Repository:** `/home/yann/apps/repos/crypto-rust`
- **Legacy Baseline:** `/home/yann/apps/repos/crypto-bot-v2`
- **Aligned References:** [WBS_AND_ROADMAP.md](./WBS_AND_ROADMAP.md) | [RISK_REGISTER.md](./RISK_REGISTER.md) | [PRD.md](./PRD.md) | [ARCHITECTURE.md](./ARCHITECTURE.md) | [DATA_AND_API_SPEC.md](./DATA_AND_API_SPEC.md) | [Dockerfile](../Dockerfile) | [docker-compose.yml](../docker-compose.yml)
- **Last Updated:** 2026-12-11

---

## 1. Execution Sequence & Hard Prerequisites

This runbook governs the final three verification and cutover stages of Milestone 5 (`M5`):
1. **WBS-5.6:** 48-Hour Binance Futures Testnet Soak Test
2. **WBS-5.7:** Parallel Shadow Run & Credential Re-Onboarding (`encryption_version = 2`)
3. **WBS-5.8:** Production Cutover (`Dockerfile --target prod`) & 24-Hour Post-Cutover Monitoring

```mermaid
flowchart LR
    Gate0["Pre-Soak Gate: WBS-5.1..5.5 Done + Global DoD Green"] --> WBS56["WBS-5.6: 48h Testnet Soak (20+ Cycles, 0 Naked, 0 -1021)"]
    WBS56 --> WBS57["WBS-5.7: Parallel Shadow Run (Parity vs v2) + Vault v2 Re-Onboarding"]
    WBS57 --> GoNoGo["Go/No-Go Sign-Off (RISK_REGISTER.md Sec 8)"]
    GoNoGo --> WBS58["WBS-5.8: Drain v2 -> Build prod -> Switch Webhook -> 24h Watch"]
    WBS58 -.->|"Abort Trigger"| Rollback["Controlled Rollback (< 2 min RTO)"]
```

### Pre-Entry Gate (Must Pass Before Starting WBS-5.6)
- `[ ]` `WBS-5.1` through `WBS-5.5` (including Playwright E2E and WCAG 2.2 AA audit) are complete.
- `[ ]` Global Engineering Gate in [WBS_AND_ROADMAP.md](./WBS_AND_ROADMAP.md) passes inside Docker:
  - `docker compose exec app cargo fmt --check` (`0` diffs)
  - `docker compose exec app cargo clippy --all-targets -- -D warnings` (`0` warnings)
  - `docker compose exec app cargo test` (`100%` pass)
  - `docker compose exec app npm run types:check` and `docker compose exec app npm run build` (`0` errors)
- `[ ]` `0` `f32`/`f64` usage in financial modules (`src/exchange/`, `src/services/position_sizer.rs`, `src/actions/`).

---

## 2. WBS-5.6: 48-Hour Binance Futures Testnet Soak Test

### 2.1 Objective & Risk Coverage
Validate continuous 48-hour stability across the full 7-container Docker stack against Binance Futures Testnet (`https://testnet.binancefuture.com`, `wss://stream.binancefuture.com`) under real network latency, WebSocket reconnects, `listenKey` renewals, and multi-stage TP/SL transitions.
- Mitigates: `RSK-EX-01` (split regular/algo reconciliation), `RSK-EX-02` (`dualSidePosition` CM-UM awareness), `RSK-EX-03` (`-2021` immediate trigger), `RSK-EX-04` (`-1021` retry timestamp), `RSK-EX-05` (rate limits), `RSK-FN-01`..`RSK-FN-05` (fail-closed SL, locks, stream resilience).

### 2.2 Full Docker Stack & Testnet Configuration
All 7 services defined in [docker-compose.yml](../docker-compose.yml) MUST run continuously for >= 48 hours:

| Service | Container Name | Runtime Command | Operational Role in Soak |
| :--- | :--- | :--- | :--- |
| `postgres` | `crypto_rust_postgres` | `timescale/timescaledb:latest-pg17` | Primary ACID store + TimescaleDB hypertable & CAGGs |
| `redis` | `crypto_rust_redis` | `redis:7-alpine --appendonly yes` | Locks (`SET NX EX`), `ticker:*`, rolling loss sets, heartbeats |
| `app` | `crypto_rust_app` | `cargo run -- serve --host 0.0.0.0 --port 8000` | Web UI, `/ws` Hub, REST API, webhooks, `/api/v1/internal/stream-events` |
| `market_worker` | `crypto_rust_market_worker` | `cargo run -- market:ingest` | Binance WS `@kline_1m`, `!ticker@arr`, `!markPrice@arr@1s`, Redis `ticker:*` |
| `queue` | `crypto_rust_queue` | `cargo run -- queue:work` | `ProcessTelegramUpdate` and async notification jobs |
| `autopilot` | `crypto_rust_autopilot` | `cargo run -- autopilot:run` | 5 Tokio tasks: mark-price scan, 5s entry poll, 60s reconcile, janitor, user stream |
| `scheduler` | `crypto_rust_scheduler` | `cargo run -- schedule:work` | Hourly `market:sync-funding` & 5m `market:sync-open-interest` |

#### Environment Setup (`.env` for Soak Test)
Verify the following keys before booting the soak stack:
```dotenv
APP_ENV=staging
APP_DEBUG=false
APP_KEY=<32+ byte secret or base64:...>
VAULT_MASTER_KEY=<unique 32+ byte testnet vault key>
VAULT_PBKDF2_ITERATIONS=600000

EXCHANGE_CONNECTOR_DRIVER=binance
BINANCE_FAPI_URL=https://fapi.binance.com
BINANCE_SAPI_URL=https://api.binance.com
BINANCE_TESTNET_FAPI_URL=https://testnet.binancefuture.com
BINANCE_WS_URL=wss://fstream.binance.com
BINANCE_TESTNET_WS_URL=wss://stream.binancefuture.com

AUTOPILOT_INTERVAL_MS=1000
AUTOPILOT_ENTRY_POLL_MS=5000
AUTOPILOT_RECONCILE_SECS=60
AUTOPILOT_JANITOR_SECS=30

TELEGRAM_BOT_TOKEN=<testnet-bot-token>
TELEGRAM_WEBHOOK_SECRET=<testnet-webhook-secret>
INTERNAL_API_TOKEN=<internal-token>
```

#### Boot & Warm-Up Sequence
1. Start backing stores and full stack:
   ```bash
   docker compose up -d --build
   docker compose ps
   ```
2. Run migrations, sync Binance USD-M instruments, and warm recent 1m candles:
   ```bash
   docker compose exec app cargo run -- migrate
   docker compose exec app cargo run -- instruments:sync-binance-usdm
   docker compose exec app cargo run -- candles:backfill --days 7
   ```
3. Verify health endpoints return `200 OK`:
   ```bash
   curl -sS http://127.0.0.1:8095/up
   curl -sS http://127.0.0.1:8095/api/v1/health/live
   curl -sS http://127.0.0.1:8095/api/v1/health/ready
   ```

#### Testnet Credential Onboarding Caveat
- **CRITICAL (`src/actions/telegram_bot.rs`):** The Telegram `Setup Exchange API` wizard currently sets `is_testnet: false` (mainnet). For `WBS-5.6`, you **MUST** onboard the Binance Futures Testnet API key via the Web Dashboard (`/credentials`) or `POST /api/v1/users/credentials` with `"is_testnet": true` and `"exchange_code": "BINANCE_FUTURES"`.
- **Verification Scope (`src/exchange/connectors/binance/connector.rs`):** When `is_testnet = true`, `BinanceConnector::verify_credentials()` queries `/fapi/v3/account` and `/fapi/v1/accountConfig` (`can_trade`) because Binance Testnet does not expose `/sapi/v1/account/apiRestrictions`. Withdrawal rejection (`403 WITHDRAWAL_PERMISSION_NOT_ALLOWED`) MUST still be validated separately via unit/contract tests (`WBS-2.8`) and live mainnet onboarding in `WBS-5.7`.
- **Testnet vs Mainnet Price Drift Note:** `market_worker` (`market:ingest`) streams public mainnet `wss://fstream.binance.com` into Redis `ticker:{SYMBOL}`. Select pairs whose testnet orderbook tracks mainnet closely (e.g., `BTCUSDT`, `ETHUSDT`), or ensure testnet mark price divergence does not cause unintended Anti-FOMO aborts during controlled soak scenarios. Note also that `deviation.rs` rejects cached quotes `>= 1500ms` old and falls back to `connector.get_mark_price()`, which queries `testnet.binancefuture.com` for `is_testnet = true` accounts.

### 2.3 Minimum 20-Cycle Soak Test Matrix
Execute at least **20 complete trade cycles** spread across the 48-hour window (minimum 1 cycle every 2-3 hours, including overnight hours to exercise `listenKey` 25-minute renewals and `< 24h` stream reconnects):

| Scenario Group | Min Cycles | Test Scope & Expected State Transitions | Verification Checkpoints |
| :--- | :---: | :--- | :--- |
| **1. Full `MARKET` 50/30/20 Lifecycle** | 4 | Both `LONG` & `SHORT`, including 1000x alias (`PEPE` -> `1000PEPEUSDT`). `PENDING_APPROVAL` -> `EXECUTING` -> `OPEN` -> `PARTIALLY_CLOSED` (TP1 + `BEP_SL`, TP2 + `TRAILING_SL`) -> `CLOSED` (`ALL_TARGETS_HIT`). | `orders` stores `ENTRY`/`TP_EXIT` as `REGULAR` and `SL`/`BEP_SL`/`TRAILING_SL` as `ALGO_CONDITIONAL` with `exchange_algo_id`; `parent_algo_order_id` links `SL -> BEP_SL -> TRAILING_SL`; `remaining_qty = 0`. |
| **2. `LIMIT` Entry (`deviation > +0.20%`)** | 3 | Signal priced > 0.20% from mark triggers `proposed_order_type = LIMIT`; `BinanceValidator::round_to_tick` applied to entry price; `WAITING_ENTRY` -> fill via `ORDER_TRADE_UPDATE` (and 1 cycle verified via 5s `poll_waiting_entries`) -> `OPEN` + immediate `ALGO_CONDITIONAL` SL. | Zero `-4014` (`PRICE_FILTER`) rejections; immediate Algo SL deployed within execution transaction on fill. |
| **3. `LIMIT` Cancel / Approval Expiry** | 2 | 1 cycle expires past 180s TTL (`EXPIRED` via `autopilot` janitor); 1 cycle manually canceled on testnet while `WAITING_ENTRY` (`ReconcileTask` / stream marks clean terminal state). | No orphan open orders left on Binance Testnet. |
| **4. TP1 -> BEP Relocation -> BEP Stop-Out** | 2 | Entry fills -> TP1 hits -> 50% market close + old `SL` canceled + `BEP_SL` placed (`entry +/- 0.08%`, tick-rounded) -> price pulls back to `BEP_SL` -> `ALGO_UPDATE` closes remaining 50% -> `SL_HIT`. | Audit event `TP1_HIT_BEP_MOVED` recorded; `ALGO_UPDATE` processed without false `CANCELED`. |
| **5. TP2 -> Trailing SL at TP1** | 2 | TP1 hits (`BEP_SL`) -> TP2 hits -> 30% closed + `BEP_SL` replaced by `TRAILING_SL` at `TP1` price -> remaining 20% exits via `TRAILING_SL` or `TP3`. | Audit event `TP2_HIT_TRAILING_MOVED` recorded; `remaining_qty` matches Binance `/fapi/v3/positionRisk`. |
| **6. Initial Stop-Loss (`SL`) Hit** | 3 | Adverse move triggers initial Algo `STOP_MARKET` -> `ALGO_UPDATE` transitions trade to `SL_HIT`, records fill in `order_fills`, updates `daily_risk_ledgers` and Redis `user_losses:{exchange_account_id}`. | Realized loss matches `(entry - fill) * qty - fees`; `0` orphan orders remain. |
| **7. Emergency Close (Web + API + Telegram)** | 2 | 1 cycle via Web `/trades/{id}/emergency-close` (or `POST /api/v1/trades/{id}/emergency-close`) and 1 cycle via Telegram `trade:close` -> `trade:confirm_close` -> `CLOSED` (`MANUAL_CLOSE`). | 100% position flattened (`reduceOnly=true`); parallel `allOpenOrders` + `algoOpenOrders` canceled. |
| **8. Circuit Breaker Trip & Reset** | 2 | Configure tight soak `daily_loss_limit_pct` (e.g., `1.00%`, `risk_per_trade_pct = 0.50%`) to trip CB after SLs. Verify `403 CIRCUIT_BREAKER_ACTIVE` blocks new approvals. Cycle A: manual reset via `POST /api/v1/risk/reset-circuit-breaker` (`confirm: true` -> `CIRCUIT_BREAKER_RESET`). Cycle B: 24h expiry auto-unlock via janitor (`CIRCUIT_BREAKER_AUTO_UNLOCKED`). | `exchange_accounts.circuit_breaker_status` flips `NORMAL -> LOCKED -> NORMAL`; Redis `cb_lock:{account_id}` cleared on reset/unlock. |

#### Mid-Soak Resilience Drills (Execute Between T+12h and T+36h)
1. **Double-Click Approval Concurrency Drill:** Fire two parallel `POST /api/v1/trades/{id}/approve` requests for the same `PENDING_APPROVAL` trade -> one succeeds, the second returns `409 DUPLICATE_ACTION_IN_PROGRESS` (`lock:trade:approval:{user}:{trade}`). Verify `0` duplicate orders on Binance Testnet.
2. **Autopilot Restart Recovery Drill:** Run `docker compose restart autopilot` while at least 1 `OPEN` trade exists. Verify `UserStreamSupervisorTask` re-creates `listenKey`, reconnects `< 3s`, and `ReconcileTask` (`60s`) does NOT falsely cancel or duplicate the active `ALGO_CONDITIONAL` SL.
3. **One-Shot Reconcile CLI Drill:** Run `docker compose exec app cargo run -- autopilot:reconcile` and confirm exit code `0` with accurate summary counts.
4. **Telegram Secret Purge Timing Check (via Testnet Bot):** Trigger `/start` and inspect `telegram_bot` log telemetry if testing secret deletion latency (`purge_ms < 500 ms`).

### 2.4 Soak Telemetry Inspection Commands (Run at T+0h, T+12h, T+24h, T+36h, T+48h)
```bash
# 1. Container uptime and restart counts (expect 0 unexpected restarts)
docker compose ps
docker inspect --format '{{.Name}} restarts={{.RestartCount}} status={{.State.Status}}' \
  crypto_rust_app crypto_rust_market_worker crypto_rust_queue crypto_rust_autopilot crypto_rust_scheduler

# 2. Scan logs for critical Binance error codes & secret leaks (expect empty output for -1021 / plaintext)
docker compose logs --since 12h app autopilot queue market_worker | \
  grep -E "(-1021|-2021|-4067|-4068|-5047|TimestampOutOfWindow|RateLimited|418|429|listenKey|SL_PLACEMENT_FLATTEN|RECONCILED_MISSING_STOP|PROTECTIVE_SL_RESTORED)" || true

# 3. Verify Redis worker heartbeats & live market cache
docker compose exec redis redis-cli MGET worker:heartbeat:autopilot worker:heartbeat:autopilot:reconcile worker:heartbeat:autopilot:janitor stream:mark_price:last
docker compose exec redis redis-cli GET ticker:BTCUSDT

# 4. PostgreSQL audit queries (run inside postgres container)
docker compose exec postgres psql -U postgres -d crypto_rust -c "
SELECT status, exit_reason, COUNT(*) AS cnt
FROM trades
GROUP BY status, exit_reason
ORDER BY cnt DESC;"

docker compose exec postgres psql -U postgres -d crypto_rust -c "
SELECT event_type, COUNT(*) AS cnt
FROM trade_events
WHERE created_at >= NOW() - INTERVAL '48 hours'
GROUP BY event_type
ORDER BY cnt DESC;"

# Check for any OPEN/PARTIALLY_CLOSED trade lacking an active protective order (must return 0 rows)
docker compose exec postgres psql -U postgres -d crypto_rust -c "
SELECT t.id, t.status, t.remaining_qty, t.current_stop_loss
FROM trades t
WHERE t.status IN ('OPEN', 'PARTIALLY_CLOSED')
  AND NOT EXISTS (
    SELECT 1 FROM orders o
    WHERE o.trade_id = t.id
      AND o.purpose IN ('SL', 'BEP_SL', 'TRAILING_SL')
      AND o.status IN ('NEW', 'PARTIALLY_FILLED', 'TRIGGERED')
  );"

# Check failed_jobs table (must be 0)
docker compose exec postgres psql -U postgres -d crypto_rust -c "SELECT COUNT(*) AS failed_jobs FROM failed_jobs;"
```

### 2.5 WBS-5.6 Exit Gates (Hard Pass/Fail Criteria)
Soak test is marked `[DONE]` ONLY when **all** gates pass after 48 continuous hours:
- `[ ]` **Cycle Volume:** `>= 20` completed trade cycles across all 8 matrix categories.
- `[ ]` **Zero Naked Positions:** `0` instances of an `OPEN` or `PARTIALLY_CLOSED` trade without an active `ALGO_CONDITIONAL` protective stop (or immediate fail-closed `SL_PLACEMENT_FLATTEN`).
- `[ ]` **Zero False Reconcile SL:** `0` spurious SL re-placements (`PROTECTIVE_SL_RESTORED`) or duplicate active `ALGO_CONDITIONAL` stop orders caused by missing `/fapi/v1/openAlgoOrders` visibility.
- `[ ]` **Zero `-1021` Errors:** `0` occurrences of `-1021` (`TimestampOutOfWindow`) in `app` or `autopilot` logs over the full 48 hours.
- `[ ]` **Stream & `listenKey` Stability:** `UserStreamSupervisorTask` `listenKey` 25-minute keep-alive and WebSocket recovery stable `> 48 hours` with `0` permanent stream deaths and reconnects `< 3s`.
- `[ ]` **Zero Secret Exposure & Clean Queue:** `0` plaintext API secrets in logs/DOM, `0` rows in `failed_jobs`, and `X-MBX-USED-WEIGHT-1M` stayed below `75%` (`1800`).

---

## 3. WBS-5.7: Parallel Shadow Run & Credential Re-Onboarding (`encryption_version = 2`)

### 3.1 Parallel Shadow Run Procedure (`RSK-MG-01` & `RSK-MG-02`)
Run `crypto-rust` in parallel against `crypto-bot-v2` for **3 to 5 days** (or at least **100 live VIP signals**) to verify functional parity before cutover.

#### Shadow Isolation Rules (Zero Double-Execution Guarantee)
- **STRICT PROHIBITION:** `crypto-rust` MUST NOT hold active `crypto-bot-v2` mainnet API credentials or run `autopilot` against a live `crypto-bot-v2` account during shadow mode.
- **Recommended Shadow Topology:**
  - Replay or mirror incoming VIP signal text to `crypto-rust` via `POST /api/v1/signals/parse` with `"create_trade": false` (or `create_trade: true` into `PENDING_APPROVAL` on a testnet-linked shadow account, never approved on mainnet).
  - For full sizing parity including `totalMarginBalance`, `availableBalance`, and `leverageBracket`, bind the shadow run to a dedicated Binance Testnet account (or read-only diagnostic check without calling `approve`).

#### Side-by-Side Parity Comparison Checklist
For every sampled signal `i` (`N >= 100`), log and compare `crypto-bot-v2` vs `crypto-rust`:

| Parity Dimension | What to Compare | Expected Behavior in `crypto-rust` | Allowed / Expected Divergence vs v2 |
| :--- | :--- | :--- | :--- |
| **1. Signal Parsing (`signal_parser.rs`)** | `symbol`, `side`, `entry_min`, `entry_max`, `entry_target`, `stop_loss`, `tp1..tp3`, `leverage`, `validation_status` | Deterministic NFKC cleanup; 1000x alias (`PEPE` -> `1000PEPEUSDT`, `SHIB`, `FLOKI`); SL distance `0.10%..15.00%`; `LONG` / `SHORT` price hierarchy. | Expected improvement if v2 failed on Unicode dashes/zero-width chars or missed 1000x alias mapping. |
| **2. Deviation & Order Type (`deviation.rs`)** | `live_price_at_parse`, `price_deviation_pct`, `proposed_order_type` (`MARKET` vs `LIMIT`) | `LIMIT` if adverse deviation `> +0.20%`; `MARKET` if `<= +0.20%` or live price inside `[entry_min, entry_max]`. | Expected improvement on `LIMIT` entry price tick rounding (`BinanceValidator::round_to_tick` was missing in v2). |
| **3. Position Sizing (`position_sizer.rs`)** | `risk_amount_usdt`, `lot_size`, `effective_leverage`, `required_margin` | `rust_decimal` fixed-point `floor_to_step(equity * risk_pct / 100 / \|entry - SL\|)`, clamped to authenticated `GET /fapi/v1/leverageBracket`. | Expected improvement because v2 called `leverageBracket` unauthenticated (failing silently) and used `float` arithmetic. |
| **4. Parser Latency (`NFR-PERF-01`)** | `parse` span duration | P95 `< 10 ms`. | Significantly faster than Python v2. |

- **Parity Acceptance Threshold:** Unexplained divergence rate MUST be **`< 1.0%`** across the `>= 100` signal sample. Any unexplained parser or sizing regression MUST be added as a fixture in `cargo test` and resolved before proceeding to `WBS-5.8`.

### 3.2 Historical Data & Schema Transition (`RSK-MG-04`)
Because `crypto-bot-v2` (PostgreSQL 16) stored combined GCM auth tags without per-field IVs/tags and used UUID user IDs rather than `users.id BIGINT` AAD binding:
1. **No Blind Ciphertext Migration:** Do **NOT** copy or transform v1 credential ciphertexts into `exchange_credential_secrets`. All active tenants MUST perform a clean re-onboarding into `crypto-rust` (`encryption_version = 2`).
2. **Legacy Archive Retention:** Capture a full encrypted `pg_dump` backup of `crypto-bot-v2` PostgreSQL 16 prior to cutover and retain a read-only archive instance/dump for at least **30 days** for historical PnL and audit inquiries.
3. **Optional Non-Secret Audit Backfill:** Historical `signals`, `trades`, and `daily_risk_ledgers` (if imported for reporting) MUST be migrated via a verified ETL script mapping `telegram_user_id` -> `users.id` (`user_telegram_identities`) while keeping `exchange_credential_secrets` cleanly populated only by v2 re-onboarding.

### 3.3 Zero-Custodial API Key Re-Onboarding Checklist (`CryptoVault` v2)

#### Cryptographic Invariants Verified in `src/services/crypto_vault.rs` & PostgreSQL 17
- Key derivation: `PBKDF2-HMAC-SHA256` (`VAULT_PBKDF2_ITERATIONS=600000`) + 32-byte random `key_salt` + `HKDF-SHA256` per field (`api_key`, `api_secret`, `passphrase`).
- Encryption: `AES-256-GCM` with distinct 96-bit IVs (`chk_secrets_distinct_ivs`), separated per-field 16-byte GCM auth tags (`api_key_auth_tag`, `api_secret_auth_tag`, `passphrase_auth_tag`), and AAD bound to `user:{users.id}`.
- Schema version: `encryption_version = 2` (`CHECK (encryption_version >= 2)`).
- Memory hygiene: `SecretString` wraps `Zeroizing<String>` and implements `Debug` -> `"[REDACTED]"`.

#### Production Vault Pre-Flight
- `[ ]` Generate a fresh, unique production `VAULT_MASTER_KEY` (>= 32 random bytes, e.g., `base64:<44-char>` from CSPRNG) stored exclusively in the production `.env` (permissions `0600`, never committed to Git).
- `[ ]` Confirm `VAULT_PBKDF2_ITERATIONS=600000` in production `.env`.

#### Per-Tenant Re-Onboarding Execution Checklist
- `[ ]` **Step 1 - Tenant Identity Ready:** Tenant registers on Web Dashboard (`/register`) or sends `/start` to the Telegram bot (optional link via `/profile` -> `POST /profile/telegram/link-token` -> `/start <token>`).
- `[ ]` **Step 2 - Non-Custodial Binance API Key Configuration:** Tenant creates or audits their Binance USD-M Futures API Key in Binance API Management:
  - `Enable Reading`: **ON**
  - `Enable Futures`: **ON**
  - `Enable Withdrawals`: **OFF** (`enableWithdrawals == false` required)
  - IP Access Restriction: Whitelist the production server outbound IP(s).
- `[ ]` **Step 3 - Submit Credentials (Prefer Web HTTPS `/credentials`):**
  - **Path A (Web Dashboard `/credentials`, Recommended):** Enter `label`, select `BINANCE_FUTURES`, keep `Testnet` **unchecked** (`is_testnet = false`), set `Default` (`is_default = true`), paste `api_key` & `api_secret`, submit.
  - **Path B (Telegram Zero-Slash Bot):** Tap `🔑 Setup Exchange API` -> send API Key -> verify `tg::delete_message` deletes user message `< 500 ms` -> send API Secret -> verify `deleteMessage < 500 ms` -> receive confirmation (`is_testnet = false` by default).
- `[ ]` **Step 4 - Live Non-Custodial Gate Verification:**
  - Confirm `verify_credentials()` passes `/sapi/v1/account/apiRestrictions` (`enableWithdrawals == false`, `enableFutures == true`), `/fapi/v3/account` (`can_trade == true`), and `/fapi/v1/accountConfig` (`position_mode` synced as `ONE_WAY` or `HEDGE`).
  - Confirm a negative test key with withdrawal permissions enabled (in pre-cutover verification) is rejected with HTTP `403 WITHDRAWAL_PERMISSION_NOT_ALLOWED`.
- `[ ]` **Step 5 - Database & Redaction Verification:**
  ```sql
  SELECT ea.id, ea.user_id, ea.is_testnet, ea.permissions_verified, ea.can_trade, ea.can_withdraw,
         ea.position_mode, ecs.api_key_masked, ecs.encryption_version,
         (ecs.api_key_iv <> ecs.api_secret_iv) AS distinct_ivs,
         length(ecs.key_salt) > 0 AS has_salt
  FROM exchange_accounts ea
  JOIN exchange_credential_secrets ecs ON ecs.exchange_account_id = ea.id
  ORDER BY ea.created_at DESC;
  ```
  - Expected: `can_withdraw = false`, `permissions_verified = true`, `encryption_version = 2`, `distinct_ivs = true`, `has_salt = true`.
  - Confirm `CREDENTIAL_ADDED` event exists in `trade_events` and zero plaintext key/secret strings appear in `docker compose logs`.

---

## 4. WBS-5.8: Production Cutover & 24-Hour Post-Cutover Monitoring

### 4.1 Pre-Cutover Go / No-Go Checklist (Mandatory Sign-Off)
Aligned with [RISK_REGISTER.md Section 8](./RISK_REGISTER.md#8-pre-cutover-go--no-go-checklist-crypto-bot-v2---crypto-rust). Production cutover is **FORBIDDEN** until every box is `[x]`:

- `[ ]` **Zero OpenAPI 3.0.2 Gaps:** Contract test suite (`WBS-2.8`) passes `100%` (`/fapi/v3/*`, `accountConfig`, `x-www-form-urlencoded`, per-retry HMAC, unsigned `listenKey`, parallel `openOrders` + `openAlgoOrders`, signed `leverageBracket`, `-2021`/`-4067`/`-4068`/`-5047`).
- `[ ]` **Fault-Injection & Financial Safety Verified:** `MockConnector` suite (`WBS-3.8`) verifies `0` naked positions when Algo SL fails, `0` duplicate orders under concurrent approvals, and `0` `f64` in financial paths.
- `[ ]` **Web E2E & Accessibility Passed (`WBS-5.5`):** Playwright E2E suite passes `100%`, WCAG 2.2 AA clean, `0` secrets exposed in DOM or Inertia props.
- `[ ]` **48-Hour Testnet Soak Test Passed (`WBS-5.6`):** `>= 20` full trade cycles, `0` naked positions, `0` false reconcile SL, `0` `-1021`, `listenKey` keep-alive stable `> 48h`.
- `[ ]` **Shadow Run & Vault v2 Ready (`WBS-5.7`):** Parity `< 1%` unexplained mismatch vs `crypto-bot-v2`; target tenants re-onboarded with `encryption_version = 2` and `can_withdraw = false`.
- `[ ]` **`prod` Multi-Stage Image Verified:** `docker build --target prod` (`debian:trixie-slim`, non-root `appuser` UID 1000) builds cleanly and boots `serve`, `market:ingest`, `queue:work`, `autopilot:run`, `schedule:work`.
- `[ ]` **Production `.env` Hardening Applied:** `APP_ENV=production`, `APP_DEBUG=false`, `SESSION_SECURE_COOKIE=true`, `EXCHANGE_CONNECTOR_DRIVER=binance`, and non-empty `VAULT_MASTER_KEY` verified (startup guard rejects `mock` driver or empty `VAULT_MASTER_KEY` when `APP_ENV=production`).
- `[ ]` **Backups & Rollback Script Staged:** `crypto-bot-v2` PG 16 backup and `crypto-rust` PG 17 snapshot verified; rollback `setWebhook` command and Cloudflare Tunnel target ready (`< 2 min` RTO).
- `[ ]` **Maintenance Window Confirmed:** Low-volatility window (weekend / early Asia session) confirmed with operators on standby.

### 4.2 Building & Deploying `Dockerfile --target prod` (`debian:trixie-slim`, `appuser`)

#### 1. Dockerfile Stage Contract ([Dockerfile](../Dockerfile))
- `builder` stage installs JS dependencies (`npm ci`), builds Vite Plus + Inertia v3 assets (`npm run build`), and compiles release binary (`cargo build --release` -> `/app/target/release/crypto-rust`).
- `prod` stage uses `debian:trixie-slim` (matching `rust:1.100-trixie` Debian 13 trixie `glibc`), installs only `ca-certificates`, `curl`, `libpq5`, `libssl3t64`, creates non-root `appuser` (UID `1000`), sets `USER appuser`, copies `/app/crypto-rust`, `/app/public`, and `/app/resources`, and runs `/app/crypto-rust serve --host 0.0.0.0 --port 8000`.

#### 1b. Production Environment Hardening (`.env`)
Verify these mandatory production flags before starting `prod` containers:
```dotenv
APP_ENV=production
APP_DEBUG=false
APP_URL=https://<prod-domain>
SESSION_SECURE_COOKIE=true
EXCHANGE_CONNECTOR_DRIVER=binance
VAULT_MASTER_KEY=<unique 32+ byte production vault key>
```
Startup validation in `src/app.rs` aborts boot if `APP_ENV=production` is paired with `EXCHANGE_CONNECTOR_DRIVER=mock` or a missing/empty `VAULT_MASTER_KEY`.

#### 2. Production Compose Configuration Note
Because [docker-compose.yml](../docker-compose.yml) defines `target: dev` and `command: ["cargo", "run", "--", "..."]` (whereas the `prod` image contains only `/app/crypto-rust` without `cargo` or source trees), deploy using a production override file (e.g., `docker-compose.prod.yml`) that switches `build.target: prod`, removes source bind-mount `.:/app`, and invokes the compiled binary directly:
- `app`: `["/app/crypto-rust", "serve", "--host", "0.0.0.0", "--port", "8000"]`
- `market_worker`: `["/app/crypto-rust", "market:ingest"]`
- `queue`: `["/app/crypto-rust", "queue:work"]`
- `autopilot`: `["/app/crypto-rust", "autopilot:run"]`
- `scheduler`: `["/app/crypto-rust", "schedule:work"]`

#### 3. Build & Staged Boot Sequence (Keep `autopilot` Stopped Until Drain Completes)
```bash
# Step 1: Build the production multi-stage image
docker compose -f docker-compose.yml -f docker-compose.prod.yml build

# Step 2: Verify non-root runtime user (must output uid=1000(appuser)) and binary presence
docker compose -f docker-compose.yml -f docker-compose.prod.yml run --rm --no-deps app id
docker compose -f docker-compose.yml -f docker-compose.prod.yml run --rm --no-deps app ls -la /app/crypto-rust /app/public /app/resources

# Step 3: Start Postgres & Redis, run migrations & instrument sync
docker compose -f docker-compose.yml -f docker-compose.prod.yml up -d postgres redis
docker compose -f docker-compose.yml -f docker-compose.prod.yml run --rm app /app/crypto-rust migrate
docker compose -f docker-compose.yml -f docker-compose.prod.yml run --rm app /app/crypto-rust instruments:sync-binance-usdm
docker compose -f docker-compose.yml -f docker-compose.prod.yml run --rm app /app/crypto-rust candles:backfill --days 30

# Step 4: Start app, market_worker, queue, and scheduler (HOLD autopilot until v2 drain completes)
docker compose -f docker-compose.yml -f docker-compose.prod.yml up -d app market_worker queue scheduler

# Step 5: Verify health probes
curl -fsS http://127.0.0.1:8095/up
curl -fsS http://127.0.0.1:8095/api/v1/health/live
curl -fsS http://127.0.0.1:8095/api/v1/health/ready
```

### 4.3 Controlled Drain & Handoff of Open Positions from `crypto-bot-v2` (`RSK-MG-02`)
**Invariant:** `crypto-bot-v2` and `crypto-rust` (`autopilot`) MUST NEVER manage the same Binance Futures mainnet account concurrently.

#### Standard Procedure: Clean Drain Cutover (Preferred)
1. **`T - 24h .. T - 12h` (Freeze New Entries on v2):**
   - Pause new signal parsing/approvals in `crypto-bot-v2` while allowing v2 workers to manage existing open positions through TP1/TP2/TP3/SL exits.
2. **`T - 30m` (Verify Zero Open Exposure):**
   - Check `crypto-bot-v2` active trades table AND query Binance Futures directly (`GET /fapi/v3/positionRisk`, `GET /fapi/v1/openOrders`, `GET /fapi/v1/openAlgoOrders`) for all migrating accounts.
   - Confirm `positionAmt == 0` and open order count == `0`. Any residual dust or long-duration swing position is manually closed by the trader prior to cutover.
3. **`T - 15m` (Full Stop & Archive of `crypto-bot-v2`):**
   - Take final `pg_dump` backup of `crypto-bot-v2` PostgreSQL 16.
   - Stop all `crypto-bot-v2` containers (`docker compose down` in `/home/yann/apps/repos/crypto-bot-v2`) so `restart: unless-stopped` cannot resurrect v2 workers on reboot.
   - Verify zero `crypto-bot-v2` processes remain running (`docker ps | grep crypto-bot-v2` returns empty).

#### Contingency Procedure: Controlled Handoff (Only If Open Position Cannot Drain)
1. Pause signal ingestion in `crypto-bot-v2` and **stop all `crypto-bot-v2` containers first** (`docker compose down` in v2).
2. Inspect Binance directly (`positionRisk`, `openOrders`, `openAlgoOrders`) to confirm protective SL order(s) exist on Binance. If any position lacks an active SL, immediately place SL or flatten manually on Binance before continuing.
3. Import active position record (`trades` + `orders` with `order_category`, `exchange_order_id`/`exchange_algo_id`, and `trade_targets`) into `crypto-rust` PostgreSQL 17, OR keep position isolated from `crypto-rust` until closed manually.
4. Run one-shot reconciliation verification before starting the daemon:
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.prod.yml exec app /app/crypto-rust autopilot:reconcile
   ```
   Confirm `0` duplicate orders and protective SL recognized before proceeding.

### 4.4 Switching Telegram Webhook & Enabling `autopilot`
Execute only after Section 4.3 confirms `crypto-bot-v2` is completely stopped:

1. **Verify Public Edge Ingress (Cloudflare Tunnel -> `crypto_rust_app:8000` on `cloudflare_net`):**
   ```bash
   curl -fsS https://<prod-domain>/api/v1/health/ready
   # Confirm unauthorized webhook calls are rejected with 401 by TelegramSecretMiddleware
   curl -s -o /dev/null -w "%{http_code}\n" -X POST https://<prod-domain>/api/v1/webhooks/telegram \
     -H "Content-Type: application/json" -d '{"update_id":1}'
   # Expected: 401
   ```
2. **Start `autopilot` Container (`autopilot:run`):**
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.prod.yml up -d autopilot
   docker compose -f docker-compose.yml -f docker-compose.prod.yml ps
   ```
3. **Switch Telegram Webhook (`drop_pending_updates=false`):**
   ```bash
   curl -fsS -X POST "https://api.telegram.org/bot${TELEGRAM_BOT_TOKEN}/setWebhook" \
     -H "Content-Type: application/json" \
     -d "{
       \"url\": \"https://<prod-domain>/api/v1/webhooks/telegram\",
       \"secret_token\": \"${TELEGRAM_WEBHOOK_SECRET}\",
       \"drop_pending_updates\": false,
       \"allowed_updates\": [\"message\", \"callback_query\"]
     }"
   ```
4. **Verify Webhook Registration & Replay Guard:**
   ```bash
   curl -fsS "https://api.telegram.org/bot${TELEGRAM_BOT_TOKEN}/getWebhookInfo"
   ```
   - Confirm `"url"` matches `https://<prod-domain>/api/v1/webhooks/telegram`, `"pending_update_count"` drains to `0`, and `"last_error_message"` is absent.
5. **Live Production Smoke Test:**
   - Send `/start` in Telegram -> confirm Reply Keyboard renders in `< 400 ms` and `ProcessTelegramUpdate` succeeds in `queue`.
   - Open Web Dashboard (`/dashboard`, `/signals`, `/trades`, `/market-data`, `/chart`) -> verify live WebSocket `/ws` connection (`101 Switching Protocols`) and `WorkerHealth` indicators green.
   - Verify first real or micro-sized canary trade cycle opens with active `ALGO_CONDITIONAL` SL (`client_order_id` prefix `CR_TRD*`) and closes cleanly.

### 4.5 24-Hour Post-Cutover Monitoring Plan
Monitor actively at `T+15m` (hypercare), `T+1h`, `T+4h`, `T+12h`, and `T+24h`.

| Monitoring Pillar | Exact Check / Command | Healthy Target | Alert / Escalation Threshold |
| :--- | :--- | :--- | :--- |
| **HTTP & DB/Redis Readiness** | `GET /api/v1/health/ready` | `200 OK`, `postgres: ok`, `redis: ok` | Any `503` or `5xx > 1%` |
| **Prod Containers & UID** | `docker compose ... ps` & `docker inspect` | All 7 services `Up`, `0` restarts, `appuser` UID `1000` | Any container restart or OOM |
| **Autopilot Redis Heartbeat** | `redis-cli MGET worker:heartbeat worker:heartbeat:autopilot worker:heartbeat:autopilot:reconcile worker:heartbeat:autopilot:janitor` | `worker:heartbeat:autopilot` updated every ~1s (age `<= 60s` per `dashboard.rs`; TTL `120s`), `reconcile` `<= 60s`, `janitor` `<= 30s` | Age `> 60s` or key missing (`nil`) |
| **Mark Price Stream Heartbeat** | `redis-cli GET stream:mark_price:last` and `redis-cli GET ticker:BTCUSDT` (`updated_at`) | `ticker:BTCUSDT` `updated_at` lag `< 5s`; `stream:mark_price:last` age `<= 60s` (note: verify `dashboard.rs` market_ingest badge aligns with `stream:mark_price:last`) | Price lag `> 5s` or `dashboard.rs` reports `market_ingest.online = false` |
| **Binance API Weight & Errors** | `docker compose logs autopilot app` | `X-MBX-USED-WEIGHT-1M < 1680` (70%), `0` `-1021`, `0` `429`/`418`, `0` naked SL failures | Weight `>= 1800`, any `-1021`, any `418`, or any `SL_PLACEMENT_FLATTEN` |
| **Queue & Telegram Webhook** | `SELECT COUNT(*) FROM failed_jobs` & Telegram `getWebhookInfo` | `failed_jobs = 0`, `pending_update_count = 0`, `last_error_message` empty | `failed_jobs > 0` or `pending_update_count > 5` |
| **Market Data Ingestion** | `GET /api/v1/market/issues` or `market_data_issues` table | Scheduled hourly funding & 5m OI running, `0` unresolved gaps | Repeated sync failures or unresolved gaps |
| **Non-Custodial & Vault Health** | `SELECT COUNT(*) FROM exchange_accounts WHERE can_withdraw = TRUE` & logs scan | `0` withdrawal-enabled accounts; `0` `VaultError::DecryptionFailed`; `0` secret patterns in logs | Any count `> 0` triggers immediate halt |

### 4.6 Emergency Rollback Procedure (< 2 Minutes RTO)

#### Rollback Triggers (Any Single Condition Triggers Immediate Rollback)
1. Telegram webhook or API `5xx` error rate `> 1%` during the first 15 minutes (`RSK-MG-03`).
2. Any confirmed naked position (`OPEN` trade without active protective SL and emergency flatten failure) (`RSK-FN-01`).
3. Repeated `-1021` (`TimestampOutOfWindow`), `-4067`/`-4068` loop, or `CryptoVault` decryption errors preventing execution or protection.
4. Unrecoverable crash loop in `app`, `autopilot`, or `queue` exceeding 2 minutes.

#### Safe Rollback Execution Sequence (Respecting Single-Writer Rule `RSK-MG-02`)
1. **Step 1 - Stop `crypto-rust` Execution & Queue Workers Immediately (~15s):**
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.prod.yml stop autopilot queue scheduler
   ```
   *(Never start `crypto-bot-v2` while `crypto_rust_autopilot` is running.)*
2. **Step 2 - Account Safety & Open Position Check (~45s):**
   ```bash
   docker compose -f docker-compose.yml -f docker-compose.prod.yml exec postgres \
     psql -U postgres -d crypto_rust -c \
     "SELECT id, exchange_account_id, status, side, remaining_qty, current_stop_loss FROM trades WHERE status IN ('EXECUTING', 'WAITING_ENTRY', 'OPEN', 'PARTIALLY_CLOSED');"
   ```
   - If any position is open on Binance (`GET /fapi/v3/positionRisk`), **either** flatten it cleanly via `POST /api/v1/trades/{id}/emergency-close` (with `app` temporarily kept up for that call, or directly in Binance Futures UI) **or** confirm its Algo SL on Binance is active and keep that symbol paused until handled before bringing `crypto-bot-v2` online.
3. **Step 3 - Restore `crypto-bot-v2` & Revert Telegram Webhook (~45s):**
   ```bash
   # Bring up legacy crypto-bot-v2 stack
   docker compose -f /home/yann/apps/repos/crypto-bot-v2/docker-compose.yml up -d

   # Wait for v2 health check, then revert Telegram webhook with drop_pending_updates=false
   curl -fsS -X POST "https://api.telegram.org/bot${TELEGRAM_BOT_TOKEN}/setWebhook" \
     -H "Content-Type: application/json" \
     -d "{
       \"url\": \"https://<legacy-v2-domain>/api/v1/webhooks/telegram\",
       \"secret_token\": \"${LEGACY_V2_WEBHOOK_SECRET}\",
       \"drop_pending_updates\": false
     }"

   curl -fsS "https://api.telegram.org/bot${TELEGRAM_BOT_TOKEN}/getWebhookInfo"
   ```
4. **Step 4 - Freeze Evidence & Run Blameless Postmortem:**
   - Stop remaining `crypto-rust` `app` & `market_worker` containers only after exporting diagnostic logs and audit events:
     ```bash
     docker compose -f docker-compose.yml -f docker-compose.prod.yml logs --since 2h > /tmp/crypto-rust-rollback-$(date +%Y%m%d-%H%M%S).log
     ```
   - Preserve PostgreSQL 17 and Redis AOF state for root-cause inspection, open a blameless postmortem, and block re-cutover until the defect is reproduced in `tests/` and re-verified against `WBS-5.6`.
