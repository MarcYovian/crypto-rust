# ADR-001: Adopsi Laravel for Rust dan Pola Pluggable Exchange Connector untuk Rewrite `crypto-rust`

- **Status:** Accepted
- **Tanggal:** 2026-12-04
- **Pengambil Keputusan:** Principal Technical Product Manager & Core Engineering Team
- **Cakupan:** `crypto-rust` (menggantikan legacy `crypto-bot-v2`)

---

## 1. Context

Sistem produksi sebelumnya, `crypto-bot-v2`, dibangun menggunakan Python 3.12, FastAPI, aiogram 3, SQLAlchemy 2.0, PostgreSQL 16, dan Redis 7. Meskipun mampu memvalidasi alur produk inti (Telegram signal ingestion, Anti-FOMO, 2% dynamic sizing, 50/30/20 autopilot lifecycle, dan 5% rolling circuit breaker), inspeksi kode sumber mengidentifikasi empat kendala arsitektural mendasar:

1. **Tight Exchange Coupling:** `BinanceFuturesClient` terikat langsung pada factory, services, dan worker loops tanpa kontrak abstrak. Penambahan exchange lain (Bybit, OKX) atau simulator deterministik (`MockConnector`) sulit dilakukan secara bersih.
2. **Celah Kepatuhan Binance Futures (USDⓈ-M) OpenAPI 3.0.2:**
   - Masih memanggil endpoint lama `/fapi/v2/account` dan `/fapi/v2/positionRisk` (seharusnya `/fapi/v3/account` dan `/fapi/v3/positionRisk`), serta belum memanfaatkan `/fapi/v1/accountConfig` dan `/fapi/v2/ticker/price`.
   - Ketidaksinkronan dualisme regular order vs conditional algo order: order stop/TP dikirim ke `POST /fapi/v1/algoOrder`, tetapi `get_open_orders` hanya membaca `GET /fapi/v1/openOrders` (mengabaikan `GET /fapi/v1/openAlgoOrders`), dan user data stream mengabaikan event `ALGO_UPDATE`.
   - Penandatanganan HMAC dilakukan di luar retry loop (berisiko `-1021` saat retry), parameter `POST`/`PUT` tidak dikirim sebagai `application/x-www-form-urlencoded` body, `USER_STREAM` `/fapi/v1/listenKey` ikut ditandatangani padahal semestinya unsigned, `/fapi/v1/leverageBracket` dipanggil tanpa autentikasi, order `LIMIT` entry tidak melalui `round_to_tick`, dan kode error `-2021`, `-4067`, `-4068`, `-5047` belum ditangani.
   - Belum memperhitungkan integrasi Binance CM-UM (`2026-06-30`) di mana `dualSidePosition` dibagi bersama antara akun USDⓈ-M dan COIN-M.
3. **Keterbatasan Runtime & Concurrency Python:** Uvicorn berjalan single-worker (`--workers 1`) karena polling/dispatcher Telegram in-process, ditambah batas Python GIL serta overhead runtime untuk ribuan stream WebSocket dan komputasi kriptografi/desimal.
4. **Ketiadaan Web Dashboard:** `crypto-bot-v2` hanya memiliki antarmuka Telegram (Web UI ditunda ke post-MVP), sementara operator membutuhkan dashboard desktop untuk inspeksi posisi, audit trail, manajemen kredensial, dan market data analytics (`market_instruments`, `market_candles`, `market_funding_rates`, `market_open_interest`, `market_data_issues`).

Repositori target `crypto-rust` telah di-scaffold menggunakan **`laravel-rust 0.1.5`** (Rust `1.100.1`, Edition 2024, Tokio/Axum, PostgreSQL 17, Redis 7, Inertia v3 + React 19 + TypeScript + Tailwind CSS v4) dengan workflow Docker-native.

---

## 2. Decision Drivers

1. **Financial & Type Safety:** Seluruh kalkulasi harga, kuantitas, margin, fee, dan PnL wajib menggunakan tipe desimal fixed-point (`rust_decimal::Decimal`) yang diverifikasi saat kompilasi.
2. **Full Binance OpenAPI 3.0.2 Compliance:** Menutup seluruh celah endpoint, signing, transport encoding, algo-order lifecycle, dan CM-UM `dualSidePosition` secara struktural.
3. **Multi-Exchange Pluggability:** Memisahkan kontrak domain dari implementasi provider sehingga Bybit, OKX, dan `MockConnector` dapat dipasang tanpa mengubah execution/lifecycle engine.
4. **Unified Full-Stack Delivery:** Menyediakan REST API, Telegram Webhook/Bot, Background Queues/Autopilot, dan Web Dashboard (Inertia v3 + React 19) dalam satu codebase terpadu tanpa duplikasi auth atau BFF terpisah.
5. **Deterministic Testability:** Mampu menguji alur penuh (termasuk kegagalan placement SL, retry signing, `ALGO_UPDATE`, dan skenario `-2021`/`-4067`) tanpa akses live exchange.

---

## 3. Considered Options

### Opsi A: Melakukan Patch & Refactor In-Place pada `crypto-bot-v2` (Python/FastAPI)
- **Kelebihan:** Waktu perbaikan awal untuk bug endpoint Binance lebih singkat; tidak perlu menulis ulang parser dan bot handlers yang sudah ada.
- **Kekurangan:**
  - Tidak menyelesaikan kebutuhan Web Dashboard terintegrasi (harus membangun dan memelihara aplikasi React/Next.js terpisah beserta sinkronisasi auth JWT).
  - Tetap dibatasi runtime Python single-worker untuk in-process bot + asyncio GIL overhead.
  - Tetap memerlukan refactor menyeluruh pada layer exchange dan worker untuk mendukung multi-provider.

### Opsi B: Mengadopsi Library Generik Multi-Exchange (CCXT atau Wrapper Serupa)
- **Kelebihan:** Mendukung puluhan exchange secara instan di permukaan API umum.
- **Kekurangan:**
  - Library generik sering tertinggal terhadap perubahan spesifikasi spesifik bursa yang mendesak seperti pemisahan `/fapi/v1/order` vs `/fapi/v1/algoOrder`, event WebSocket `ALGO_UPDATE`, migrasi `/fapi/v3/*`, dan aturan Binance CM-UM (`2026-06-30`).
  - Abstraksi lowest-common-denominator mengaburkan detail semantik futures penting (`algoType=CONDITIONAL`, `triggerPrice` vs `stopPrice`, `workingType`, `activatePrice`, `closePosition`, dan pemetaan error spesifik seperti `-4067`/`-5047`).
  - Menambah ketergantungan eksternal berat atau kompleksitas FFI jika dipanggil dari Rust.

### Opsi C: Pure Axum + Crate Terpisah (atau Framework Rust Lain seperti Loco)
- **Kelebihan:** Kontrol penuh atas setiap crate HTTP, ORM, dan queue tanpa opini framework.
- **Kekurangan:**
  - Membutuhkan waktu rekayasa berulang untuk membangun fondasi CRUD, validasi input, session auth, policy authorization, database migrations, queued jobs, scheduler, dan integrasi Inertia v3 + Vite dari nol.

### Opsi D: `laravel-rust 0.1.5` + Pluggable 3-Layer Exchange Connector (Dipilih)
- **Kelebihan:**
  - Memanfaatkan `laravel-rust 0.1.5` yang sudah tersedia di `Cargo.toml`: routing Axum, SQLx migrations (`database/migrations/`), `#[model]` + `#[policy]`, `Valid<T>`, `laravel::queue`, `laravel::workflow`, `laravel::schedule`, `#[listener]`, Redis cache, serta **Inertia v3 + React 19 + Tailwind CSS v4**.
  - Pola **Pluggable 3-Layer Exchange Connector** (adaptasi async Rust dari `odoo18_gateway`) memisahkan secara tegas antara kontrak domain (`ExchangeConnector` & `StreamAdapter`), transport/signing (`client.rs`), parsing/error mapping (`parser.rs`), validasi filter (`validator.rs`), dan normalisasi stream (`stream.rs`).
  - Kontrol 100% atas kepatuhan Binance USDⓈ-M OpenAPI 3.0.2 dan penggunaan `rust_decimal` + `zeroize`.
- **Kekurangan:**
  - `laravel-rust 0.1.5` adalah framework yang relatif muda; integrasi Telegram Bot API dan manajemen long-running per-tenant WebSocket stream daemon dibangun sebagai komponen Rust/Tokio kustom di dalam struktur console/services `crypto-rust`.
  - Biaya rewrite awal lebih tinggi dibanding sekadar patching Python.

---

## 4. Decision

Kami memutuskan untuk membangun **`crypto-rust`** sebagai rewrite bersih di atas **`laravel-rust 0.1.5`** (Rust `1.100.1`, Edition 2024, PostgreSQL 17, Redis 7, Inertia v3 + React 19 + TypeScript + Tailwind CSS v4) dengan **Pluggable 3-Layer Exchange Connector Architecture**:

1. **Core Contracts (`src/exchange/`):** Mendefinisikan trait `ExchangeConnector` dan `StreamAdapter`, struct kanonik berbasis `rust_decimal` (termasuk abstraksi `UnifiedOrder` yang menyatukan regular dan conditional algo orders), hierarki `ExchangeError`, dan `ConnectorRegistry`.
2. **Per-Provider Connector Modules (`src/exchange/connectors/<provider>/`):** Setiap provider (`binance/` di P0, `mock/` untuk test/simulasi, serta `bybit/` dan `okx/` di masa depan) dipecah konsisten menjadi 5 sub-modul:
   - `client.rs`: HTTP transport, per-retry HMAC/API signing, rate-limit tracking, backoff.
   - `connector.rs`: Implementasi publik `ExchangeConnector`.
   - `parser.rs`: `RequestParser`, `ResponseParser`, dan `ErrorMapper`.
   - `validator.rs`: Validasi aturan exchange (`tickSize`, `stepSize`, `minNotional`, `leverageBracket`, `dualSidePosition`).
   - `stream.rs`: Implementasi `StreamAdapter` untuk normalisasi stream publik & privat (termasuk `ALGO_UPDATE`).
3. **Dual-Interface Monolith Modular dalam Docker:** Satu codebase Rust melayani Web Dashboard (Inertia v3), REST/Webhook API (`/api/v1/*`), Queue Worker (`queue:work`), dan Autopilot Stream Supervisor (`autopilot:run`), berjalan sepenuhnya di dalam container Docker (`app`, `postgres`, `redis`).

---

## 5. Consequences

### Positif
- **Eliminasi Bug Kepatuhan Binance:** Pemisahan regular vs algo order terenkapsulasi di `connectors/binance/`, sehingga domain lifecycle dan reconciliation selalu melihat satu pandangan terpadu (`openOrders` + `openAlgoOrders` dan `ORDER_TRADE_UPDATE` + `ALGO_UPDATE`).
- **Kesiapan Multi-Exchange Tanpa Churn Domain:** Penambahan Bybit atau OKX hanya memerlukan implementasi modul baru di `src/exchange/connectors/` dan registrasi di `ConnectorRegistry`.
- **Web Dashboard Native:** Trader dan operator mendapatkan UI web modern dengan session auth, shared Inertia props, dan real-time updates tanpa perlu membangun service BFF terpisah.
- **Presisi & Keamanan Terjamin:** `rust_decimal` menghilangkan rounding bug `float`, sementara Rust ownership + `zeroize` meminimalkan paparan plaintext API secret di memori.

### Negatif & Risiko
- **Kurva Adopsi `laravel-rust 0.1.5`:** Dokumentasi API framework harus selalu dirujuk dari paket terinstal (sesuai panduan `AGENTS.md` / `writing-laravel-rust-apps`) dan tidak boleh ditebak dari Laravel PHP.
- **Kompleksitas Lifecycle Hybrid Worker:** Menjalankan web server, queue worker, dan WebSocket autopilot supervisor dari satu binary membutuhkan pemisahan entrypoint command dan isolasi lock Redis (`lock:trade:lifecycle:{id}`) agar tidak terjadi konflik multi-writer.
- **Dual Primary Key Alignment:** Starter `laravel-rust` menggunakan `u64` (`BIGSERIAL`) untuk `users.id` (untuk `laravel::auth` & `sessions`), sedangkan entitas trading publik/eksternal lebih aman memakai `UUID`. Hal ini diatasi dengan membiarkan `users.id` bertipe `BIGINT` dan mengikat tabel domain (`UUID` PK) via FK `user_id BIGINT`.

### Mitigasi
- Wajib membuat `MockConnector` (P0) beserta fixture JSON asli dari Binance USDⓈ-M OpenAPI 3.0.2 untuk seluruh contract & lifecycle tests (termasuk simulasi `-1021`, `-2021`, `-4067`, `-4068`, `-5047`, dan `ALGO_UPDATE`).
- Seluruh mutasi state trade hanya dieksekusi oleh domain actions di bawah Redis distributed lock (`SET NX EX` + Lua release) dan diaudit di `trade_events`.
- Seluruh proses pengembangan, build, migrasi, dan pengujian dijalankan secara eksklusif di dalam container Docker.

---

## 6. Dokumen Terkait
- [ARCHITECTURE.md](../ARCHITECTURE.md) - Topologi C4, kontrak trait connector, pipeline, dan runtime workers.
- [contracts/schema.sql](../contracts/schema.sql) & [contracts/openapi.yaml](../contracts/openapi.yaml) - Kontrak mesin PostgreSQL 17 & REST API.
- [specs/PRD.md](../specs/PRD.md) - Spesifikasi kebutuhan produk dan SLA.
- [specs/DATA_AND_API_SPEC.md](../specs/DATA_AND_API_SPEC.md) - Detail Redis keyspace, kontrak webhook Telegram, dan desain ERD.
