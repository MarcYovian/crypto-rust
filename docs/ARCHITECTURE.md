# System Architecture (`crypto-rust`)

High-level architecture, runtime topology, exchange connector layers, and real-time data flows for `crypto-rust`. For exact table DDL and HTTP schemas, see [contracts/schema.sql](contracts/schema.sql) and [contracts/openapi.yaml](contracts/openapi.yaml). For the *why* behind design trade-offs, see [adr/README.md](adr/README.md).

---

## 1. C4 Level 1: System Context

```mermaid
flowchart LR
    Trader["Trader / Operator (Browser)"]
    TgUser["Trader (Telegram App)"]
    System["crypto-rust Platform (Modular Monolith + Workers)"]
    Binance["Binance USD-M Futures (REST fapi/sapi + WSS fstream)"]
    TgApi["Telegram Bot API (Webhook + HTTPS)"]

    Trader -->|"HTTPS (Inertia v3 + REST /api/v1/* + /ws)"| System
    TgUser <-->|"Reply / Inline Keyboards"| TgApi
    TgApi -->|"POST /api/v1/webhooks/telegram (HMAC secret)"| System
    System -->|"Send alerts & interactive menus"| TgApi
    System <-->|"Signed orders, balances, klines, user/market streams"| Binance
```

---

## 2. C4 Level 2: Container & Runtime Topology

All containers run from a single compiled Rust binary (`/app/crypto-rust` in `docker-compose.yml` `target: prod`, or `cargo run` / pre-built debug binary in `docker-compose.dev.yml`) backed by TimescaleDB (PostgreSQL 17) and Redis 7.

```mermaid
flowchart TB
    subgraph Docker["Docker Stack (crypto_rust_net)"]
        App["app (serve :8000 / host :8095)\nInertia v3 SPA + REST /api/v1/* + Axum /ws Hub"]
        Market["market_worker (market:ingest)\nBinance WS Shards + 10-TF Aggregator + Price Alerts"]
        Autopilot["autopilot (autopilot:run)\n5 Tokio Tasks: MarkPrice, EntryPoll, Reconcile, Janitor, UserStreams"]
        Queue["queue (queue:work)\nProcessTelegramUpdate (Encrypted Queue Payload)"]
        Sched["scheduler (schedule:work)\nFunding (1h) + Open Interest (5m)"]
        PG[("postgres\nTimescaleDB PG 17\n14 Migrations + 9 CAgGs")]
        Redis[("redis\nRedis 7 Alpine (AOF)\nPub/Sub + Locks + Risk + Cache")]
    end

    App <--> PG
    App <--> Redis
    Market --> PG
    Market <--> Redis
    Autopilot <--> PG
    Autopilot <--> Redis
    Queue <--> PG
    Queue <--> Redis
    Sched --> PG
```

### Runtime Services & Entry Points

| Service | Entrypoint Command | Core Responsibility |
| :--- | :--- | :--- |
| `app` | `crypto-rust serve --host 0.0.0.0 --port 8000` | Serves Inertia v3 React SPA (`src/routes/web.rs`), REST/Webhook API (`src/routes/api.rs`), `/up` probe, and authenticated Axum `/ws` (`CandlePubSubHub`). |
| `market_worker` | `crypto-rust market:ingest` | Shards Binance USD-M WS (`<= 1024` streams/shard), aggregates 10 timeframes (`1m`..`1w`), writes `candles_1m`, publishes live ticks/tickers to Redis, evaluates `price_alerts`. |
| `autopilot` | `crypto-rust autopilot:run` | Runs 5 concurrent Tokio loops: `mark_price_loop`, `entry_poll_loop`, `reconcile_loop`, `janitor_loop` (approval expiry + CB release), and `user_stream_supervisor` (1 isolated Binance user stream per active account, 25m `listenKey` keepalive). |
| `queue` | `crypto-rust queue:work` | Executes queued jobs (`ProcessTelegramUpdate`, carrying `sealed_update` encrypted via `CryptoVault::encrypt_system_json`). |
| `scheduler` | `crypto-rust schedule:work` | Runs scheduled console tasks (`src/console/mod.rs`): `market:sync-funding` (hourly), `market:sync-open-interest` (every 5m), and starter `inspire` (hourly). |

---

## 3. Codebase Module Boundaries

| Path | Ownership & Architectural Role |
| :--- | :--- |
| `src/app.rs`, `src/config/` | `Application::configure()`, trusted proxy CIDRs, global middleware (`SecurityHeadersMiddleware`, `TraceIdMiddleware`, `HandleInertiaRequests`), and production startup guards (`validate_runtime_config`). |
| `src/routes/` | `web.rs` (Inertia + `/ws`), `api.rs` (REST + webhooks + internal stream events). Note: `channels.rs` is an unused starter stub; real-time updates use `/ws`. |
| `src/http/` | Thin resource handlers (`handlers/`), custom middleware (`middleware/`), and canonical JSON envelope (`envelope.rs`). |
| `src/actions/` | 19 cohesive domain action modules (`execution`, `lifecycle`, `autopilot`, `signals`, `trades`, `credentials`, `risk`, `candles`, `exchange_balance`, `telegram_bot`, etc.) orchestrating DB transactions, locks, and exchange calls. |
| `src/services/` | 14 stateless/infrastructure services: `crypto_vault`, `signal_parser`, `deviation`, `anti_fomo`, `position_sizer`, `redis_risk`, `redis_lock`, `binance_market_stream`, `kline_aggregator`, `price_alert_evaluator`, `user_stream_supervisor`, `ws_publisher`, `telegram`. |
| `src/exchange/` | Pluggable 3-layer exchange abstraction (`traits.rs`, `types.rs`, `errors.rs`, `registry.rs`) + provider implementations (`connectors/binance/`, `connectors/mock.rs`). |
| `src/models/` | 16 `#[model]` structs with colocated factories and tenant-scoped `#[policy]` guards (cross-tenant access returns `404`). |
| `src/console/`, `src/jobs/` | 7 operational CLI/daemon commands (`autopilot:run`, `autopilot:reconcile`, `market:ingest`, `candles:backfill`, `instruments:sync-binance-usdm`, `market:sync-funding`, `market:sync-open-interest`) and `ProcessTelegramUpdate`. |
| `resources/js/` | Inertia v3 + React 19 + Tailwind v4 frontend: 13 pages (`Dashboard`, `Chart`, `Signals`, `Trades/Index`, `Trades/Show`, `MarketData`, `Risk`, `Credentials`, `Profile`, `Auth/*`, `Welcome`, `Error`), 3 layouts (`AppShell`, `TerminalShell`, `AuthLayout`), Web Worker indicators, and `ISeriesPrimitive` drawings. |

---

## 4. Pluggable 3-Layer Exchange Connector (`src/exchange/`)

Domain actions never depend on exchange-specific HTTP shapes. All providers implement `ExchangeConnector` (22 async methods) and `StreamAdapter` (`src/exchange/traits.rs`), resolved via `ConnectorRegistry` (`BinanceFutures`, `Mock`; `BybitLinear` and `OkxSwap` currently return `UnsupportedProvider`).

| Layer | Binance Implementation (`src/exchange/connectors/binance/`) | Responsibility |
| :--- | :--- | :--- |
| **1. Transport & Signing** | `client.rs` | `reqwest` (`rustls-tls`), per-retry HMAC-SHA256 signing, `application/x-www-form-urlencoded` bodies, unsigned `ApiKeyOnly` auth for `listenKey`. |
| **2. Parsing & Validation** | `parser.rs`, `validator.rs` | Maps Binance endpoints/errors (`-1021`, `-2021`, `-4067`, `-4068`, `-5047`) into `ExchangeError`; enforces `round_to_tick`, `floor_to_step`, and read-only `dualSidePosition` compatibility. |
| **3. Unified Facade & Stream** | `connector.rs`, `stream.rs` | Unifies `/fapi/v1/order` + `/fapi/v1/algoOrder` (`openOrders` + `openAlgoOrders`) into `UnifiedOrder`; normalizes `ORDER_TRADE_UPDATE`, `ALGO_UPDATE`, `ACCOUNT_UPDATE`, and `listenKeyExpired` into `NormalizedStreamEvent`. |

---

## 5. Critical Runtime Flows

### A. Trade Approval, Fail-Closed Entry & 50/30/20 Autopilot

```mermaid
sequenceDiagram
    participant User as Trader (Web / Telegram)
    participant Action as actions::execution / lifecycle
    participant Lock as Redis Lock & Risk
    participant Exch as ExchangeConnector (Binance/Mock)
    participant DB as PostgreSQL

    User->>Action: Approve Trade (trade_id)
    Action->>Lock: SET NX EX lock:trade:approval:{user}:{trade}
    Action->>Lock: Check cb_lock:{account} & is_bot_paused
    Action->>Action: Anti-FOMO Guard + Dynamic Position Sizer
    Action->>Exch: Place Entry Order (REGULAR, deterministic client_order_id)
    Exch-->>Action: Entry Filled / Open
    Action->>Exch: Place Protective Stop (ALGO_CONDITIONAL)
    alt Algo SL Placement Fails
        Action->>Exch: Emergency Market Flatten (reduceOnly=true)
        Action->>DB: Update trade (exit_reason=SL_PLACEMENT_FLATTEN) + trade_events
    else Algo SL Active
        Action->>DB: Persist orders + trade_targets + trade_events
        Action-->>Lock: Publish trade_update -> trade:user:{user_id}
    end
```

### B. Real-Time Chart & User Event Fan-Out (`/ws`)

1. `market_worker` ingests Binance klines/tickers/markPrice -> updates Redis (`live:{SYMBOL}:{tf}`, `ticker:{SYMBOL}`, `stream:mark_price:last`), writes closed 1m bars to `candles_1m`, and publishes to Redis Pub/Sub (`candle:{SYMBOL}:{tf}`, `ticker:{SYMBOL}`, `alert:user:{user_id}`).
2. `autopilot` and domain actions publish user-scoped updates via `ws_publisher.rs` to `trade:user:{user_id}` and `risk:user:{user_id}`.
3. `app` (`GET /ws`, authenticated + Origin-checked) runs `CandlePubSubHub`:
   - Auto-subscribes the authenticated socket to private channels (`alert:user:{uid}`, `trade:user:{uid}`, `risk:user:{uid}`).
   - Rejects client attempts to subscribe to arbitrary `*:user:*` channels (cross-tenant isolation) and caps subscriptions at `MAX_SUBSCRIPTIONS = 64`.
4. `/chart` queries `GET /api/v1/trades?status=ACTIVE&instrument_id=<id>&include_targets=true` and listens to `trade_update` frames on `trade:user:{uid}` (debounced) to render live position overlays (Entry with live PnL, `current_stop_loss`, remaining multi-TP targets, shaded Risk/Reward zones, and `opened_at` candle markers), auto-hidden during Replay Mode.

---

## 6. Redis Keyspace & Heartbeats

All Redis keys and Pub/Sub channels pass through `crate::services::redis_ns` (`key()` / `channel()`), registered per `Application` in `src/app.rs`. In dev/staging/prod the prefix is empty (`""`, or `REDIS_KEY_PREFIX` if set); in `APP_ENV=testing` every `#[laravel::test]` automatically receives a unique `t:<8-hex>:` prefix so parallel tests never collide on shared Redis.

| Key Pattern | Owner | Purpose |
| :--- | :--- | :--- |
| `live:{SYMBOL}:{tf}`, `ticker:{SYMBOL}` | `market_worker` | Live in-progress candle & mark/ticker price cache (1500ms staleness gate for deviation check). |
| `candle_fetch:*` | `actions::candles` | Single-flight lock preventing thundering-herd Binance REST kline hydration. |
| `lock:trade:approval:{user}:{trade}`, `lock:trade:lifecycle:{trade}`, `lock:risk:reset:{account}` | `redis_lock.rs` | Distributed `SET NX EX` locks with atomic Lua release. |
| `autopilot:trigger:{trade}:{key}` | `autopilot` | Trigger deduplication key for 50/30/20 TP/SL transitions. |
| `user_losses:{account_id}`, `cb_lock:{account_id}` | `redis_risk.rs` | Rolling 24h loss Sorted Set and active circuit breaker lock. |
| `tg:link:{token}` | `actions::telegram` | Short-lived Telegram account-linking token. |
| `worker:heartbeat:autopilot`, `worker:heartbeat`, `worker:heartbeat:autopilot:{reconcile,janitor}`, `stream:mark_price:last` | `autopilot` / `market_worker` | Health/staleness telemetry surfaced on `/dashboard` (downgrades if `> 60s` stale). |
