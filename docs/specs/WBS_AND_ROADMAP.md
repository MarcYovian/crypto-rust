# Work Breakdown Structure (WBS), Roadmap & Sprint Plan - `crypto-rust`

- **Versi Dokumen:** 1.4.0
- **Status:** Active Execution Plan (`M1-M4`, `/chart`, & `M5 Web/E2E (WBS-5.1..5.5)` Selesai; tersisa `WBS-5.6..5.8` Soak/Cutover)
- **Target Repositori:** `crypto-rust`
- **Legacy Baseline:** `crypto-bot-v2`
- **Referensi Blueprint:** [PRD.md](./PRD.md) | [ARCHITECTURE.md](../ARCHITECTURE.md) | [ADR-0001](../adr/0001-exchange-connector-laravel-rust.md) | [DATA_AND_API_SPEC.md](./DATA_AND_API_SPEC.md) | [schema.sql](../contracts/schema.sql)
- **Tanggal:** 2026-12-12

---

## 1. Strategi Eksekusi & Prinsip Delivery

Dokumen ini menerjemahkan spesifikasi produk (`FR-01`..`FR-29`), arsitektur 3-layer exchange connector, dan kontrak data/API menjadi rencana kerja terstruktur dengan jalur paralel yang jelas.

Prinsip delivery yang diterapkan:
1. **Contract-First Parallelism:** Setelah skema PostgreSQL 17, trait `ExchangeConnector`, dan kontrak JSON/Inertia dikunci pada M1-M2, track Backend (`BE`), Database (`DB`), Frontend (`FE`), dan QA (`QA`) dieksekusi paralel tanpa menunggu waterfall penuh.
2. **Docker-Only Workflow:** Seluruh migrasi, kompilasi (`cargo check`, `cargo test`, `cargo clippy`), Vite build, dan eksekusi layanan berjalan di dalam container Docker (`docker compose exec app ...`).
3. **Deterministic Testing First:** `MockConnector` dibangun di M2 (P0) bersamaan dengan `BinanceConnector` agar seluruh skenario edge-case (kegagalan Algo SL, `-1021`, `-2021`, `-4067`, `-4068`, `-5047`, `ALGO_UPDATE`, double-click) dapat diuji otomatis di CI sebelum menyentuh Binance Testnet.
4. **Zero-Naked-Position & Cutover Safety:** Migrasi dari `crypto-bot-v2` wajib melewati fase Shadow Run dan 48-jam Testnet Soak Test sebelum pengalihan trafik produksi.

---

## 2. Roadmap Phased Milestones (M0 - M5 & M-Chart)

```mermaid
flowchart LR
    M0["M0: Docker & Scaffold [DONE]"] --> M1["M1: Core Foundation, Vault & Auth [DONE]"]
    M1 --> MC["M-Chart: /chart Terminal Phases 1-4 [DONE]"]
    M1 --> M2["M2: Exchange Connector & Binance V3/Algo [DONE]"]
    M2 --> M3["M3: Signal, Risk, Execution & Autopilot [DONE]"]
    M3 --> M4["M4: User Stream, Reconciler & Telegram Trade Bot [DONE]"]
    M2 -.->|"Contract-First Parallel"| M5UI["M5-FE: Signals/Trades/MarketData UI [DONE]"]
    M4 --> M5["M5: Web Integration & E2E [DONE]; Soak/Cutover [PENDING]"]
    M5UI --> M5
```

| Milestone | Fokus Utama | Status | Estimasi Durasi | Target Sprint |
| :--- | :--- | :---: | :--- | :--- |
| **M0** | Docker Environment, `laravel-rust 0.1.5` Scaffold, PostgreSQL 17, Redis 7, Vite Plus + Inertia v3 + React 19, Blueprint Docs | `[DONE]` | Selesai | Pre-Sprint |
| **M1** | Fondasi Core (`2026_12_04_*`), Multi-Tenant Auth/Policy, AES-256-GCM Vault (`zeroize`), Redis Risk, Health Probes, Web Dashboard (`Auth`, `Dashboard`, `Credentials`, `Risk`, `Profile`), Telegram Link | `[DONE]` | Selesai | Sprint 1 |
| **M-Chart** | **Obsidian Pro Charting Terminal (`/chart`, Phases 1-4):** TimescaleDB Hypertable + 9 CAGG, Binance WS `market:ingest`, `/ws` Hub, 9 Indicators (Web Worker), Multi-Watchlist + 52w Stats, 9 `ISeriesPrimitive` Drawings, Price Alerts (WS + Telegram), Bar Replay & Shortcuts | `[DONE]` | Selesai | Charting Phase 1-4 |
| **M2** | Pluggable 3-Layer Exchange Connector Full Execution (`Binance USD-M` OpenAPI 3.0.2 V3/Algo/CM-UM), `MockConnector`, live `verify_credentials`, dan wiremock contract suite (`tests/binance_contract.rs`) | `[DONE]` | Selesai | Sprint 2 |
| **M3** | Signal Parser & Validator, Deviation & Anti-FOMO Guard, 2% Dynamic Sizer, Order Execution + Fail-Closed SL, 50/30/20 Autopilot FSM & 24h Circuit Breaker | `[DONE]` | Selesai | Sprint 3 - 4 |
| **M4** | Per-Tenant User Data Stream (`ALGO_UPDATE`), 60s Dual-Endpoint Reconciler, Zero-Slash Telegram Trading Flow, Market Data Funding/OI/Issues | `[DONE]` | Selesai | Sprint 4 - 5 |
| **M5** | Perluasan `Dashboard/Index` & `AppShell`, halaman baru `Signals/`, `Trades/`, `MarketData/`, real-time `/ws` Hub trading updates, Playwright E2E QA (`WBS-5.1..5.5` `[DONE]`), 48h Testnet Soak Test, Shadow Run & Cutover (`WBS-5.6..5.8` `[PENDING]`) | `[IN PROGRESS]` | 2 Minggu | Sprint 5 - 6 |
| **M6+ (P2)** | Post-MVP Backlog: Bybit Linear & OKX Swap Connectors, Paper Trading Mode (`MockConnector`), Custom TP Split & DCA Laddering | `[BACKLOG]` | Post-Cutover | Sprint 7+ |

---

## 3. Work Breakdown Structure (WBS)

Legenda Track: `DevOps` (Infra/Docker), `DB` (Database/Migrations), `BE` (Rust/Laravel Rust), `FE` (Inertia/React 19/Tailwind v4), `QA` (Contract/Integration/E2E/Soak).

### M0: Environment & Scaffolding Bootstrap `[DONE]`

| WBS ID | Paket Kerja & Deliverable | PRD Ref | Track | Dep | Est | Status |
| :--- | :--- | :--- | :---: | :--- | :---: | :---: |
| **WBS-0.1** | Setup `Dockerfile` (multi-stage `dev`/`builder`/`prod`), `docker-compose.yml` (`app`, `postgres:17-alpine`, `redis:7-alpine`), dan verifikasi runtime `laravel-rust 0.1.5` + Rust `1.100.1`. | Infra | DevOps | - | 1d | `[DONE]` |
| **WBS-0.2** | Bootstrap starter frontend Vite Plus (`vite-plus 1.8.0`), `@inertiajs/react ^3.8.0`, React 19, TypeScript 5.9, Tailwind CSS v4. | Infra | FE | WBS-0.1 | 0.5d | `[DONE]` |
| **WBS-0.3** | Finalisasi dokumen blueprint: `PRD.md`, `ARCHITECTURE.md`, `ADR-001`, `DATA_AND_API_SPEC.md`, `WBS_AND_ROADMAP.md`, `RISK_REGISTER.md`. | All | PM/TPM | - | 1d | `[DONE]` |

### M1: Core Foundation, Database Schema, Auth & Cryptographic Vault `[DONE]`

| WBS ID | Paket Kerja & Deliverable | PRD Ref | Track | Dep | Est | Status |
| :--- | :--- | :--- | :---: | :--- | :---: | :---: |
| **WBS-1.1** | Dependency inti di `Cargo.toml` (`rust_decimal`, `aes-gcm`, `pbkdf2`, `hkdf`, `hmac`, `sha2`, `zeroize`, `thiserror`, `async-trait`, `reqwest`, `tokio-tungstenite`, `uuid`). (`unicode-normalization` & `regex` akan ditambah di M3 Signal Parser). | NFR-PREC-01, NFR-SEC-01 | BE | WBS-0.1 | 0.5d | `[DONE]` |
| **WBS-1.2** | Forward-only SQLx migrations M1 di `database/migrations/2026_12_04_*`: perluasan `users`, `user_trading_profiles`, `exchanges`, `exchange_accounts`, `exchange_credential_secrets`, `daily_risk_ledgers`, `trade_events`, view `audit_logs`, `user_telegram_identities`. (Tabel `signals`/`trades`/`orders`/`market_*` menyusul di M3-M4; tabel charting di `WBS-C1..C4`). | FR-01..FR-23 | DB | WBS-1.1 | 1.5d | `[DONE]` |
| **WBS-1.3** | Implementasi `#[model]` & `#[policy]` M1 di `src/models/` (`user`, `exchange`, `exchange_account`, `exchange_credential_secret`, `trading_profile`, `telegram_identity`, `daily_risk_ledger`, `trade_event`) dengan isolasi tenant (`404`). | FR-01, NFR-SEC-01 | BE | WBS-1.2 | 1.5d | `[DONE]` |
| **WBS-1.4** | Cryptographic Vault Service (`src/services/crypto_vault.rs`): AES-256-GCM, PBKDF2-HMAC-SHA256 + HKDF-SHA256 per field, per-field IV/tag, `Zeroizing<String>`, serta key shredding saat credential dihapus. | FR-02, FR-04, NFR-SEC-01 | BE | WBS-1.1 | 1.5d | `[DONE]` |
| **WBS-1.5** | Redis Risk & Caching (`src/services/redis_risk.rs`): rolling 24h loss sorted set (`user_losses:*`), circuit breaker lock (`cb_lock:*`), reset lock (`lock:risk:reset:*`). (Trade lifecycle/approval locks menyusul di M3). | FR-13, FR-18, NFR-REL-03 | BE | WBS-1.1 | 1d | `[DONE]` |
| **WBS-1.6** | HTTP Core Middleware & Health Probes: `TraceIdMiddleware` (`X-Trace-Id`), standard JSON `envelope.rs`, `TelegramSecretMiddleware` (constant-time), `GET /api/v1/health/{live,ready}`. (`InternalTokenMiddleware` selesai di M3 pada `src/http/handlers/api/internal.rs`). | NFR-SEC-03, NFR-OBS-01 | BE | WBS-1.1 | 1d | `[DONE]` |
| **WBS-1.7** | Auth Web + Dashboard `Dashboard/Index`, `Credentials/Index`, `Risk/Index`, `Profile/Index` + Telegram account linking token (`tg:link:{token}`) + `/api/v1/users/*`, `/api/v1/risk/*`. | FR-01..FR-04, FR-18 | BE / FE | WBS-1.3 | 1d | `[DONE]` |
| **WBS-1.8** | Integration Tests M1 (`tests/auth.rs`, `credentials.rs`, `risk.rs`, `settings.rs`, `telegram.rs`, `api.rs`, `welcome.rs`) beserta unit tests `crypto_vault` & `redis_risk`. | NFR-SEC-01, NFR-REL-03 | QA | WBS-1.3..1.7 | 1d | `[DONE]` |

### M2: Pluggable Exchange Connector Framework + Binance USDⓈ-M OpenAPI 3.0.2 + MockConnector `[DONE]`

| WBS ID | Paket Kerja & Deliverable | PRD Ref | Track | Dep | Est | Status |
| :--- | :--- | :--- | :---: | :--- | :---: | :---: |
| **WBS-2.1** | Layer 1 Core Contracts (`src/exchange/`): `traits.rs` (`ExchangeConnector`, `StreamAdapter`), `types.rs` (`UnifiedOrder`, `OrderCategory`, `AccountSnapshot`, `AccountConfig`, `SymbolRules`, `NormalizedStreamEvent` berbasis `rust_decimal`), `errors.rs` (`ExchangeError` via `thiserror`), dan `registry.rs` (`ConnectorRegistry`). | FR-05, NFR-PREC-01 | BE | WBS-1.1 | 1.5d | `[DONE]` |
| **WBS-2.2** | `src/exchange/connectors/binance/client.rs`: HTTP transport (`mainnet`/`testnet` + SAPI `apiRestrictions`), pemisahan eksplisit `SecurityMode::None`, `ApiKeyOnly` (unsigned `USER_STREAM` `/fapi/v1/listenKey`), dan `Signed` (`USER_DATA`/`TRADE`) dengan **per-retry timestamp & HMAC-SHA256 di dalam loop**, body `application/x-www-form-urlencoded` untuk `POST`/`PUT`, pembacaan header `X-MBX-USED-WEIGHT-1M`, dan backoff `429`/`418`. | FR-06, FR-07 | BE | WBS-2.1 | 2d | `[DONE]` |
| **WBS-2.3** | `src/exchange/connectors/binance/validator.rs`: `round_to_tick` wajib untuk **semua** `LIMIT`/stop/trigger/BEP/`activatePrice`, `floor_to_step`, cek `min_qty`/`max_qty`/`min_notional`, validasi `callbackRate` (`0.1..=10.0`), dan guard `dualSidePosition` (kesadaran integrasi Binance CM-UM `2026-06-30`). | FR-09 | BE | WBS-2.1 | 1.5d | `[DONE]` |
| **WBS-2.4** | `src/exchange/connectors/binance/parser.rs`: `BinanceRequestParser` (routing `MARKET`/`LIMIT` -> `/fapi/v1/order` dan conditional -> `/fapi/v1/algoOrder` dengan `algoType=CONDITIONAL`, `triggerPrice`, `activatePrice`, `callbackRate`), `BinanceResponseParser` (`/fapi/v3/account`, `/fapi/v3/positionRisk`, `/fapi/v1/accountConfig`, `/fapi/v2/ticker/price`, `openOrders`, `openAlgoOrders`), dan `BinanceErrorMapper` (`-1021`, `-2021`, `-4067`, `-4068`, `-5047`). | FR-06, FR-08, FR-09 | BE | WBS-2.1 | 2d | `[DONE]` |
| **WBS-2.5** | `src/exchange/connectors/binance/connector.rs`: Implementasi penuh `ExchangeConnector` termasuk parallel merge `get_open_orders` (`openOrders` + `openAlgoOrders` via `tokio::try_join!`), parallel `cancel_all_open_orders` (`allOpenOrders` + `algoOpenOrders`), authenticated `get_leverage_brackets`, dan live `verify_credentials` (tolak `enableWithdrawals == true`). | FR-03, FR-06, FR-08 | BE | WBS-2.2..2.4 | 1.5d | `[DONE]` |
| **WBS-2.6** | `src/exchange/connectors/mock/`: Deterministic `MockConnector` & `MockStreamAdapter` dengan fault-injection hooks (simulasi `-1021` retry, `-2021` immediate trigger, `-4067`/`-4068` CM-UM conflict, `-5047`, gagal SL placement, dan event `ALGO_UPDATE`). | FR-05, NFR-REL-02 | BE | WBS-2.1 | 1.5d | `[DONE]` |
| **WBS-2.7** | Credential Vault CRUD Endpoints (`GET/POST/DELETE /api/v1/users/credentials`) terhubung ke `ConnectorRegistry` + `verify_credentials()` + `CryptoVault`. | FR-02, FR-03, FR-04 | BE | WBS-1.4, WBS-2.5 | 1d | `[DONE]` |
| **WBS-2.8** | Contract Test Suite Binance OpenAPI 3.0.2 (wiremock + JSON fixtures asli): verifikasi `x-www-form-urlencoded`, per-retry HMAC timestamp baru, unsigned `listenKey`, parallel merge `openOrders` + `openAlgoOrders`, rounding tick/step, dan pemetaan seluruh error code kritis. | FR-06..FR-09 | QA | WBS-2.2..2.6 | 1.5d | `[DONE]` |

### M3: Signal Parser, Risk Engine, Order Execution & 24/7 Autopilot Lifecycle `[DONE]`

| WBS ID | Paket Kerja & Deliverable | PRD Ref | Track | Dep | Est | Status |
| :--- | :--- | :--- | :---: | :--- | :---: | :---: |
| **WBS-3.1** | Migrasi perluasan `instruments` (`ALTER TABLE instruments ADD COLUMN IF NOT EXISTS` untuk `market_type`, `contract_type`, `min_qty`, `max_qty`, `min_notional`, `max_leverage`) + `instrument_aliases`/`signals`/`signal_targets`, serta Signal Parser & Hierarchy Validator (`src/services/signal_parser.rs`): NFKC Unicode cleanup, ekstraksi 5 field wajib + optional leverage/confidence, resolusi `instrument_id` ke `instruments` & alias 1000x (`PEPE` -> `1000PEPEUSDT`, `SHIB`, `FLOKI`, dll.), validasi hierarki LONG/SHORT & jarak SL `0.10%..15.00%`, persistensi sinyal `VALID`/`REJECTED`. | FR-10, FR-11, NFR-PERF-01 | DB / BE | WBS-1.3, WBS-C1 | 1.5d | `[DONE]` |
| **WBS-3.2** | Deviation Engine & Pre-Flight Anti-FOMO Guard (`src/services/deviation.rs`, `src/services/anti_fomo.rs`): lookup mark price (Redis cache `< 1500ms`, fallback REST), rekomendasi `LIMIT` (`> +0.20%`) vs `MARKET`, penanganan entry range, dan guard pre-flight (`TP1 touched`, `SL breached`, `deviation > 2.00%` -> `ABORTED_FOMO`). | FR-12, FR-14 | BE | WBS-1.5, WBS-2.1, WBS-3.1 | 1d | `[DONE]` |
| **WBS-3.3** | Dynamic Position Sizer (`src/services/position_sizer.rs`): ambil `totalMarginBalance` & `availableBalance`, baca filter kontrak dari `instruments` (`tick_size`, `step_size`, `min_qty`, `max_qty`, `min_notional`, `max_leverage`), kalkulasi `max_risk = equity * risk_pct / 100`, `raw_qty = max_risk / |entry - SL|`, `floor_to_step`, clamp leverage via `leverageBracket`, validasi `minQty`/`minNotional`/`required_margin`. | FR-15, NFR-PREC-01 | BE | WBS-2.5, WBS-2.6, WBS-3.1 | 1.5d | `[DONE]` |
| **WBS-3.4** | Order Execution Action (`src/actions/execution.rs`): approval lock `lock:trade:approval:{user}:{trade}`, cek TTL 180s, setup margin/leverage (hormat pada `dualSidePosition`), submit entry dengan `client_order_id` deterministik (`CR_TRD<8>_<PURPOSE>`), penempatan Algo SL (`STOP_MARKET`, `reduceOnly=true`) segera saat `FILLED`, dan **fail-closed emergency market flatten** jika SL gagal. | FR-13, FR-16, NFR-REL-02, NFR-REL-03 | BE | WBS-3.2, WBS-3.3 | 2d | `[DONE]` |
| **WBS-3.5** | 24/7 Autopilot Lifecycle FSM (`src/actions/lifecycle.rs`): single-writer di bawah `lock:trade:lifecycle:{trade_id}` untuk tangga `50/30/20` (sisa rounding ke TP3): TP1 hit -> market close 50% + cancel Algo SL + pasang Algo `BEP_SL` (`+/- 0.08%`); TP2 hit -> close 30% + `TRAILING_SL` di TP1; TP3 hit -> close 20% + cancel all + hitung net PnL & ROI; SL hit -> cancel all + catat loss; Emergency Close (`POST /trades/{id}/emergency-close`). | FR-18, FR-20 | BE | WBS-3.4 | 2.5d | `[DONE]` |
| **WBS-3.6** | Multi-Tenant Risk Governance & Rolling 24h Circuit Breaker (`src/actions/risk.rs`): persistensi `daily_risk_ledgers`, Redis Sorted Set `user_losses:{exchange_account_id}`, auto-lock `exchange_accounts.circuit_breaker_status = 'LOCKED'` saat kumulatif loss `>= daily_loss_limit_pct`, auto-unlock 24h cooldown, dan manual reset dengan `confirm: true` + audit `CIRCUIT_BREAKER_RESET`. | FR-21, FR-22 | BE | WBS-1.5, WBS-3.5 | 1.5d | `[DONE]` |
| **WBS-3.7** | REST API Handlers Signals, Trades & Risk (`src/http/handlers/api/`): `POST /signals/parse`, `GET /signals`, `GET /trades`, `POST /trades/{id}/{approve,reject,emergency-close}`, `GET /risk/status`, `POST /risk/reset-circuit-breaker`, dan `POST /api/v1/internal/stream-events`. | FR-10..FR-22 | BE | WBS-3.1..3.6 | 1.5d | `[DONE]` |
| **WBS-3.8** | Integration & Fault-Injection QA Suite M3 (menggunakan `MockConnector`): benchmark parser P95 `< 10ms`, simulasi double-click approval (0 order ganda), gagal placement Algo SL -> verifikasi emergency flatten 100%, siklus penuh TP1->BEP->TP2->Trail->TP3, SL hit -> trip circuit breaker -> blokir approval baru `403`. | NFR-PERF-01, NFR-REL-02, NFR-REL-03 | QA | WBS-3.4..3.7 | 2d | `[DONE]` |

### M4: WebSocket Streams, Zero-Slash Telegram Bot & Market Data Ingestion `[DONE]`

| WBS ID | Paket Kerja & Deliverable | PRD Ref | Track | Dep | Est | Status |
| :--- | :--- | :--- | :---: | :--- | :---: | :---: |
| **WBS-4.1** | `src/exchange/connectors/binance/stream.rs`: Implementasi `StreamAdapter` untuk shared public `!markPrice@arr@1s` dan private `/ws/{listenKey}` dengan normalisasi penuh `ORDER_TRADE_UPDATE`, **`ALGO_UPDATE`**, `ACCOUNT_UPDATE`, dan `listenKeyExpired`, plus auto-reconnect `< 3s` (exponential backoff + jitter). | FR-08, FR-19, NFR-REL-01 | BE | WBS-2.2, WBS-2.4 | 2d | `[DONE]` |
| **WBS-4.2** | Autopilot & Stream Supervisor Daemon (`src/console/autopilot_run.rs`, `autopilot_reconcile.rs`): 5 supervised Tokio tasks (`MarkPriceStreamTask` yang me-reuse live mark prices dari `market_worker` (`market:ingest` -> Redis `ticker:{SYMBOL}` / Pub/Sub `ticker:*`) tanpa membuka koneksi WebSocket `!markPrice@arr@1s` duplikat, `UserStreamSupervisorTask` dengan keep-alive unsigned `listenKey` tiap 25m, `AutopilotScanTask` tiap 1s + poller `WAITING_ENTRY` 5s + SL fallback buffer `0.15%`, `ReconcileTask` 60s dual-endpoint `openOrders` + `openAlgoOrders`, `JanitorAndHeartbeatTask`). Update `docker-compose.yml` untuk service `queue`, `autopilot`, `scheduler`. | FR-17, FR-19, NFR-REL-01 | BE / DevOps | WBS-3.5, WBS-4.1 | 2.5d | `[DONE]` |
| **WBS-4.3** | Telegram Client & Webhook Queue Pipeline: memperluas `POST /api/v1/webhooks/telegram` (`webhooks.rs`), `TelegramSecretMiddleware`, replay guard `update_id`, dan `src/services/telegram.rs` yang sudah ada dari M1 dengan parsing `callback_query`, async job `laravel::queue` (`src/jobs/process_telegram_update.rs`, balas `200 QUEUED` `< 50ms`), serta notifikasi event listener (`TradeOpened`, `TpHit`, `CircuitBreakerTripped`). | FR-04, FR-26, NFR-PERF-02, NFR-SEC-03 | BE | WBS-1.6, WBS-3.7 | 1.5d | `[DONE]` |
| **WBS-4.4** | Zero-Slash Telegram Bot UX (`src/actions/telegram_bot.rs`): `/start` auto-provisioning/linking, persistent Reply Keyboard (`Status & Saldo`, `Posisi Aktif`, `Setup Exchange API`, `Pengaturan Risiko`, `Pause / Resume Bot`, `Bantuan`), Inline Keyboards dengan escape hatch `[Back]` & `[Cancel]`, onboarding API key 2 langkah dengan `deleteMessage < 500ms` + Redis encrypted temp blob (TTL 180s), dan in-place card editing (`card:{trade_id}`). | FR-01, FR-04, FR-13, FR-26, NFR-SEC-02 | BE | WBS-2.7, WBS-4.3 | 2.5d | `[DONE]` |
| **WBS-4.5** | Market Data Ingestion Pipeline & Scheduler (`database/migrations/2026_12_10_000001_create_m4_market_data_tables.rs`, `src/actions/market_data.rs`, `src/console/market_sync.rs`, `src/console/mod.rs`, `src/http/handlers/api/market.rs`): menjadwalkan `market:sync-funding` (hourly) & `market:sync-open-interest` (every 5m) melengkapi `instruments:sync-binance-usdm` & `candles:backfill` yang sudah ada (M-Chart), implementasi migrasi & ingesti untuk `market_funding_rates`, `market_open_interest`, dan deteksi gap/anomali ke `market_data_issues`, serta mengekspos `GET /api/v1/market/{funding-rates,open-interest,issues}` (me-reuse `/api/v1/instruments` dan `/api/v1/candles` yang sudah ada). | FR-23 | BE | WBS-1.2, WBS-2.5, WBS-C1 | 2d | `[DONE]` |
| **WBS-4.6** | Integration & Stream Resilience QA Suite M4: uji reconnect WSS `< 3s`, penanganan `listenKeyExpired`, verifikasi `ALGO_UPDATE` trigger SL/BEP tanpa false `CANCELED`, verifikasi `deleteMessage` `< 500ms`, replay guard webhook `update_id`, dan deteksi gap market data. | NFR-PERF-02, NFR-SEC-02, NFR-REL-01 | QA | WBS-4.1..4.5 | 1.5d | `[DONE]` |

### M5: Inertia v3 + React 19 Web Dashboard, E2E QA & Cutover dari `crypto-bot-v2`

| WBS ID | Paket Kerja & Deliverable | PRD Ref | Track | Dep | Est | Status |
| :--- | :--- | :--- | :---: | :--- | :---: | :---: |
| **WBS-5.1** | Perluas Web Foundation & Tambah Shared Types M3/M4 (`resources/js/layouts/AppShell.tsx`, `resources/js/types/index.ts`, `src/http/middleware/handle_inertia_requests.rs`): perluas `AppShell.tsx` yang sudah ada (tambah nav items `/signals`, `/trades`, `/market-data` tanpa membangun ulang `Auth/Login`, `Auth/Register`, atau `AppShell`), perluas `handle_inertia_requests.rs` dengan shared banner props circuit breaker / bot paused (nol secret), dan tambahkan DTO M3/M4 (`Signal`, `Trade`, `Order`, `MarketDataIssue`) di `resources/js/types/index.ts` sinkron dengan Rust `props!`. | FR-01, FR-24, NFR-SEC-01 | FE / BE | WBS-1.7 | 1.5d | `[DONE]` |
| **WBS-5.2** | Perluas Dashboard Overview & Real-Time `/ws` Hub (`resources/js/pages/Dashboard/Index.tsx`, `src/http/handlers/dashboard.rs`, `src/http/handlers/ws.rs`): perluas `Dashboard/Index.tsx` yang sudah ada (live equity cards, active positions table, 24h loss risk gauge, stream/worker health indicator) dan **reuse Axum `/ws` Hub (`src/http/handlers/ws.rs`) + Redis Pub/Sub** (auto-subscribe socket terautentikasi ke `trade:user:{user_id}` dan `risk:user:{user_id}` bersama `alert:user:{user_id}` serta `ticker:*`) tanpa membangun sistem WebSocket/broadcast duplikat di `src/routes/channels.rs`. | FR-24, FR-25 | FE / BE | WBS-4.2, WBS-5.1 | 2d | `[DONE]` |
| **WBS-5.3** | Signals & Trades Lifecycle UI (`resources/js/pages/Signals/`, `Trades/`): form uji/paste sinyal interaktif, histori & alasan reject, halaman detail trade dengan tabel terpisah/badge `REGULAR` vs `ALGO_CONDITIONAL` orders, timeline `trade_events`, serta tombol Approve / Reject / Emergency Close dengan modal konfirmasi. | FR-13, FR-20, FR-24 | FE / BE | WBS-3.7, WBS-5.1 | 2.5d | `[DONE]` |
| **WBS-5.4** | Market Data Explorer & Verifikasi Integrasi Vault/Risk (`resources/js/pages/MarketData/Index.tsx`): bangun halaman baru `MarketData/Index.tsx` (funding rates, open interest, `market_data_issues`, plus quick-links ke `/chart` untuk OHLCV tanpa membangun ulang charting) serta verifikasi integrasi halaman `Credentials/Index.tsx` dan `Risk/Index.tsx` (sudah `[DONE M1]`) terhadap backend M2-M4. | FR-03, FR-22, FR-23, FR-24 | FE / BE | WBS-2.7, WBS-3.7, WBS-4.5, WBS-5.1 | 2.5d | `[DONE]` |
| **WBS-5.5** | Automated Playwright E2E & Accessibility Audit (WCAG 2.2 AA): skenario login/register, tambah & hapus kredensial (verifikasi penolakan withdrawal key), paste sinyal -> approve -> detail trade -> emergency close, reset circuit breaker, dan verifikasi zero secret di DOM/Inertia page props. | FR-24, FR-25, NFR-SEC-01 | QA | WBS-5.2..5.4 | 2d | `[DONE]` |
| **WBS-5.6** | Binance Futures Testnet 48-Hour Soak Test: jalankan penuh stack Docker (`app`, `queue`, `autopilot`, `scheduler`, `postgres`, `redis`) melawan `testnet.binancefuture.com`, uji minimal 20 siklus trade (MARKET, LIMIT, TP1/BEP, TP2/Trail, TP3, SL, Emergency Close, Circuit Breaker), verifikasi `0` false reconcile SL, `0` `-1021`, dan `listenKey` keep-alive stabil > 48 jam. | NFR-REL-01..03 | QA / BE | WBS-4.2, WBS-5.4 | 2d | `[TODO]` |
| **WBS-5.7** | Parallel Shadow Run & Data Migration Script: jalankan `crypto-rust` paralel dalam mode shadow/read-only (atau akun testnet paralel) terhadap trafik sinyal yang sama dengan `crypto-bot-v2`, bandingkan akurasi parser, deviation, sizing; siapkan prosedur re-onboarding API key `encryption_version = 2`. | Cutover | BE / DevOps | WBS-5.6 | 1.5d | `[TODO]` |
| **WBS-5.8** | Production Cutover & Post-Cutover Monitoring: drain posisi terbuka di `crypto-bot-v2` (atau handoff terkontrol dengan lock), alihkan webhook Telegram ke `crypto-rust`, aktifkan `prod` multi-stage image (`debian:trixie-slim`), dan observasi 24 jam pertama. | Cutover | DevOps / TPM | WBS-5.7 | 1d | `[TODO]` |

### M-Chart: Obsidian Pro Charting Terminal (`/chart`, Phases 1-4) `[DONE]`

| WBS ID | Paket Kerja & Deliverable | PRD Ref | Track | Dep | Est | Status |
| :--- | :--- | :--- | :---: | :--- | :---: | :---: |
| **WBS-C1** | **Phase 1 - TimescaleDB, Streaming Ingest & Core Chart Shell:** Migrasi `2026_12_05_000001..000002` (`timescaledb`, `instruments` + 6 seeded pairs, hypertable `candles_1m`, `candles_{5m,15m,1h,1d}`, `chart_layouts`, `layout_indicators`), CLI `market:ingest` (`binance_market_stream.rs`, `kline_aggregator.rs`), `instruments:sync-binance-usdm`, `candles:backfill`, service Docker `market_worker`, Axum `GET /ws` (`CandlePubSubHub`), `/api/v1/{instruments,candles,layouts}`, `TerminalShell.tsx`, `TopToolbar.tsx`, `TradingChart.tsx` (7 styles, Volume, countdown, clock, PNG export). | FR-30, FR-31 | DB / BE / FE | WBS-1.7 | Selesai | `[DONE]` |
| **WBS-C2** | **Phase 2 - 10 Timeframes, Web Worker Indicators & Watchlists:** Migrasi `2026_12_06_000001` (5 CAGG tambahan `3m,30m,2h,4h,1w` + `watchlists`/`watchlist_items`), ekspansi `layout_indicators` ke 9 tipe (`EMA,SMA,RSI,MACD,BB,VWAP,ATR,STOCH,SUPERTREND`) dengan Web Worker offload (`lib/indicators/worker.ts`) & interactive legend, `/api/v1/watchlists*`, `/api/v1/instruments/{id}/stats`, serta `WatchlistPanel.tsx` + `SymbolDetailsCard.tsx`. | FR-31, FR-32 | DB / BE / FE | WBS-C1 | Selesai | `[DONE]` |
| **WBS-C3** | **Phase 3 - `ISeriesPrimitive` Drawings & Layout Persistence:** Migrasi `2026_12_06_000002` (`chart_drawings`), `/api/v1/drawings*` CRUD & bulk clear, 9 persisted tools (`trendline`, `ray`, `hline`, `vline`, `fib_retracement`, `rectangle`, `long_position`, `short_position`, `text`) + temporary `ruler`, `DrawingPrimitive.ts`, `useDrawingStore.ts` (Undo/Redo stack), serta `LeftDrawingRail.tsx` & `DrawingToolbar.tsx`. | FR-33 | DB / BE / FE | WBS-C2 | Selesai | `[DONE]` |
| **WBS-C4** | **Phase 4 - Price Alerts, Bar Replay, Shortcuts & Responsive QA:** Migrasi `2026_12_06_000003` (`price_alerts`), `/api/v1/alerts*` + Pub/Sub `alerts:reload`, `PriceAlertEvaluator` (`crossing_up`/`crossing_down`/`crossing` -> WS `alert:user:{user_id}` toast + Telegram), `ReplayControlBar.tsx`, `useChartShortcuts.ts`, mobile `< md` Tools Bottom Sheet/`Range` popover/slide-over drawers, serta test suites `chart_api.rs`, `chart_models.rs`, `watchlists_api.rs`, `drawings_api.rs`, `alerts_api.rs`, `market_stream.rs`. | FR-34 | DB / BE / FE / QA | WBS-C3 | Selesai | `[DONE]` |

### Post-MVP Backlog (P2 - M6+)

| WBS ID | Paket Kerja & Deliverable | PRD Ref | Track | Dep | Est | Status |
| :--- | :--- | :--- | :---: | :--- | :---: | :---: |
| **WBS-6.1** | Implementasi `BybitLinearConnector` (`src/exchange/connectors/bybit/`) dan `OkxSwapConnector` (`src/exchange/connectors/okx/`) mengikuti 5-file 3-layer pattern. | FR-27 | BE | WBS-2.1 | 4d | `[BACKLOG]` |
| **WBS-6.2** | Mode Paper Trading tenant berbasis `MockConnector` + feed live `!markPrice@arr@1s`. | FR-28 | BE / FE | WBS-2.6, WBS-4.1 | 2d | `[BACKLOG]` |
| **WBS-6.3** | Custom TP split ratio per tenant (`40/40/20`, `70/20/10`), multi-entry DCA laddering, dan whitelist channel VIP auto-approve. | FR-29 | BE / FE | WBS-3.5, WBS-4.4 | 3d | `[BACKLOG]` |

---

## 4. Sprint Plan & Jalur Eksekusi Paralel

Estimasi total eksekusi M1 - M5: **6 Sprint** (durasi 1.5 - 2 minggu per sprint, total ~9 - 10 minggu hingga production cutover).

| Sprint | Target Milestone | Jalur Paralel DB & Backend (`DB`/`BE`) | Jalur Paralel Frontend (`FE`) | Jalur Paralel QA & DevOps (`QA`/`DevOps`) | Critical Path |
| :--- | :---: | :--- | :--- | :--- | :--- |
| **Sprint 1** | **M1** | WBS-1.1 (deps), WBS-1.2 (migrations), WBS-1.3 (models/policies), WBS-1.4 (AES-256-GCM vault), WBS-1.5 (Redis locks), WBS-1.6 (middleware/health), WBS-1.7 (auth/settings) | WBS-1.7 (M1 FE): layout `AppShell`, Tailwind v4 theme, komponen UI dasar (`Auth/Login`, `Auth/Register`, `Dashboard/Index`, `Profile/Index`) | WBS-1.8 (unit/integration tests M1: vault, policy, Redis lock) | `WBS-1.2 -> WBS-1.3 -> WBS-1.4` |
| **Sprint 2** | **M2** | WBS-2.1 (traits/types/errors), WBS-2.2 (Binance `client.rs`), WBS-2.3 (`validator.rs`), WBS-2.4 (`parser.rs`), WBS-2.5 (`connector.rs`), WBS-2.6 (`MockConnector`), WBS-2.7 (vault CRUD API) | WBS-1.7 (M1 FE): halaman `Credentials/Index` dan `Risk/Index` memakai kontrak JSON `DATA_AND_API_SPEC.md` | WBS-2.8 (wiremock contract suite OpenAPI 3.0.2: `-1021`, `-2021`, `-4067`, `-5047`, `openAlgoOrders`) | `WBS-2.1 -> WBS-2.2/2.4 -> WBS-2.5 -> WBS-2.8` |
| **Sprint 3** | **M3 (Bagian 1)** | WBS-3.1 (signal parser/validator), WBS-3.2 (deviation & Anti-FOMO), WBS-3.3 (dynamic 2% sizer), WBS-3.4 (order execution + fail-closed Algo SL) | Persiapan kontrak `Signals/Index`, `Trades/Index`, `Trades/Show` (badge `REGULAR` vs `ALGO_CONDITIONAL` + timeline) | Test suite parser (benchmark `< 10ms`), Anti-FOMO, dynamic sizing, dan fault-injection gagal SL | `WBS-3.1 -> WBS-3.2 -> WBS-3.3 -> WBS-3.4` |
| **Sprint 4** | **M3 Selesai + M4 Awal** | WBS-3.5 (50/30/20 Autopilot FSM + Emergency Close), WBS-3.6 (24h Circuit Breaker), WBS-3.7 (REST API), mulai WBS-4.1 (`stream.rs`) | WBS-5.1 (perluas `AppShell.tsx` & `types/index.ts`), integrasi `Signals`, `Trades` & verifikasi `Credentials`, `Risk` M1 (WBS-5.3, WBS-5.4) | WBS-3.8 (full lifecycle integration tests via `MockConnector` + concurrency double-click tests) | `WBS-3.4 -> WBS-3.5 -> WBS-3.8` |
| **Sprint 5** | **M4 Selesai + M5 Integrasi** | WBS-4.2 (`autopilot:run` & `reconcile` daemon + Docker services), WBS-4.3 (Telegram webhook/queue), WBS-4.4 (Zero-Slash Bot UX), WBS-4.5 (Market Data ingestion) | WBS-5.2 (perluas `Dashboard/Index` + reuse `/ws` Hub) & finalisasi WBS-5.4 (`MarketData/Index` + tautan `/chart`) | WBS-4.6 (WSS reconnect `< 3s`, `ALGO_UPDATE`, `deleteMessage < 500ms`) + setup Playwright E2E | `WBS-4.1 -> WBS-4.2 -> WBS-4.6` |
| **Sprint 6** | **M5 Cutover** | Bugfix hasil soak test & shadow run, WBS-5.7 (prosedur migrasi/re-onboarding) | Polish UX/WCAG 2.2 AA hasil audit Playwright | WBS-5.5 (Playwright E2E full suite), WBS-5.6 (48h Binance Testnet Soak Test), WBS-5.8 (Production Cutover) | `WBS-5.5 -> WBS-5.6 -> WBS-5.7 -> WBS-5.8` |

---

## 5. Matriks Keterlacakan Kebutuhan (`FR-01` .. `FR-29`)

| FR ID | Prioritas | Ringkasan Kebutuhan | Milestone | WBS Task IDs | Metode Verifikasi |
| :--- | :---: | :--- | :---: | :--- | :--- |
| **FR-01** | P0 | Auth Web session + Telegram `/start` linking | M1, M4 | WBS-1.2, WBS-1.3, WBS-1.7, WBS-4.4 | Feature test auth + Telegram `/start` |
| **FR-02** | P0 | AES-256-GCM vault, PBKDF2 600k + HKDF, AAD `user_id`, per-field tags, `zeroize` | M1 | WBS-1.4, WBS-1.8 | Unit test vault + tamper AAD test |
| **FR-03** | P0 | Live non-custodial check (`enableWithdrawals == false`, `canTrade`, `enableFutures`) | M2 | WBS-2.5, WBS-2.7, WBS-2.8 | Contract test `403 WITHDRAWAL_PERMISSION_NOT_ALLOWED` |
| **FR-04** | P0 | Telegram `deleteMessage < 500ms`, Redis temp blob 180s, key shredding | M1, M4 | WBS-1.4, WBS-2.7, WBS-4.4, WBS-4.6 | Telemetry `purge_ms` + DB shred assert |
| **FR-05** | P0 | Pluggable `ExchangeConnector`, `StreamAdapter`, `ConnectorRegistry` | M2 | WBS-2.1, WBS-2.6 | Trait compile & MockConnector swap test |
| **FR-06** | P0 | Binance V3 endpoints (`/fapi/v3/account`, `/positionRisk`, `/accountConfig`, `/v2/ticker/price`, signed `/leverageBracket`, unsigned `/listenKey`) | M2 | WBS-2.2, WBS-2.4, WBS-2.5, WBS-2.8 | Wiremock OpenAPI 3.0.2 contract suite |
| **FR-07** | P0 | Per-retry HMAC timestamp di dalam loop + `application/x-www-form-urlencoded` `POST`/`PUT` | M2 | WBS-2.2, WBS-2.8 | Wiremock retry timestamp delta test |
| **FR-08** | P0 | Unified regular + algo orders, parallel `openOrders` + `openAlgoOrders`, `ALGO_UPDATE` stream | M2, M4 | WBS-2.4, WBS-2.5, WBS-4.1, WBS-4.6 | Contract test merge + `ALGO_UPDATE` replay |
| **FR-09** | P0 | `round_to_tick` semua LIMIT/stop, `floor_to_step`, CM-UM `dualSidePosition`, error `-2021`/`-4067`/`-4068`/`-5047` | M2 | WBS-2.3, WBS-2.4, WBS-2.8 | Validator unit tests + error mapper tests |
| **FR-10** | P0 | Signal parser deterministik, NFKC cleanup, alias 1000x (`PEPE` -> `1000PEPEUSDT`) | M3 | WBS-3.1, WBS-3.8 | Corpus parser test + benchmark `< 10ms` |
| **FR-11** | P0 | Validasi hierarki LONG/SHORT, SL `0.10%..15.00%`, audit sinyal `REJECTED` | M3 | WBS-3.1, WBS-3.8 | Boundary unit test + DB audit check |
| **FR-12** | P0 | Deviation engine (Redis `< 1500ms` -> REST), `LIMIT > +0.20%` vs `MARKET`, entry range | M3 | WBS-3.2, WBS-3.8 | Unit & integration test deviasi |
| **FR-13** | P0 | `PENDING_APPROVAL` TTL 180s, kartu Telegram/Web, atomic Redis lock anti-double-click | M3, M4 | WBS-1.5, WBS-3.4, WBS-4.4, WBS-3.8 | Concurrent approval stress test |
| **FR-14** | P0 | Pre-flight Anti-FOMO guard (`TP1`, `SL`, `> 2.00%` -> `ABORTED_FOMO`) | M3 | WBS-3.2, WBS-3.4, WBS-3.8 | MockConnector live price jump test |
| **FR-15** | P0 | Dynamic 2% Position Sizer, `floor_to_step`, clamp `leverageBracket`, cek margin & notional | M3 | WBS-3.3, WBS-3.8 | Fixed-point decimal boundary tests |
| **FR-16** | P0 | Margin/leverage setup, entry order, immediate Algo SL, fail-closed emergency flatten | M3 | WBS-3.4, WBS-3.8 | Fault-injection SL failure -> flatten test |
| **FR-17** | P0 | Monitoring `WAITING_ENTRY` (`ORDER_TRADE_UPDATE` + 5s polling fallback) | M4 | WBS-4.2, WBS-4.6 | Mock stream fill + timeout cancel test |
| **FR-18** | P0 | 24/7 Autopilot FSM `50/30/20` (TP1->BEP, TP2->Trail, TP3->Close, SL hit) di bawah lifecycle lock | M3 | WBS-3.5, WBS-3.8 | Full state-machine integration suite |
| **FR-19** | P0 | Shared `!markPrice@arr@1s`, per-tenant User Data Stream (25m keep-alive, `< 3s` reconnect), 60s reconciler + CLI `autopilot:reconcile` | M4 | WBS-4.1, WBS-4.2, WBS-4.6 | Disconnect chaos test + 48h soak test |
| **FR-20** | P0 | Emergency Close 100% market + cancel semua regular & algo orders (API/Web/Telegram) | M3, M5 | WBS-3.5, WBS-3.7, WBS-5.3 | Integration + Playwright E2E test |
| **FR-21** | P0 | `daily_risk_ledgers`, Redis Sorted Set 24h rolling loss, auto-lock `exchange_accounts.circuit_breaker_status = 'LOCKED'` | M3 | WBS-3.6, WBS-3.8 | Multi-SL cumulative loss trigger test |
| **FR-22** | P0 | Auto-unlock 24h cooldown + manual reset (`confirm: true`) + audit `CIRCUIT_BREAKER_RESET` | M3, M4 | WBS-3.6, WBS-4.2, WBS-5.4 | Cooldown expiry + manual reset test |
| **FR-23** | P1 | Market data ingestion (`instruments`, `candles_1m`, `funding`, `oi`, `issues`) + REST API | M4 | WBS-1.2, WBS-4.5, WBS-4.6 | Scheduler run + gap detector test |
| **FR-24** | P1 | Web Dashboard Inertia v3 + React 19 + Tailwind v4 (`Auth`, `Dashboard`, `Credentials`, `Risk`, `Profile`, `Signals`, `Trades`, `MarketData` `[DONE]`) | M1 / M5 | WBS-1.7, WBS-5.1..5.5 | M1 auth/vault/risk tests + M5 Playwright E2E |
| **FR-25** | P1 | Real-time Web UI updates via reused Axum `/ws` Hub (`src/http/handlers/ws.rs`) + Redis Pub/Sub (`trade:user:{id}`, `risk:user:{id}`, `ticker:*`) | M5 | WBS-5.2, WBS-5.5 | `/ws` auto-subscribe auth test + live DOM update test |
| **FR-26** | P0 | Telegram Zero-Slash Policy (`/start` saja, persistent Reply Keyboard, `[Back]`/`[Cancel]`) | M4 | WBS-4.4, WBS-4.6 | Bot state flow & callback grammar test |
| **FR-27** | P2 | Bybit Linear & OKX Swap production connectors | M6+ | WBS-6.1 | Post-MVP contract test suite |
| **FR-28** | P2 | Paper trading mode via `MockConnector` + live mark price feed | M6+ | WBS-6.2 | Post-MVP simulation test |
| **FR-29** | P2 | Custom TP split, DCA laddering, VIP channel auto-approve whitelist | M6+ | WBS-6.3 | Post-MVP feature test |
| **FR-30** | P1 | Full-viewport `TerminalShell`, 7 chart styles, Volume, countdown, UTC clock + timezone sync, PNG export (`[DONE]`) | M-Chart | WBS-C1 | `chart_api.rs`, `npm run types:check`, `npm run build` |
| **FR-31** | P1 | TimescaleDB 10 timeframes (`1m`..`1w`) + 9 Web Worker indicators (`EMA..SUPERTREND`) + `/ws` hub (`[DONE]`) | M-Chart | WBS-C1, WBS-C2 | `chart_api.rs`, `market_stream.rs`, `chart_models.rs` |
| **FR-32** | P1 | Multi-watchlist CRUD & real-time Ticker / Mark Price / Funding Rate / 52w Range stats (`[DONE]`) | M-Chart | WBS-C2 | `watchlists_api.rs`, `chart_api.rs` |
| **FR-33** | P1 | 9 persisted `ISeriesPrimitive` drawing tools + `ruler`, Undo/Redo & layout persistence (`[DONE]`) | M-Chart | WBS-C3 | `drawings_api.rs`, `chart_api.rs` |
| **FR-34** | P1 | Price alerts (`crossing_up`/`down`/`crossing`, WS toast + Telegram), Bar Replay & keyboard shortcuts (`[DONE]`) | M-Chart | WBS-C4 | `alerts_api.rs`, `market_stream.rs` |

---

## 6. Exit Criteria & Definition of Done (DoD)

### 6.1 Global Engineering Gate (Berlaku untuk Setiap PR / Milestone)
Setiap task hanya boleh ditandai `[DONE]` apabila lulus seluruh verifikasi di dalam container Docker:
- `[ ]` `docker compose exec app cargo fmt --check` lulus tanpa diff.
- `[ ]` `docker compose exec app cargo clippy --all-targets -- -D warnings` lulus dengan `0` warnings.
- `[ ]` `docker compose exec app cargo test` seluruh unit & integration tests hijau (`100%` pass).
- `[ ]` Nol penggunaan tipe `f32`/`f64` pada kode finansial (`src/exchange/`, `src/services/position_sizer.rs`, `src/actions/`).
- `[ ]` Nol kredensial plaintext muncul pada output `tracing` logs, error responses, atau Inertia page props.

### 6.2 Exit Criteria Spesifik per Milestone

| Milestone | Exit Criteria / Syarat Lulus Milestone |
| :--- | :--- |
| **M1** | Semua migrasi PostgreSQL 17 berjalan bersih pada database kosong (`migrate:fresh`); test isolasi tenant `#[policy]` mengembalikan `404` untuk akses silang; unit test `CryptoVault` membuktikan AAD tamper gagal dan key shredding menghapus seluruh ciphertext/salt/tag; `/api/v1/health/ready` mengembalikan `200 OK` memverifikasi PG 17 & Redis 7. |
| **M2** | `ConnectorRegistry` dapat menukar `BinanceConnector` dan `MockConnector` tanpa mengubah caller; contract test wiremock memverifikasi `100%` kepatuhan Binance OpenAPI 3.0.2 (`/fapi/v3/*`, `x-www-form-urlencoded`, per-retry HMAC timestamp, unsigned `listenKey`, parallel merge `openOrders` + `openAlgoOrders`, authenticated `leverageBracket`, `round_to_tick` pada `LIMIT`, CM-UM `dualSidePosition`, dan pemetaan `-2021`/`-4067`/`-4068`/`-5047`). |
| **M3** | Benchmark parser P95 `< 10 ms`; concurrent stress test approval membuktikan `0` order duplikat; fault-injection test via `MockConnector` membuktikan `100%` emergency flatten saat Algo SL gagal; seluruh skenario Given-When-Then `US-02`..`US-06` lulus otomatis di `cargo test`. |
| **M4** | Daemon `autopilot:run` berjalan stabil di container terpisah; simulasi putus koneksi WSS pulih dalam `< 3 detik`; event `ALGO_UPDATE` memicu transisi SL/BEP tanpa false `CANCELED` saat 60s reconciler berjalan; pesan Telegram berisi API secret terhapus `< 500 ms`; pipeline `candles_1m` + `market_funding_rates` + `market_open_interest` + `market_data_issues` terisi dan terbaca lewat `/api/v1/market/*`. |
| **M5** | `npm run build` (Vite Plus) & `Dockerfile --target prod` (`debian:trixie-slim`) sukses tanpa error; Playwright E2E suite untuk seluruh halaman Web Dashboard lulus `100%`; **48-jam Binance Testnet Soak Test** lulus dengan `0` naked positions, `0` false reconcile SL, `0` `-1021`; Shadow Run parity terhadap `crypto-bot-v2` terverifikasi; Go/No-Go checklist di `RISK_REGISTER.md` disetujui sebelum cutover. |
