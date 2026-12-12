# System Architecture & Exchange Connector Blueprint - `crypto-rust`

- **Versi Dokumen:** 1.2.0
- **Status:** Active Technical Blueprint + M1-M4 + M-Chart (`/chart`) Implemented Architecture `[DONE]`
- **Target Repositori:** `/home/yann/apps/repos/crypto-rust`
- **Stack:** `laravel-rust 0.1.5` | Rust `1.100.1` (Edition 2024) | Tokio & Axum | `mimalloc` | PostgreSQL 17 + TimescaleDB | Redis 7 | Inertia v3 (`@inertiajs/react ^3.8.0`) | React 19 | TypeScript 5.9 | Lightweight Charts `^5.3.0` | Tailwind CSS v4 | Vite Plus (`vite-plus 1.8.0`)
- **Terakhir Diperbarui:** 2026-12-08

---

## 1. System Overview

`crypto-rust` adalah aplikasi modular full-stack berbasis **`laravel-rust 0.1.5`** yang menyatukan mesin eksekusi trading futures multi-tenant, manajemen risiko 24/7, pipeline ingesti market data, Telegram Bot (Zero-Slash UI), serta Web Dashboard (Inertia v3 + React 19) dalam satu codebase Rust berkinerja tinggi.

Prinsip arsitektur utama:
1. **Single Writer Domain FSM:** Seluruh transisi status trade (`PENDING_APPROVAL -> APPROVED -> EXECUTING -> WAITING_ENTRY -> OPEN -> TP1_HIT -> TP2_HIT -> CLOSED / SL_HIT`) hanya dimutasi oleh domain actions (`src/actions/`) di bawah proteksi Redis distributed lock (`lock:trade:lifecycle:{trade_id}`). Worker WebSocket dan scheduler tidak pernah memutasi state trade secara langsung tanpa melewati pipeline terkunci.
2. **Pluggable 3-Layer Exchange Connector (`src/exchange/`):** Terinspirasi dari pola 3-layer `odoo18_gateway` yang diadaptasi ke async Rust traits, seluruh detail protokol exchange (HTTP signing, retry, endpoint splitting, error codes, WebSocket payload) diisolasi penuh di dalam modul konektor per provider.
3. **Binance Futures (USDⓈ-M) OpenAPI 3.0.2 Full Compliance:** Menyatukan dualisme order regular (`/fapi/v1/order`) dan order kondisional (`/fapi/v1/algoOrder`), mendukung `/fapi/v3/*`, per-retry HMAC signing, `ALGO_UPDATE` stream events, serta kesadaran integrasi CM-UM (`2026-06-30`) atas `dualSidePosition`.
4. **Fixed-Point Financial Math:** Seluruh harga, kuantitas, margin, PnL, dan fee diproses menggunakan `rust_decimal::Decimal` dan dipersistensikan ke PostgreSQL `NUMERIC(18, 8)`.

---

## 2. High-Level System Architecture Diagram

```mermaid
flowchart TD
    subgraph Clients["Client & Signal Channels"]
        TGUser["Telegram Trader (Mobile/Desktop)"]
        WebUser["Web Operator (Browser SPA via Inertia v3)"]
        VIPChan["VIP Signal Channels"]
    end

    subgraph Edge["Ingress & Reverse Proxy"]
        Proxy["Cloudflare Tunnel / Reverse Proxy (TLS 1.3)"]
    end

    subgraph AppCluster["crypto-rust Application Runtime (laravel-rust 0.1.5 / Rust 1.100.1)"]
        WebAPI["HTTP Server (crypto-rust serve / Axum)\n- Inertia v3 Web Dashboard Routes\n- REST API (/api/v1/*)\n- Telegram Webhook (/api/v1/webhooks/telegram)\n- Internal Stream Ingress & Health Probes"]
        QueueWorker["Queue Worker (crypto-rust queue:work)\n- Async Telegram Update Processing\n- Notification Fan-out\n- Market Data Backfill Jobs"]
        AutopilotDaemon["Autopilot & Stream Supervisor (autopilot:run)\n- Shared Public Mark Price WS (!markPrice@arr@1s)\n- Per-Tenant User Data Stream Supervisor\n- Waiting Entry Poller & 60s Reconciler\n- Circuit Breaker Janitor & Heartbeat"]
        DomainCore["Domain Core (src/actions & src/services)\n- Signal Parser & Hierarchy Validator\n- Deviation & Anti-FOMO Guard\n- Dynamic 2% Position Sizer\n- Lifecycle FSM & Risk Ledger\n- AES-256-GCM Crypto Vault (zeroize)"]
        ExchangeHub["Pluggable Exchange Layer (src/exchange)\n- ExchangeConnector & StreamAdapter Traits\n- ConnectorRegistry (Binance, Mock, Future Bybit/OKX)"]
    end

    subgraph DataStores["Persistence & In-Memory State"]
        PG["PostgreSQL 17\n- Multi-tenant Accounts & Encrypted Vault\n- Signals, Trades, Unified Orders, Risk Ledgers\n- Append-only trade_events & Market Data"]
        RD["Redis 7 (AOF)\n- Distributed Locks (SET NX EX + Lua)\n- Live Mark Price Ticker Cache\n- Rolling 24h Loss Sorted Sets\n- Queue & Session/Card State"]
    end

    subgraph External["External APIs"]
        BinanceREST["Binance USDⓈ-M REST (fapi.binance.com / sapi)"]
        BinanceWS["Binance Futures WSS (fstream.binance.com)"]
        TelegramAPI["Telegram Bot API (api.telegram.org)"]
    end

    VIPChan -.->|Forward Raw Text| TGUser
    TGUser -->|Bot Interactions| TelegramAPI
    TelegramAPI -->|Webhook POST + Secret Header| Proxy
    WebUser -->|HTTPS / Inertia XHR / WS| Proxy
    Proxy --> WebAPI

    WebAPI --> DomainCore
    QueueWorker --> DomainCore
    AutopilotDaemon -->|POST /internal/stream-events or Locked Action| DomainCore

    DomainCore --> PG
    DomainCore --> RD
    DomainCore --> ExchangeHub
    AutopilotDaemon --> ExchangeHub
    AutopilotDaemon --> RD

    ExchangeHub <-->|Signed REST / x-www-form-urlencoded| BinanceREST
    ExchangeHub <-->|WSS Mark Price & User Data Stream| BinanceWS
    DomainCore -->|Send / Edit / Delete Messages| TelegramAPI
```

---

## 3. Directory & Module Layout (`crypto-rust`)

Struktur direktori mengikuti konvensi `laravel-rust 0.1.5` di `/home/yann/apps/repos/crypto-rust`. Modul di bawah ini mencerminkan kondisi aktual repositori (hanya halaman Web M5 dan konektor P2 yang masih bertanda `[Planned M5]` / `[Planned P2]`):

```text
crypto-rust/
├── Cargo.toml                         # laravel-rust, mimalloc, tokio, tokio-tungstenite, axum/reqwest, rust_decimal, aes-gcm, pbkdf2, hkdf, zeroize, sha2, hmac, uuid, thiserror
├── Dockerfile                         # Multi-stage: dev, builder (npm run build + cargo build --release), prod (debian:trixie-slim)
├── docker-compose.yml                 # app (8095->8000), market_worker (market:ingest), postgres (timescale/timescaledb:latest-pg17), redis:7-alpine
├── package.json                       # Inertia v3, React 19, lightweight-charts ^5.3.0, Tailwind v4, TypeScript 5.9, Vite Plus
├── vite.config.ts                     # vite-plus + laravel-vite-plugin + inertia + react + tailwindcss
├── docs/                              # Blueprint & specs (PRD.md, ARCHITECTURE.md, ADR-001, DATA_AND_API_SPEC.md, WBS_AND_ROADMAP.md, RISK_REGISTER.md)
├── DESIGN.md                          # Obsidian Nebula Design System + Section 18 (/chart TerminalShell)
├── database/
│   ├── migrations/                    # 12 forward-only migrations (0001 starter, 2026_12_04 M1 Vault/Risk, 2026_12_05..06 TimescaleDB & /chart)
│   └── seeders/mod.rs
├── tests/                             # 13 integration/API test suites (#[laravel::test]: chart_api, alerts_api, drawings_api, watchlists_api, market_stream, risk, auth, credentials, telegram, settings, api, chart_models, welcome)
├── resources/
│   ├── css/app.css                    # Tailwind CSS v4 (@import 'tailwindcss'; @theme Obsidian tokens)
│   ├── views/app.html                 # Root HTML template untuk Inertia
│   └── js/
│       ├── app.tsx                    # Inertia v3 client entry point
│       ├── layouts/
│       │   ├── AppShell.tsx           # Layout dashboard standar
│       │   └── TerminalShell.tsx      # Full-viewport 100dvh charting shell (/chart)
│       ├── hooks/
│       │   └── useChartShortcuts.ts   # Keyboard shortcuts terminal charting
│       ├── lib/
│       │   ├── chart/transforms.ts    # Transforms 7 chart style (Candlestick, Hollow, Heikin Ashi, OHLC, Line, Area, Baseline)
│       │   ├── indicators/            # types.ts, registry.ts, calculations.ts, useIndicatorEngine.ts, worker.ts (Web Worker offload)
│       │   └── drawings/              # types.ts, DrawingPrimitive.ts (ISeriesPrimitive), useDrawingStore.ts (Undo/Redo + API sync)
│       ├── components/
│       │   └── chart/                 # TopToolbar, LeftDrawingRail, RightPanel, BottomBar, TradingChart, WatchlistPanel, SymbolDetailsCard, AlertsPanel, AlertModal, IndicatorModal, SymbolSearchModal, DrawingToolbar, ReplayControlBar
│       ├── types/index.ts             # Shared TypeScript interfaces sinkron dengan Rust props
│       └── pages/
│           ├── Auth/                  # [DONE M1] Login, Register
│           ├── Dashboard/Index.tsx    # [DONE M1] Dashboard ringkasan status (diperluas M5 tanpa rebuild)
│           ├── Chart/Index.tsx        # [DONE M-Chart] Terminal /chart Obsidian Pro (Phase 1-4)
│           ├── Credentials/Index.tsx  # [DONE M1] Exchange vault manager
│           ├── Risk/Index.tsx         # [DONE M1] Risk settings & circuit breaker reset
│           ├── Profile/Index.tsx      # [DONE M1] Profil user & Telegram linking
│           ├── Signals/               # [Planned M5] Paste, parser & riwayat sinyal (Index.tsx)
│           ├── Trades/                # [Planned M5] Lifecycle trade, orders regular/algo & emergency close (Index.tsx, Show.tsx)
│           └── MarketData/            # [Planned M5] Explorer funding rates, open interest & market_data_issues (Index.tsx)
└── src/
    ├── main.rs                        # Global MiMalloc + app::configure().run()
    ├── lib.rs                         # Module declarations
    ├── app.rs                         # Application::configure() (migrations, auth, routing, middleware)
    ├── config/services.rs             # Sentry, Vault, Telegram config structs
    ├── models/                        # user, exchange, exchange_account, exchange_credential_secret, trading_profile, telegram_identity, daily_risk_ledger, trade_event, instrument, chart_layout, layout_indicator, watchlist, chart_drawing, price_alert (+ mod.rs)
    ├── exchange/                      # 3-Layer Exchange Connector foundation
    │   ├── mod.rs, traits.rs, types.rs, errors.rs, registry.rs
    │   └── connectors/
    │       ├── mock.rs                # MockConnector aktif (verifikasi kredensial sementara)
    │       ├── binance/               # [DONE M2] client, connector, parser, validator; [DONE M4] stream.rs
    │       └── bybit/, okx/           # [Planned P2] Multi-exchange expansion
    ├── services/
    │   ├── crypto_vault.rs            # AES-256-GCM + PBKDF2 + HKDF + zeroize
    │   ├── redis_risk.rs              # Rolling 24h loss & circuit breaker lock
    │   ├── telegram.rs                # Telegram Bot API client
    │   ├── binance_market_stream.rs   # Binance USD-M WS stream client (@kline_1m, !ticker@arr, !markPrice@arr@1s)
    │   ├── kline_aggregator.rs        # Candle aggregation, Redis live cache, Pub/Sub publisher
    │   ├── price_alert_evaluator.rs   # Evaluasi price_alerts + WS toast & Telegram notification
    │   ├── signal_parser.rs           # [DONE M3] Deterministic parser, NFKC cleanup & hierarchy validator
    │   ├── deviation.rs               # [DONE M3] Live mark price lookup (Redis/REST) & MARKET/LIMIT deviation
    │   ├── anti_fomo.rs               # [DONE M3] Pre-flight Anti-FOMO guard (TP1/SL/>2% abort)
    │   └── position_sizer.rs          # [DONE M3] Dynamic 2% equity sizer, step_size & leverageBracket clamp
    ├── actions/                       # Domain business actions: candles, instruments, instrument_stats, layouts, watchlists, drawings, alerts, credentials, risk, settings, telegram
    │   ├── autopilot.rs               # [DONE M4] Mark price trigger scan, entry poller, 60s reconciler & janitor
    │   ├── execution.rs               # [DONE M3] Approval lock, margin/leverage setup, entry + fail-closed Algo SL
    │   ├── lifecycle.rs               # [DONE M3] 24/7 Autopilot 50/30/20 FSM, BEP/Trailing SL & emergency close
    │   ├── market_data.rs             # [DONE M4] Funding rate, open interest sync & gap/issue detector
    │   ├── signals.rs                 # [DONE M3] Parse signal orchestrator & persistence
    │   ├── telegram_bot.rs            # [DONE M4] Zero-slash Telegram bot UX, Reply/Inline keyboards & 2-step API onboarding
    │   └── trades.rs                  # [DONE M3] Trade queries & approval/reject/close transitions
    ├── console/                       # CLI & Worker commands: market_ingest, sync_instruments, backfill_candles
    │   ├── autopilot_run.rs           # [DONE M4] Long-running daemon (5 supervised Tokio tasks)
    │   ├── autopilot_reconcile.rs     # [DONE M4] One-shot CLI autopilot:reconcile
    │   └── market_sync.rs             # [DONE M4] Scheduled CLI market:sync-funding & market:sync-open-interest
    ├── jobs/                          # Async queue jobs (laravel::queue)
    │   └── process_telegram_update.rs # [DONE M4] Async Telegram update processor
    ├── events/ & listeners/           # [Planned M5] Domain events -> Redis Pub/Sub (/ws Hub) & notifikasi Telegram
    ├── http/
    │   ├── envelope.rs                # Standard JSON success/error envelope
    │   ├── middleware/                # handle_inertia_requests.rs (M1, diperluas M5), trace_id.rs, telegram_secret.rs, internal_token.rs [DONE M3]
    │   └── handlers/
    │       ├── chart.rs, ws.rs        # Inertia /chart handler & Axum /ws CandlePubSubHub (diperluas M5: trade:user:*, risk:user:*)
    │       ├── dashboard.rs, auth.rs, risk.rs, credentials.rs, profile.rs  # [DONE M1] (dashboard.rs diperluas M5; [Planned M5]: signals.rs, trades.rs, market_data.rs)
    │       └── api/                   # instruments, candles, layouts, watchlists, drawings, alerts, health, users, risk, credentials, webhooks
    │           ├── signals.rs         # [DONE M3] POST /signals/parse, GET /signals, GET /signals/{id}
    │           ├── trades.rs          # [DONE M3] GET /trades, GET /trades/{id}, approve, reject, emergency-close
    │           ├── market.rs          # [DONE M4] GET /api/v1/market/{funding-rates,open-interest,issues}
    │           └── internal.rs        # [DONE M3] POST /api/v1/internal/stream-events (InternalTokenMiddleware)
    └── routes/                        # web.rs, api.rs, channels.rs (stub; real-time Dashboard/Trades/Risk M5 reuse /ws Hub di handlers/ws.rs + Redis Pub/Sub)
```

---

## 4. Pluggable Exchange Connector Architecture (3-Layer Pattern)

Diadaptasi dari pola arsitektur 3-layer `odoo18_gateway` dan dimodernisasi untuk async Rust, desain ini memisahkan kontrak bisnis, logika spesifik provider, dan orkestrasi domain secara ketat.

### 4.1 Layer 1: Core Contracts (`src/exchange/`)

#### A. Canonical Provider & Order Abstraction (`types.rs`)
Seluruh tipe uang dan harga menggunakan `rust_decimal::Decimal`:
- `ExchangeProvider`: `BinanceFutures`, `BybitLinear`, `OkxSwap`, `Mock`.
- `OrderCategory`:
  - `Regular`: Order langsung ke matching engine (`MARKET`, `LIMIT`).
  - `AlgoConditional`: Order kondisional berbasis trigger (`STOP`, `STOP_MARKET`, `TAKE_PROFIT`, `TAKE_PROFIT_MARKET`, `TRAILING_STOP_MARKET`).
- `UnifiedOrder`: Representasi tunggal yang menyatukan `exchange_order_id: Option<u64>`, `exchange_algo_id: Option<u64>`, `client_order_id: String`, `category: OrderCategory`, `order_type`, `status`, `price`, `trigger_price`, `activate_price`, `callback_rate`, `working_type`, `quantity`, `executed_quantity`, `avg_price`, `reduce_only`, `close_position`, dan `raw_payload: serde_json::Value`.
- `AccountSnapshot`: `total_margin_balance`, `available_balance`, `wallet_balance`, `unrealized_pnl`, `can_trade`, `multi_assets_margin`.
- `AccountConfig`: `dual_side_position: bool` (Hedge vs One-Way Mode), `multi_assets_margin: bool`, `fee_tier: i32`.
- `IncomeRecord` & `IncomeType`: Record histori income bursa (`RealizedPnl`, `Commission`, `FundingFee`, `Transfer`, `WelcomeBonus`, `InsuranceClear`, `Other`) untuk kalkulasi Gross & Net Realized PnL.
- `SymbolRules`: `symbol`, `tick_size`, `step_size`, `min_qty`, `max_qty`, `min_notional`, `price_precision`, `quantity_precision`, `max_leverage`, `leverage_brackets: Vec<LeverageBracket>`.
- `NormalizedStreamEvent`:
  - `MarkPriceTick { symbol, mark_price, event_time_ms }`
  - `OrderUpdate { category: OrderCategory, order: UnifiedOrder, realized_pnl, commission }`
  - `AccountUpdate { reason, balances, positions }`
  - `StreamExpired` (memicu rotasi `listenKey` instan)

#### B. Canonical `ExchangeConnector` & `StreamAdapter` Traits (`traits.rs`)
```rust
#[async_trait]
pub trait ExchangeConnector: Send + Sync {
    fn provider(&self) -> ExchangeProvider;
    fn is_testnet(&self) -> bool;

    // Credential & Account Inspection
    async fn verify_credentials(&self) -> Result<CredentialVerification, ExchangeError>;
    async fn get_account_snapshot(&self) -> Result<AccountSnapshot, ExchangeError>;
    async fn get_account_config(&self) -> Result<AccountConfig, ExchangeError>;
    async fn get_positions(&self, symbol: Option<&str>) -> Result<Vec<PositionInfo>, ExchangeError>;
    async fn get_income_history(&self, req: IncomeHistoryRequest) -> Result<Vec<IncomeRecord>, ExchangeError>;

    // Market & Filter Metadata
    async fn get_mark_price(&self, symbol: &str) -> Result<MarkPriceQuote, ExchangeError>;
    async fn get_all_mark_prices(&self) -> Result<Vec<MarkPriceQuote>, ExchangeError>;
    async fn get_symbol_rules(&self, symbol: &str) -> Result<SymbolRules, ExchangeError>;
    async fn get_leverage_brackets(&self, symbol: &str) -> Result<Vec<LeverageBracket>, ExchangeError>;

    // Symbol Configuration & Unified Orders
    async fn set_margin_type(&self, symbol: &str, margin_type: MarginType) -> Result<(), ExchangeError>;
    async fn set_leverage(&self, symbol: &str, leverage: u32) -> Result<u32, ExchangeError>;
    async fn place_order(&self, req: PlaceOrderRequest) -> Result<UnifiedOrder, ExchangeError>;
    async fn get_order(&self, query: OrderQuery) -> Result<UnifiedOrder, ExchangeError>;
    async fn get_open_orders(&self, symbol: Option<&str>) -> Result<Vec<UnifiedOrder>, ExchangeError>;
    async fn cancel_order(&self, query: OrderQuery) -> Result<UnifiedOrder, ExchangeError>;
    async fn cancel_all_open_orders(&self, symbol: &str) -> Result<u32, ExchangeError>;

    // Historical Market Data Ingestion
    async fn get_klines(&self, req: KlinesRequest) -> Result<Vec<CandleBar>, ExchangeError>;
    async fn get_funding_rates(&self, req: FundingRateRequest) -> Result<Vec<FundingRatePoint>, ExchangeError>;
    async fn get_open_interest_hist(&self, req: OpenInterestRequest) -> Result<Vec<OpenInterestPoint>, ExchangeError>;

    // User Data Stream Lifecycle
    async fn create_user_stream_key(&self) -> Result<String, ExchangeError>;
    async fn keepalive_user_stream_key(&self, key: &str) -> Result<(), ExchangeError>;
    async fn close_user_stream_key(&self, key: &str) -> Result<(), ExchangeError>;
}

#[async_trait]
pub trait StreamAdapter: Send + Sync {
    async fn connect_mark_price_stream(&self) -> Result<EventStream, ExchangeError>;
    async fn connect_user_data_stream(&self, stream_key: &str) -> Result<EventStream, ExchangeError>;
}
```

#### C. Canonical `ExchangeError` Hierarchy (`errors.rs`)
Memakai `thiserror`:
- `AuthenticationFailed { code, message }` (cth: `-1022`, `-2014`, `-2015`)
- `TimestampOutOfWindow` (`-1021`)
- `WithdrawalPermissionForbidden` (blokir non-custodial saat `enableWithdrawals == true`)
- `RateLimited { retry_after_ms }` (`418`, `429`, `-1003`, `-1015`)
- `InsufficientMargin { code, message }` (`-2018`, `-2019`)
- `FilterViolation { field, message }` (`-1111`, `-4003`, `-4014`, `-4015`, `-4164`, atau lokal dari `validator.rs`)
- `ImmediateTriggerRejected { code, message }` (`-2021`: order akan langsung terpicu saat ditempatkan)
- `PositionModeConflict { code, message }` (`-4067`, `-4068`: tidak dapat mengubah mode/leverage saat ada open orders atau posisi aktif, termasuk lintas CM-UM)
- `AlgoOrderRejected { code, message }` (`-5047` dan error spesifik conditional algo order)
- `OrderNotFound` (`-2011`, `-2013`)
- `SymbolNotFound(String)` (`-1121`)
- `NetworkTimeoutOrTransport(String)`
- `UpstreamUnavailable(u16, String)`

#### D. `ConnectorRegistry` (`registry.rs`)
Factory terpusat di application container yang:
- Menyediakan shared unauthenticated public connector untuk market data & mark price per provider.
- Membangun short-lived authenticated connector dari decrypted tenant credentials (dengan `SecretString` / `Zeroizing<String>` sehingga secret otomatis terhapus dari memori saat session/scope selesai).

---

### 4.2 Layer 2: Per-Provider Implementation (`src/exchange/connectors/binance/`)

Setiap provider dipecah secara disiplin menjadi 5 file dengan tanggung jawab tunggal:

1. **`client.rs` (Transport, Signing, Retry & Rate Limit):**
   - Menangani base URL mainnet (`https://fapi.binance.com`, `https://api.binance.com` untuk SAPI `apiRestrictions`) dan testnet (`https://testnet.binancefuture.com`).
   - **Per-Retry Timestamp & HMAC Signing:** Tipe security request dibedakan secara eksplisit: `SecurityMode::None` (public), `SecurityMode::ApiKeyOnly` (`USER_STREAM` untuk `/fapi/v1/listenKey`), dan `SecurityMode::Signed` (`USER_DATA` / `TRADE`). Untuk `Signed`, `timestamp = now_ms()` dan `HMAC-SHA256` dihitung ulang **di dalam loop setiap percobaan retry** sehingga error `-1021` tidak terjadi akibat backoff delay.
   - **Strict Body Encoding:** Untuk `POST` dan `PUT`, parameter terenkode di body dengan header `Content-Type: application/x-www-form-urlencoded`; untuk `GET` dan `DELETE`, parameter dikirim melalui query string.
   - **Rate-Limit Awareness:** Membaca header `X-MBX-USED-WEIGHT-1M` dan `X-MBX-ORDER-COUNT-10S/1M`, serta memproses `Retry-After` pada HTTP `429`/`418` dengan exponential backoff + jitter (hanya retry otomatis untuk operasi idempoten atau dengan `clientOrderId` unik).

2. **`validator.rs` (Exchange Filter & Pre-Flight Rule Validator):**
   - Menerapkan `round_to_tick(price, tick_size)` pada **semua** order `LIMIT`, `STOP`, `STOP_MARKET`, `TAKE_PROFIT`, `TAKE_PROFIT_MARKET`, dan `activatePrice` pada `TRAILING_STOP_MARKET` (menghilangkan bug `crypto-bot-v2` di mana entry `LIMIT` tidak di-round ke tick).
   - Menerapkan `floor_to_step(qty, step_size)` dan memeriksa `min_qty`, `max_qty`, serta `qty * effective_price >= min_notional`.
   - Memvalidasi kelengkapan parameter `AlgoConditional` (cth: `TRAILING_STOP_MARKET` membutuhkan `callbackRate` valid `0.1..=10.0` dan optional `activatePrice`).
   - Memeriksa kesesuaian `positionSide` terhadap `AccountConfig.dual_side_position` (jika One-Way Mode `dualSidePosition=false`, paksa `positionSide=BOTH`; jika Hedge Mode `dualSidePosition=true`, wajib `LONG` atau `SHORT` eksplisit).

3. **`parser.rs` (`RequestParser`, `ResponseParser`, `ErrorMapper`):**
   - `BinanceRequestParser`: Mengonversi `PlaceOrderRequest` ke target endpoint:
     - `MARKET` / `LIMIT` -> `POST /fapi/v1/order` (`newClientOrderId`, `newOrderRespType=RESULT`).
     - `STOP` / `STOP_MARKET` / `TAKE_PROFIT` / `TAKE_PROFIT_MARKET` / `TRAILING_STOP_MARKET` -> `POST /fapi/v1/algoOrder` dengan `algoType=CONDITIONAL`, `triggerPrice`, `workingType` (`MARK_PRICE` default), `clientAlgoId`, serta `activatePrice`/`callbackRate` bila applicable.
   - `BinanceResponseParser`: Menormalisasi JSON dari `/fapi/v3/account`, `/fapi/v3/positionRisk`, `/fapi/v1/accountConfig`, `/fapi/v2/ticker/price`, `/fapi/v1/order`, `/fapi/v1/algoOrder`, `/fapi/v1/openOrders`, dan `/fapi/v1/openAlgoOrders` ke struct kanonik.
   - `BinanceErrorMapper`: Memetakan JSON `{"code": -XXXX, "msg": "..."}` dan HTTP status ke `ExchangeError` (termasuk `-2021`, `-4067`, `-4068`, `-5047`).

4. **`connector.rs` (Public Trait Implementation):**
   - Mengimplementasikan `ExchangeConnector`.
   - **`get_open_orders` Parallel Merge:** Memanggil `GET /fapi/v1/openOrders` dan `GET /fapi/v1/openAlgoOrders` secara paralel lewat `tokio::try_join!`, menggabungkan hasilnya menjadi `Vec<UnifiedOrder>` tanpa duplikasi.
   - **Unified `get_order` & `cancel_order`:** Mengarahkan langsung ke endpoint regular atau algo berdasarkan `OrderCategory` yang tersimpan di DB, dengan fallback cerdas jika category tidak diketahui.
   - **Unified `cancel_all_open_orders`:** Memanggil `DELETE /fapi/v1/allOpenOrders` **dan** `DELETE /fapi/v1/algoOpenOrders` secara paralel dan tidak menelan error kritis secara diam-diam.
   - **Authenticated `get_leverage_brackets`:** Selalu menggunakan tenant authenticated connector (atau explicit signed config) karena `GET /fapi/v1/leverageBracket` adalah endpoint `USER_DATA` (`signed=true`), bukan public client.

5. **`stream.rs` (`StreamAdapter` WebSocket Normalization):**
   - Menghubungkan stream publik `!markPrice@arr@1s` dan memancarkan `NormalizedStreamEvent::MarkPriceTick`.
   - Menghubungkan stream privat `/ws/{listenKey}` dan memproses:
     - `"ORDER_TRADE_UPDATE"` -> `NormalizedStreamEvent::OrderUpdate` (`OrderCategory::Regular`)
     - **`"ALGO_UPDATE"`** -> `NormalizedStreamEvent::OrderUpdate` (`OrderCategory::AlgoConditional`, membaca field `algoId`, `clientAlgoId`, `algoStatus`, `triggerPrice`, `actualOrderId`)
     - `"ACCOUNT_UPDATE"` -> `NormalizedStreamEvent::AccountUpdate`
     - `"listenKeyExpired"` -> `NormalizedStreamEvent::StreamExpired`

---

## 5. Request / Response / Error Parsing Pipeline

```mermaid
flowchart LR
    Domain["Domain Action\n(Execution / Lifecycle / Reconcile)"] -->|"PlaceOrderRequest / OrderQuery"| Validator["validator.rs\n- round_to_tick (ALL Limit/Stop)\n- floor_to_step & minNotional\n- dualSidePosition Check"]
    Validator -->|Validated Request| ReqParser["parser.rs (RequestParser)\n- Regular -> /fapi/v1/order\n- Algo -> /fapi/v1/algoOrder"]
    ReqParser -->|Endpoint + Form/Query Params| Client["client.rs (Transport)\n- Retry Loop\n- Fresh timestamp + HMAC inside loop\n- x-www-form-urlencoded POST/PUT\n- Rate limit & 429/418 backoff"]
    Client -->|HTTP 2xx JSON| RespParser["parser.rs (ResponseParser)\n- Normalisasi ke UnifiedOrder / Snapshot"]
    Client -->|HTTP 4xx/5xx Error JSON| ErrMapper["parser.rs (ErrorMapper)\n- Map -1021, -2021, -4067, -4068, -5047"]
    RespParser --> Result["Result<T, ExchangeError>"]
    ErrMapper --> Result
    Result --> Domain
```

---

## 6. Binance Futures (USDⓈ-M) OpenAPI 3.0.2 Compliance Matrix

Matriks berikut memastikan seluruh gap pada `crypto-bot-v2` terselesaikan secara tuntas di `crypto-rust`:

| Area / Fitur | Gap pada Legacy `crypto-bot-v2` | Solusi Penuh di `crypto-rust` (OpenAPI 3.0.2) |
| :--- | :--- | :--- |
| **Account Balance & Margin** | Menggunakan `/fapi/v2/account` | Migrasi ke **`GET /fapi/v3/account`** (signed `USER_DATA`). |
| **Position Risk & Exposure** | Menggunakan `/fapi/v2/positionRisk` | Migrasi ke **`GET /fapi/v3/positionRisk`** (signed `USER_DATA`). |
| **Realized PnL & Income History** | Tidak tersedia; hanya melacak PnL trade lokal | Memanggil **`GET /fapi/v1/income`** (signed `USER_DATA`, weight 30, pagination hingga 5 halaman / 5.000 record dengan deduplikasi) di `src/actions/exchange_balance.rs` untuk menghitung Gross Realized PnL (`REALIZED_PNL`) dan Net Realized PnL (`REALIZED_PNL + COMMISSION + FUNDING_FEE`) beserta flagging fee non-USDT (mis. `BNB`). |
| **Account Configuration** | Tidak ada; asumsi One-Way Mode | Memanggil **`GET /fapi/v1/accountConfig`** dan/atau `GET /fapi/v1/positionSide/dual` untuk membaca `dualSidePosition`, `multiAssetsMargin`, dan `feeTier`. |
| **Ticker Price Fallback** | Hanya menggunakan `/fapi/v1/premiumIndex` | Memakai **`GET /fapi/v2/ticker/price`** untuk ticker harga terbaru sebagai pelengkap `/fapi/v1/premiumIndex` mark price. |
| **Algo Conditional Orders** | `place_order` mengirim ke `/fapi/v1/algoOrder`, namun `activatePrice` tidak didukung & status tracking tercampur | Dukungan penuh **`POST /fapi/v1/algoOrder`** dengan `algoType=CONDITIONAL`, `triggerPrice`, `activatePrice`, `callbackRate`, `workingType`, `clientAlgoId`, serta pelacakan terpisah `order_category` + `exchange_algo_id` di tabel `orders`. |
| **Open Orders & Reconciliation** | `get_open_orders` hanya memanggil `/fapi/v1/openOrders`, sehingga Algo SL tidak terlihat dan salah ditandai `CANCELED` | `get_open_orders` mengeksekusi **`GET /fapi/v1/openOrders`** dan **`GET /fapi/v1/openAlgoOrders`** secara paralel (`tokio::try_join!`) lalu menggabungkan ke `Vec<UnifiedOrder>`. |
| **Cancel All Orders** | Error di `/fapi/v1/algoOpenOrders` ditelan diam-diam | `cancel_all_open_orders` memanggil `DELETE /fapi/v1/allOpenOrders` dan `DELETE /fapi/v1/algoOpenOrders` secara paralel dengan error reporting eksplisit. |
| **User Data Stream Events** | `user_stream.py` mengabaikan event selain `ORDER_TRADE_UPDATE` | `stream.rs` memproses **`ALGO_UPDATE`** (perubahan status conditional order, trigger execution, cancellation) bersama `ORDER_TRADE_UPDATE`, `ACCOUNT_UPDATE`, dan `listenKeyExpired`. |
| **ListenKey Security Type** | `/fapi/v1/listenKey` dikirim dengan `signed=True` (`timestamp` & `signature`) | `POST/PUT/DELETE /fapi/v1/listenKey` menggunakan `SecurityMode::ApiKeyOnly` (unsigned, hanya header `X-MBX-APIKEY` sesuai spesifikasi `USER_STREAM`). |
| **HMAC Signing & Retry Loop** | `self._sign(params)` dipanggil *sebelum* retry loop, berisiko `-1021` saat retry | `timestamp` dan `signature` dihitung ulang **di dalam** setiap iterasi retry di `client.rs`. |
| **HTTP Body Encoding** | `POST`/`PUT` mengirim params lewat query URL | Semua `POST` dan `PUT` mengirim body `application/x-www-form-urlencoded`; `GET`/`DELETE` tetap via query string. |
| **Tick Rounding pada Entry** | `LIMIT` entry order di `order_execution.py` tidak memanggil `round_to_tick` | `BinanceValidator` mewajibkan `round_to_tick` pada **seluruh** order `LIMIT`, `STOP`, `STOP_MARKET`, `TAKE_PROFIT`, `TAKE_PROFIT_MARKET`, dan `activatePrice`. |
| **Leverage Brackets Auth** | `SymbolFilterService` memanggil `/fapi/v1/leverageBracket` memakai unauthenticated public client sehingga selalu gagal | `get_leverage_brackets` hanya dipanggil melalui authenticated tenant connector (karena endpoint `USER_DATA` wajib signed) dan di-cache per `(provider, symbol)` atau saat onboarding/approval. |
| **Error Codes Kritis** | `-2021`, `-4067`, `-4068`, `-5047` belum di-handle secara khusus | Pemetaan eksplisit di `BinanceErrorMapper`: `-2021` (immediately trigger -> abort/re-evaluate), `-4067` & `-4068` (position/order exists blocks mode switch), `-5047` (algo order condition/validation failure). |
| **CM-UM Integration (2026-06-30)** | Belum ada kesadaran shared `dualSidePosition` antara UM & CM | Sebelum eksekusi/konfigurasi posisi, konektor mengecek `dualSidePosition` akun; jika akun memakai Hedge Mode (misalnya karena posisi aktif di COIN-M pasca integrasi 2026-06-30), sistem **tidak** mencoba mengubah mode secara paksa (menghindari `-4067`/`-4068`) dan menyesuaikan `positionSide` (`LONG`/`SHORT`) pada payload order. |

---

## 7. Critical Flow Sequence Diagram: Unified Execution, Algo SL & Autopilot Lifecycle

```mermaid
sequenceDiagram
    autonumber
    actor Trader as Trader (Telegram / Web)
    participant API as Web/API Server (Axum)
    participant Redis as Redis 7 (Locks & Tickers)
    participant DB as PostgreSQL 17
    participant BinanceConn as BinanceConnector (3-Layer)
    participant BinanceAPI as Binance USDⓈ-M API/WSS
    participant Autopilot as Autopilot Daemon

    Trader->>API: Approve Trade (Telegram Callback / Web POST)
    API->>Redis: SET lock:trade:approval:{user}:{trade} NX EX 10
    Redis-->>API: Lock Acquired

    API->>BinanceConn: get_mark_price(symbol) & get_account_snapshot() & get_account_config()
    BinanceConn->>BinanceAPI: GET /fapi/v2/ticker/price + GET /fapi/v3/account + GET /fapi/v1/accountConfig
    BinanceAPI-->>BinanceConn: Live Mark Price, Equity, dualSidePosition
    BinanceConn-->>API: Canonical Quotes & Snapshot

    API->>API: Anti-FOMO Guard + Dynamic 2% Position Sizer + round_to_tick()
    API->>BinanceConn: place_order(Entry MARKET/LIMIT)
    BinanceConn->>BinanceAPI: POST /fapi/v1/order [x-www-form-urlencoded, per-retry HMAC]
    BinanceAPI-->>BinanceConn: Entry FILLED
    BinanceConn-->>API: UnifiedOrder (Regular)

    API->>BinanceConn: place_order(Protective SL STOP_MARKET)
    BinanceConn->>BinanceAPI: POST /fapi/v1/algoOrder [algoType=CONDITIONAL, triggerPrice, x-www-form-urlencoded]
    alt Algo SL Sukses
        BinanceAPI-->>BinanceConn: algoId + NEW
        BinanceConn-->>API: UnifiedOrder (AlgoConditional)
        API->>DB: Save Trade OPEN + Orders (ENTRY, SL) + TradeEvent
    else Algo SL Gagal (-2021 / -5047 / Network)
        BinanceAPI-->>BinanceConn: Error
        API->>BinanceConn: Emergency Market Flatten (reduceOnly=true)
        API->>DB: Save Trade CLOSED + Alert Trader
    end

    Note over Autopilot,BinanceAPI: 24/7 Monitoring via !markPrice@arr@1s + User Data Stream (ORDER_TRADE_UPDATE + ALGO_UPDATE)
    BinanceAPI-->>Autopilot: Mark Price touches TP1 (or ALGO_UPDATE received)
    Autopilot->>API: POST /api/v1/internal/stream-events (X-Internal-Token)
    API->>Redis: SET lock:trade:lifecycle:{trade} NX EX 30
    API->>BinanceConn: Market Close 50% + Cancel old Algo SL + Place Algo BEP_SL
    BinanceConn->>BinanceAPI: POST /fapi/v1/order + DELETE /fapi/v1/algoOrder + POST /fapi/v1/algoOrder
    API->>DB: Update Trade TP1_HIT + Log TP1_HIT_BEP_MOVED
    API-->>Trader: Notifikasi Telegram & Broadcast WebSocket ke Inertia UI

    Note over Autopilot,BinanceAPI: Periodic 60s Reconciliation
    Autopilot->>BinanceConn: get_positions() + get_open_orders(symbol)
    BinanceConn->>BinanceAPI: GET /fapi/v3/positionRisk + parallel (GET /fapi/v1/openOrders + GET /fapi/v1/openAlgoOrders)
    BinanceAPI-->>BinanceConn: Unified Active Regular + Algo Orders
```

---

## 8. Worker, Queue & WebSocket Topology

Untuk menjaga isolasi beban dan reliabilitas tinggi dalam satu image Rust:

1. **HTTP / Web / Webhook Process (`crypto-rust serve`):**
   - Melayani halaman Web Dashboard Inertia v3, endpoint REST `/api/v1/*`, `POST /api/v1/webhooks/telegram`, dan `POST /api/v1/internal/stream-events`.
   - Webhook Telegram memvalidasi `X-Telegram-Bot-Api-Secret-Token`, mengecek replay guard `telegram:webhook:update:{update_id}` di Redis, lalu segera mengantrekan `ProcessTelegramUpdate` job ke `laravel::queue` dan membalas HTTP 200 dalam `< 50ms`.
2. **Queue Worker Process (`crypto-rust queue:work`):**
   - Menjalankan job asinkron (`ProcessTelegramUpdate`, `SendTelegramNotification`, `SyncMarketDataJob`) dengan retry, backoff, dan `failed_jobs` persistence di PostgreSQL 17.
3. **Autopilot & Stream Supervisor Process (`crypto-rust autopilot:run`):**
   - Long-running Tokio daemon yang mengorkestrasi 5 concurrent supervised tasks:
     - `MarkPriceStreamTask` (Redis Consumer): **tidak** membuka koneksi WSS `!markPrice@arr@1s` kedua; me-reuse live mark prices dari Redis `ticker:{SYMBOL}` dan Pub/Sub `ticker:*` yang dipopulasi oleh `market_worker` (`market:ingest`), serta memelihara heartbeat `stream:mark_price:last`.
     - `UserStreamSupervisorTask`: memelihara 1 isolasi WSS per `(user_id, credential_id)` yang memiliki trade aktif, memperpanjang `listenKey` tiap 25 menit (unsigned `PUT /fapi/v1/listenKey`), dan menormalisasi `ORDER_TRADE_UPDATE` serta `ALGO_UPDATE`.
     - `AutopilotScanTask`: tiap `AUTOPILOT_INTERVAL_MS` (default 1000ms) mengevaluasi crossing TP1/TP2/TP3 dan SL fallback buffer (`0.15%`), dengan deduplikasi Redis `autopilot:trigger:{trade}:{purpose}`, serta polling `WAITING_ENTRY` tiap `5 detik`.
     - `ReconcileTask`: tiap `60 detik` (dan bisa dijalankan one-shot via `crypto-rust autopilot:reconcile`) menyinkronkan posisi `/fapi/v3/positionRisk` dengan gabungan `/fapi/v1/openOrders` + `/fapi/v1/openAlgoOrders`.
     - `JanitorAndHeartbeatTask`: merilis cooldown circuit breaker 24 jam yang sudah kedaluwarsa dan menulis `worker:heartbeat`.
4. **Scheduled Tasks (`src/console/mod.rs` - `crypto-rust schedule:run`):**
   - Sinkronisasi katalog `instruments` berkala (termasuk filter trading & precision perluasan M3), monitoring/backfill OHLCV pada hypertable TimescaleDB `candles_1m` (+ 9 continuous aggregates), ingesti `market_funding_rates` / `market_open_interest`, deteksi gap ke `market_data_issues`, dan sweep approval kedaluwarsa (> 180s).

---

## 9. Docker Deployment Model

Seluruh pengembangan, build, migrasi, dan pengujian berjalan di dalam container Docker mengacu pada `Dockerfile` dan `docker-compose.yml` di root repositori:

- **`Dockerfile` Targets:**
  - `dev`: Base Rust + Node.js (`libpq-dev`, `libssl-dev`, `pkg-config`) dengan Vite Plus / React 19 / Tailwind v4.
  - `builder`: `npm ci && npm run build && cargo build --release`.
  - `prod`: `debian:trixie-slim` dengan binary tunggal `/app/crypto-rust`, aset terkompilasi `/app/public` & `/app/resources`, berjalan sebagai non-root `appuser` (UID 1000).
- **Layanan Container Aktif (`docker-compose.yml`):**

| Service | Image / Command | Port | Status | Peran Operasional |
| :--- | :--- | :--- | :---: | :--- |
| **`app`** | `crypto-rust` (`dev` / `prod`) | `127.0.0.1:8095:8000` | `[DONE]` | Web Inertia v3 (`/chart`, `/dashboard`, `/credentials`, `/risk`, `/profile`), Axum `/ws`, dan REST API `/api/v1/*`. |
| **`market_worker`** | `crypto-rust` (`cargo run -- market:ingest`) | Internal only | `[DONE]` | Daemon stream Binance USD-M Futures WS (`@kline_1m`, `!ticker@arr`, `!markPrice@arr@1s`), agregasi TimescaleDB, cache Redis, dan `PriceAlertEvaluator`. |
| **`postgres`** | `timescale/timescaledb:latest-pg17` | Internal `5432` | `[DONE]` | Primary ACID database + TimescaleDB hypertable `candles_1m` & 9 continuous aggregates (`postgres_data`). |
| **`redis`** | `redis:7-alpine` (`--appendonly yes`) | Internal `6379` | `[DONE]` | Cache `live:*` / `ticker:*` / `stats52w:*`, Redis Pub/Sub (`candle:*`, `ticker:*`, `alert:user:*`, `alerts:reload`), rolling loss sets, dan distributed locks (`redis_data`). |
| **`queue` / `autopilot` / `scheduler`** | `crypto-rust` (`queue:work`, `autopilot:run`, `schedule:work`) | Internal only | `[DONE M4]` | Pemrosesan job queue (`ProcessTelegramUpdate`), User Data Stream & Autopilot 24/7 daemon (`autopilot:run`), serta scheduler (`market:sync-funding`, `market:sync-open-interest`). |

*Catatan Dev Workflow:* Untuk pengembangan lokal, `docker-compose.dev.yml` meng-override `docker-compose.yml` ke target `dev`: container `app` menjalankan Vite+ HMR (`5173`) dan `nodemon` (`cargo run -- serve` di `8095`), sedangkan `market_worker` (`market:ingest`) dan `scheduler` (`schedule:work`) menjalankan binary `/app/target/debug/crypto-rust` secara paralel tanpa rebutan lock `cargo run` (`queue` dan `autopilot` dipisah ke `profiles: ["workers"]`).

---

## 10. Pipeline Real-Time `/chart` & Market Stream (`[DONE]`)

Pipeline streaming charting dirancang agar histori multi-tahun (`candles:backfill --days 730`) terpisah rapi dari tick sub-detik real-time:

```mermaid
flowchart LR
    BN["Binance USD-M Futures WS\n(@kline_1m sharded <= 1024,\n!ticker@arr, !markPrice@arr@1s)"] -->|"Market Stream"| MW["market_worker\n(console/market_ingest.rs)"]
    MW -->|"UPSERT 1m + 9 CAGGs"| TS[("TimescaleDB\ncandles_1m..candles_1w")]
    MW -->|"SET live:{SYMBOL}:{tf}\nticker:{SYMBOL}, stats52w:*"| RD[("Redis 7\nCache & Pub/Sub")]
    MW -->|"PriceAlertEvaluator\ncrossing check"| RD
    RD -->|"PSUBSCRIBE candle:*, ticker:*,\nalert:user:*"| HUB["Axum GET /ws\nCandlePubSubHub"]
    HUB -->|"JSON Frames\n(max 64 subs / socket)"| FE["React /chart Client\n(TradingChart + AlertsPanel)"]
    FE -->|"Initial History & CRUD"| API["REST /api/v1/*\n(candles, layouts, drawings,\nwatchlists, alerts, stats)"]
    API --> TS
    API --> RD
    API -->|"PUBLISH alerts:reload"| RD
```

1. **Non-Blocking Stream Sharding & Dynamic Subscription (`src/services/binance_market_stream.rs`, `src/console/market_ingest.rs`):**
   - `run_market_stream` langsung membuka koneksi WebSocket Binance (`!ticker@arr`, `!markPrice@arr@1s`, dan sharded `@kline_1m` <= `1024` stream/shard) di detik ke-0 tanpa menunggu backfill 2 tahun, sementara micro-backfill 24 jam terakhir berjalan paralel di background (`candles:backfill` / `--backfill-only` tetap tersedia untuk backfill historis penuh).
   - Mendengarkan Redis Pub/Sub `market:stream:subscribe` (plus rekonsiliasi periodik 30 detik) untuk menerima pair baru yang dibuka di `/chart`, menjalankan micro-backfill 24 jam, memanaskan `MultiTfAggregator`, dan mengirim frame `SUBSCRIBE` ter-batch ke Binance WSS.
   - Katalog simbol disinkronkan melalui `src/actions/instruments.rs` (dipakai bersama oleh CLI `instruments:sync-binance-usdm` dan lazy auto-sync saat `GET /api/v1/instruments?all=true`).
2. **On-Demand Candle Hydration & Single-Flight Lock (`src/actions/candles.rs`, `src/services/redis_lock.rs`):**
   - Saat `GET /api/v1/candles` mendeteksi DB belum punya cukup bar untuk window `(instrument_id, tf, to)` yang diminta, `load_bars` otomatis mengaktifkan `instruments.is_streaming = TRUE` + mengirim `market:stream:subscribe` lalu mengambil Redis single-flight lock (`candle_fetch:*`, TTL `15s`) agar tidak terjadi burst REST ganda.
   - Timeframe `1m` (serta `3m..30m` yang cukup <= 3 request REST) di-upsert permanen ke `candles_1m`; timeframe besar (`1h`, `2h`, `4h`, `1d`, `1w`) memakai fast-path REST `klines?interval={tf}` + cache Redis singkat (`15s`) untuk render `< 300ms`, tetap menjaga cooldown rate-limit `x-mbx-used-weight-1m >= 1800`.
3. **Low-Latency Cache & Pub/Sub (`src/services/kline_aggregator.rs` -> `CandlePubSubHub`):**
   - Tick candle in-flight disimpan ke Redis (`live:{SYMBOL}:{tf}`, TTL `300s`) dan disiarkan melalui channel `candle:{SYMBOL}:{tf}`; snapshot ticker 24h, mark price, dan funding rate disimpan di `ticker:{SYMBOL}` dan disiarkan via `ticker:{SYMBOL}`.
   - Axum `GET /ws` mempertahankan satu subscriber background Redis (`PSUBSCRIBE`) yang meneruskan pesan ke klien melalui `tokio::sync::broadcast` (kapasitas `256`, heartbeat `30s`, batas `MAX_SUBSCRIPTIONS = 64` per socket) dan langsung meng-auto-subscribe koneksi ke `alert:user:{user_id}`.
4. **Price Alert Evaluator (`src/services/price_alert_evaluator.rs`):**
   - Memantau kondisi `crossing_up`, `crossing_down`, dan `crossing` terhadap alert aktif di memori worker. Setiap mutasi `/api/v1/alerts*` mengirim sinyal `alerts:reload` via Pub/Sub.
   - Saat harga menyentuh target, worker memperbarui `triggered_at`/`is_active` (respect `is_repeating`), mempublish `TriggeredAlertEvent` (`"type":"alert"`) ke `alert:user:{user_id}` untuk toast real-time `/chart`, dan mengirim notifikasi Telegram apabila `notify_telegram = TRUE` serta akun Telegram tertaut.
5. **Client Performance & Charting Engine (`resources/js/pages/Chart/Index.tsx`, `src/http/handlers/chart.rs`):**
   - `GET /chart` mendukung query `?symbol=` (case-insensitive, auto-sync jika belum ada) dan `?instrument_id=`, menyuntikkan `instruments`, `layouts`, serta `initial_instrument_id` ke `Chart/Index.tsx`.
   - Lookback scroll ke kiri (`?to=...`) dijaga dengan `loadingOlderRef` sinkron + debounce `250ms`; `SymbolSearchModal` utama memakai `includeAll={true}` untuk mencari seluruh pair Binance Futures.
   - Update harga real-time masuk ke fast path `liveTick` memanggil `series.update()` langsung pada `lightweight-charts` tanpa mengganti seluruh array series; 9 indikator (`EMA..SUPERTREND`) mendukung Web Worker offload (`lib/indicators/worker.ts`) dan 9 `ISeriesPrimitive` drawings dipersist ke `/api/v1/drawings*`.
6. **Reuse `/ws` Hub untuk M5 Real-Time Dashboard, Trades & Risk (`[DONE M5]`):**
   - Pembaruan real-time UI M5 pada `Dashboard/Index`, `Trades/Index`, dan `Trades/Show` **tidak** membangun sistem WebSocket/broadcast terpisah di `src/routes/channels.rs`.
   - `CandlePubSubHub` (`src/http/handlers/ws.rs` + Redis Pub/Sub) me-subscribe pola `trade:user:*` dan `risk:user:*`, serta meng-auto-subscribe socket terautentikasi ke `trade:user:{user_id}` dan `risk:user:{user_id}` bersama `alert:user:{user_id}` (dan tetap memakai `ticker:*` untuk harga mark live), sehingga browser mempertahankan **satu koneksi WebSocket `/ws` tunggal**.
