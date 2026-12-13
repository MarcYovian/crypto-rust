# Product Requirements Document (PRD) - `crypto-rust`

- **Versi Dokumen:** 1.2.0
- **Status:** Active Implementation (M1-M5 Web & E2E Selesai; tersisa WBS-5.6..5.8 Testnet Soak, Shadow Run & Production Cutover)
- **Target Repositori:** `crypto-rust`
- **Legacy Baseline:** `crypto-bot-v2` (Python 3.12 / FastAPI / aiogram 3)
- **Platform Target:** `laravel-rust 0.1`, Rust (Edition 2024), Tokio/Axum 0.8 (REST + WebSocket `/ws`), TimescaleDB (PostgreSQL 17), Redis 7, Inertia v3 + React 19 + TypeScript + Tailwind CSS v4 + `lightweight-charts 5.3` (Docker-only workflow)
- **Exchange Primer:** Binance Futures (USDⓈ-M) OpenAPI 3.0.2 (melalui Pluggable Exchange Connector Architecture)
- **Tanggal:** 2026-12-08

---

## 1. Executive Summary

`crypto-rust` adalah platform **multi-tenant automated crypto derivatives execution, risk governance, 24/7 autopilot position lifecycle, dan market data intelligence** yang ditulis ulang dari fondasi legacy Python (`crypto-bot-v2`) ke ekosistem **Laravel for Rust (`laravel-rust 0.1.5`)**.

Platform ini menyelesaikan masalah eksekusi sinyal futures secara manual (latensi copy-paste, kesalahan kalkulasi lot, FOMO chasing, dan kegagalan manajemen profit bertahap) sekaligus menyatukan dua antarmuka pengguna dalam satu sistem terintegrasi:
1. **Telegram Bot (Zero-Slash UI):** Untuk ingesti sinyal cepat dari channel VIP, preview kalkulasi risiko real-time, approval 1-tap dengan distributed lock, dan notifikasi lifecycle posisi 24/7.
2. **Web Dashboard & Obsidian Pro Charting Terminal (Inertia v3 + React 19 + Tailwind CSS v4):** Antarmuka desktop/mobile modern untuk manajemen kredensial multi-exchange terenkripsi, kontrol risiko/circuit breaker, linking Telegram, serta terminal charting real-time full-viewport (`/chart`) berbasis TimescaleDB + `lightweight-charts` dengan indikator Web Worker, canvas drawing tools, multi-watchlist, price alerts, dan Bar Replay.
3. **Web Monitoring & Trade Operations (`/signals`, `/trades`, `/trades/{id}`, `/market-data`):** Monitoring portofolio trade live, inspeksi order `REGULAR` vs `ALGO_CONDITIONAL`, audit trail eksekusi sinyal otomatis, serta funding rate, open interest, dan `market_data_issues`.

Di lapisan integrasi exchange, `crypto-rust` mengadopsi **Pluggable 3-Layer Exchange Connector Architecture** (terinspirasi dari pola `odoo18_gateway` yang dimodernisasi untuk async Rust dengan `rust_decimal`) serta menghadirkan **kepatuhan penuh terhadap Binance Futures (USDⓈ-M) OpenAPI 3.0.2** untuk menutup seluruh celah krusial yang ditemukan pada implementasi `crypto-bot-v2`.

---

## 2. Problem Statement & Alasan Rewrite ke Laravel Rust

### 2.1 Masalah Bisnis & Operasional Trading (Domain Problem)
Trader ritel maupun semi-profesional yang mengikuti channel sinyal futures (seperti *AI FUTURE SIGNAL* dan sindikat sinyal VIP) menghadapi empat titik kegagalan fatal saat melakukan eksekusi manual di market derivatif 24/7:
1. **Latensi Copy-Paste & App-Switching (5-30 detik):** Waktu antara membaca sinyal di Telegram, membuka aplikasi exchange, memilih kontrak, mengatur leverage, menghitung ukuran kontrak, hingga memasang entry/SL/TP menyebabkan slippage signifikan atau tertinggalnya entry ideal.
2. **Fat-Finger & Kesalahan Matematis:** Di bawah tekanan volatilitas, trader sering salah menghitung lot size terhadap ekuitas akun, lupa menyesuaikan `stepSize`/`tickSize`, atau terbalik mengisi Stop Loss dan Take Profit.
3. **FOMO Chasing & Adverse Selection:** Masuk terlambat ketika harga sudah lari >2% dari target entry atau bahkan sudah menyentuh TP1 merusak rasio Risk-to-Reward (R:R) dan meningkatkan probabilitas stop-out saat pullback.
4. **Ketiadaan Disiplin Exit 24/7:** Eksekusi multi-stage profit taking (50% di TP1 + pindah SL ke Break-Even Price, 30% di TP2 + trailing SL ke TP1, 20% runner di TP3) sulit dijaga secara manual ketika trader tidur atau bekerja.

### 2.2 Celah Kritis pada Legacy `crypto-bot-v2` (Technical Debt & OpenAPI Gaps)
Hasil audit langsung terhadap kode legacy `crypto-bot-v2` menemukan keterbatasan struktural dan bug kepatuhan Binance yang berisiko di produksi:

| Kategori | Temuan pada `crypto-bot-v2` | Dampak di Produksi |
| :--- | :--- | :--- |
| **Tight Coupling Exchange** | `BinanceFuturesClient` terikat langsung di `app/exchange/factory.py`, `app/services/*`, dan `app/worker/*` tanpa interface/trait abstraksi. | Penambahan exchange baru (Bybit/OKX) memaksa perubahan masif di lapisan domain dan worker. |
| **Endpoint Binance Lama** | Masih menggunakan `/fapi/v2/account` dan `/fapi/v2/positionRisk`; belum memakai `/fapi/v1/accountConfig` dan `/fapi/v2/ticker/price`. | Risiko depresiasi endpoint dan kurangnya visibilitas konfigurasi posisi/margin akun. |
| **Split Regular vs Algo Order Bug** | `place_order` mengirim `STOP_MARKET`/`TAKE_PROFIT_MARKET`/`TRAILING_STOP_MARKET` ke `/fapi/v1/algoOrder`, tetapi `get_open_orders` hanya memanggil `GET /fapi/v1/openOrders` (tidak memanggil `GET /fapi/v1/openAlgoOrders`), dan `UserStreamSupervisor` hanya memproses `ORDER_TRADE_UPDATE` (mengabaikan `ALGO_UPDATE`). | Autopilot reconciliation tidak melihat order SL/BEP_SL/TRAILING_SL aktif di Binance, menandai order lokal sebagai `CANCELED`, lalu berulang kali mencoba memasang ulang SL. |
| **Signing & Transport Bug** | `BinanceFuturesClient._request` menandatangani parameter *sebelum* retry loop; mengirim parameter `POST`/`PUT` lewat query string bukan `application/x-www-form-urlencoded` body; dan menandatangani `/fapi/v1/listenKey` (`USER_STREAM`) padahal seharusnya unsigned (cukup `X-MBX-APIKEY`). | Retry setelah delay memicu error `-1021` (timestamp di luar `recvWindow`); penyimpangan standar HTTP Binance untuk `POST`/`PUT` dan `USER_STREAM`. |
| **Filter & Endpoint Auth Bug** | Entry `LIMIT` order di `order_execution.py` tidak memanggil `round_to_tick`; `SymbolFilterService` memanggil `get_leverage_bracket` lewat `get_public_client()` tanpa autentikasi sehingga selalu gagal; kode error `-2021`, `-4067`, `-4068`, `-5047` belum ditangani eksplisit. | Order `LIMIT` berisiko ditolak filter `PRICE_FILTER` (`-4014`); cap leverage per symbol tidak akurat; konflik mode posisi gagal ditangani dengan diagnostik jelas. |
| **CM-UM Integration Readiness** | Belum memverifikasi `dualSidePosition` bersama antara USDⓈ-M (UM) dan COIN-M (CM) terkait integrasi Binance CM-UM (`2026-06-30`). | Risiko kegagalan order atau error `-4067`/`-4068` apabila akun tenant memiliki posisi/order aktif di COIN-M. |
| **Runtime & Web Surface** | `uvicorn --workers 1` karena dispatcher Telegram in-process; ketergantungan Python GIL; Web Dashboard belum tersedia (ditunda di `PRD.md` lama); `market_data.py` ada di model tetapi belum terhubung ke worker/API. | Skalabilitas WebSocket ribuan stream terbatas; operator tidak punya dashboard visual untuk audit, monitoring, dan analitik pasar. |

### 2.3 Kenapa Rewrite ke `crypto-rust` (`laravel-rust 0.1.5`)
1. **Deterministic Latency & Memory Safety:** Rust `1.100.1` + Tokio async runtime + `mimalloc` allocator menghilangkan garbage-collection pauses dan overhead GIL untuk parsing sinyal sub-10ms, kriptografi AES-256-GCM, serta orkestrasi ribuan stream WebSocket.
2. **Compile-Time Financial Correctness:** Penggunaan `rust_decimal::Decimal` di seluruh domain trading dan konektor exchange menjamin nol IEEE-754 floating-point drift sejak kompilasi.
3. **Full-Stack Productivity dalam Satu Ekosistem:** `laravel-rust 0.1.5` menyediakan migrasi PostgreSQL (SQLx), model & policy authorization, typed request validation (`Valid<T>`), queued jobs (`laravel::queue`), durable workflows (`laravel::workflow`), scheduled tasks (`laravel::schedule`), events/listeners, serta **Inertia v3 + React 19 + Tailwind CSS v4** untuk Web Dashboard tanpa perlu memelihara dua backend/BFF terpisah.
4. **Clean Extensibility:** Pola 3-layer Pluggable Exchange Connector memungkinkan penambahan Bybit, OKX, dan `MockConnector` (untuk testing deterministik & paper trading) tanpa menyentuh business logic inti.

---

## 3. Target Users & Multi-Tenant Model

### 3.1 User Personas

| Dimensi | Persona 1: Solo Futures Trader | Persona 2: Active VIP Signal Subscriber | Persona 3: Disciplined Risk-Conscious Quant |
| :--- | :--- | :--- | :--- |
| **Profil** | Trader profesional sibuk, eksekusi 3-8 trade/minggu. | Trader aktif berlangganan 3+ channel VIP, 15-30 trade/hari. | Trader mekanis dengan aturan risiko ketat dan audit ledger. |
| **Konteks Harian** | Menerima sinyal saat jam kerja/perjalanan; butuh eksekusi 1-tap dan autopilot saat tidur. | Kewalahan membaca banyak sinyal; rentan FOMO chasing sinyal terlambat. | Membutuhkan sizing matematis presisi (2% equity), filter exchange akurat, dan riwayat audit lengkap. |
| **Kebutuhan Utama** | Telegram 1-tap approval + autopilot TP1/BEP/TP2/TP3/SL 24/7 + Web Dashboard untuk review. | Parsing instan beragam format teks + Anti-FOMO guard ketat + proteksi double-click. | `rust_decimal` rounding compliance + circuit breaker 24h + export/inspeksi riwayat via Web UI. |

### 3.2 Arsitektur Multi-Tenant & Non-Custodial Model
- **Unified Tenant Identity:** Setiap pengguna diwakili oleh record tunggal di tabel `users` (mendukung autentikasi sesi Web Laravel via email/password sekaligus binding unik ke `telegram_user_id` untuk interaksi Telegram Bot).
- **Multi-Provider Credentials:** Satu tenant dapat menghubungkan kredensial per `exchange_provider` (contoh: `BINANCE_FUTURES`, dan di fase lanjut `BYBIT_LINEAR`, `OKX_SWAP`) dengan dukungan mode `testnet` dan `mainnet`.
- **Zero-Trust Tenant Isolation:**
  - Seluruh tabel domain (`exchange_accounts`, `exchange_credential_secrets`, `signals`, `trades`, `orders`, `daily_risk_ledgers`, `trade_events`) terikat ke `user_id`.
  - Otorisasi menggunakan Laravel `#[policy]` pada setiap resource handler; akses lintas-tenant mengembalikan `404 Not Found` agar tidak membocorkan eksistensi ID.
  - Ciphertext kredensial mengikat `user_id` sebagai Additional Authenticated Data (AAD) pada AES-256-GCM sehingga pemindahan ciphertext antar tenant gagal secara kriptografis.
- **Non-Custodial Primacy:** Sistem tidak pernah menyimpan dana pengguna dan **wajib menolak** API key yang memiliki izin withdrawal (`enableWithdrawals == true`) atau tidak memiliki izin Futures/Trading.

---

## 4. Functional Requirements (FR)

Konvensi modalitas mengikuti **RFC 2119** (`MUST`, `SHOULD`, `MAY`, `MUST NOT`) dengan prioritas **P0 (MVP Core)**, **P1 (Web & Market Data Parity)**, dan **P2 (Multi-Exchange & Automation Expansion)**.

### 4.1 Module A: Multi-Tenant Identity, Onboarding & Cryptographic Vault

| ID | Kebutuhan Fungsional (RFC 2119) | Prioritas |
| :--- | :--- | :---: |
| **FR-01** | Sistem **MUST** menyediakan registrasi/autentikasi Web berbasis session `laravel::auth` dan auto-provisioning/linking akun via Telegram `/start` dengan `telegram_user_id` unik. | **P0** |
| **FR-02** | Sistem **MUST** mengenkripsi setiap API key dan secret (serta passphrase opsional) dengan **AES-256-GCM**, key derivation PBKDF2-HMAC-SHA256 (600.000 iterasi) + HKDF-SHA256 per field, 32-byte per-record salt, 96-bit random IV per operasi, AAD terikat `user_id`, dan memisahkan `auth_tag` per field (tidak digabung dalam satu kolom ambigu). Buffer plaintext di memori **MUST** dibersihkan segera setelah pemakaian menggunakan `zeroize`. | **P0** |
| **FR-03** | Sebelum menyimpan kredensial baru atau mengganti kredensial lama, `ExchangeConnector::verify_credentials()` **MUST** memverifikasi secara live bahwa key valid, izin Futures/Trading aktif (`canTrade == true` & `enableFutures == true`), dan izin withdrawal mati (`enableWithdrawals == false`). Key dengan izin withdrawal **MUST** ditolak dengan error `WITHDRAWAL_PERMISSION_NOT_ALLOWED` (HTTP 403). | **P0** |
| **FR-04** | Saat onboarding API key melalui Telegram Bot, pesan pengguna yang berisi plaintext key/secret **MUST** dihapus dari chat history via Telegram `deleteMessage` dalam budget `< 500 ms`, dan state sementara disimpan terenkripsi di Redis dengan TTL 180 detik. Sistem **MUST** menyediakan fitur cryptographic key shredding (`DELETE`) untuk menghapus permanen salt, IV, tag, dan ciphertext. | **P0** |

### 4.2 Module B: Pluggable Exchange Connector & Binance USDⓈ-M OpenAPI 3.0.2

| ID | Kebutuhan Fungsional (RFC 2119) | Prioritas |
| :--- | :--- | :---: |
| **FR-05** | Seluruh interaksi exchange di domain execution, sizing, market data, dan autopilot **MUST** melalui abstraksi trait `ExchangeConnector` dan `StreamAdapter` yang dikelola oleh `ConnectorRegistry` berdasarkan `exchange_provider` (`BINANCE_FUTURES`, `MOCK`, dan ekstensi `BYBIT_LINEAR`/`OKX_SWAP`). | **P0** |
| **FR-06** | Konektor `BINANCE_FUTURES` **MUST** mematuhi Binance Futures USDⓈ-M OpenAPI 3.0.2 secara penuh: menggunakan `GET /fapi/v3/account`, `GET /fapi/v3/positionRisk`, `GET /fapi/v1/accountConfig`, `GET /fapi/v2/ticker/price`, authenticated `GET /fapi/v1/leverageBracket`, dan unsigned `POST/PUT/DELETE /fapi/v1/listenKey` (hanya header `X-MBX-APIKEY`). | **P0** |
| **FR-07** | Konektor `BINANCE_FUTURES` **MUST** men-generate `timestamp` HMAC-SHA256 **di dalam** setiap iterasi retry loop untuk mencegah `-1021`, serta mengirim parameter `POST`/`PUT` melalui body `application/x-www-form-urlencoded` (bukan query string). | **P0** |
| **FR-08** | Konektor `BINANCE_FUTURES` **MUST** menyatukan siklus hidup order regular (`POST/GET/DELETE /fapi/v1/order`) dan order kondisional (`POST/GET/DELETE /fapi/v1/algoOrder` dengan `algoType=CONDITIONAL`, `triggerPrice`, `activatePrice`, `callbackRate`) di balik model `UnifiedOrder`: `get_open_orders` **MUST** menggabungkan `GET /fapi/v1/openOrders` dan `GET /fapi/v1/openAlgoOrders` secara paralel, serta `stream.rs` **MUST** menormalisasi event WebSocket `ALGO_UPDATE` sejajar dengan `ORDER_TRADE_UPDATE`. | **P0** |
| **FR-09** | `BinanceValidator` **MUST** menerapkan pembulatan `round_to_tick` pada **semua** harga `LIMIT`, stop/trigger price, BEP price, dan trailing stop; melakukan `floor_to_step` pada kuantitas; memeriksa `dualSidePosition` (kesadaran integrasi Binance CM-UM `2026-06-30`); dan memetakan kode error `-2021`, `-4067`, `-4068`, dan `-5047` secara eksplisit ke `ExchangeError`. | **P0** |

### 4.3 Module C: Signal Ingestion, Validation & Deviation Evaluation

| ID | Kebutuhan Fungsional (RFC 2119) | Prioritas |
| :--- | :--- | :---: |
| **FR-10** | Signal parser deterministik (tanpa network call) **MUST** menormalisasi Unicode (NFKC, dash/zero-width/markdown cleanup) dan mengekstrak 5 field wajib (`symbol`, `side`, `entry` single atau range, `stop_loss`, `tp1..tp3`), memetakan alias pengali 1000x (`PEPE` -> `1000PEPEUSDT`, `SHIB`, `FLOKI`, dll.), serta mengekstrak `leverage` opsional (default 10x) dan `confidence_score`. | **P0** |
| **FR-11** | Validator **MUST** menegakkan hierarki harga (`LONG`: `SL < Entry < TP1 < TP2 < TP3`; `SHORT`: `SL > Entry > TP1 > TP2 > TP3`), jarak SL antara `0.10%` hingga `15.00%`, serta tetap menyimpan sinyal gagal validasi numerik ke tabel `signals` dengan status `REJECTED` untuk kebutuhan audit. | **P0** |
| **FR-12** | Deviation engine **MUST** mengambil mark price terkini (prioritas Redis ticker cache dengan batas staleness `1500ms`, fallback ke REST `ExchangeConnector::get_mark_price`), menghitung deviasi terarah, dan merekomendasikan `LIMIT` jika deviasi merugikan `> +0.20%` atau `MARKET` jika `<= +0.20%`. Jika entry berbentuk range dan harga live berada di dalam `[entry_min, entry_max]`, harga live **MUST** dipakai sebagai `entry_target` dengan mode `MARKET`. | **P0** |

### 4.4 Module D: Interactive Approval, Pre-Flight Anti-FOMO & Dynamic Position Sizing

| ID | Kebutuhan Fungsional (RFC 2119) | Prioritas |
| :--- | :--- | :---: |
| **FR-13** | Sinyal valid **MUST** membuat trade berstatus `PENDING_APPROVAL` dengan jendela kedaluwarsa `180 detik` dan merender kartu approval di Telegram (dan tersedia di Web Dashboard). Tindakan approval **MUST** dilindungi atomic Redis distributed lock (`lock:trade:approval:{user_id}:{trade_id}`) agar double-click tidak pernah mengirim order ganda. | **P0** |
| **FR-14** | Pada milidetik approval dieksekusi, Pre-Flight Anti-FOMO Guard **MUST** mengambil ulang mark price live dan menggagalkan eksekusi ke status `ABORTED_FOMO` jika: (a) harga sudah menyentuh `TP1`, (b) harga sudah menembus `SL`, atau (c) deviasi merugikan melebihi `2.00%`. | **P0** |
| **FR-15** | Dynamic Position Sizer **MUST** mengambil ekuitas live akun (`totalMarginBalance`) dan free margin (`availableBalance`) via `ExchangeConnector`, menghitung `max_risk = equity * risk_per_trade_pct / 100`, menghitung `raw_qty = max_risk / |entry - SL|`, melakukan `floor_to_step`, meng-clamp leverage terhadap `leverageBracket` symbol, dan menolak eksekusi jika `< minQty`, `< minNotional`, atau `required_margin > available_balance`. | **P0** |

### 4.5 Module E: Order Execution, 24/7 Autopilot Lifecycle & Reconciliation

| ID | Kebutuhan Fungsional (RFC 2119) | Prioritas |
| :--- | :--- | :---: |
| **FR-16** | Execution engine **MUST** mengatur margin type & leverage, mengirim entry order (`MARKET` atau `LIMIT GTC`) dengan `client_order_id` deterministik, dan jika langsung `FILLED`, dalam transaksi eksekusi yang sama segera memasang protective stop (`STOP_MARKET`, `reduceOnly=true`, dikirim via `algoOrder` di Binance) untuk 100% posisi. Jika pemasangan protective stop awal gagal, sistem **MUST** langsung mengeksekusi emergency market flatten agar tidak pernah ada posisi terbuka tanpa SL. | **P0** |
| **FR-17** | Untuk entry `LIMIT` yang belum terisi (`WAITING_ENTRY`), autopilot worker **MUST** memantau fill via private User Data Stream (`ORDER_TRADE_UPDATE`) dan polling cadangan (`5 detik`), serta membatalkan/menolak setup jika order expired/canceled di exchange tanpa fill. | **P0** |
| **FR-18** | 24/7 Autopilot Lifecycle FSM (selalu dijalankan di bawah Redis `lock:trade:lifecycle:{trade_id}`) **MUST** mengelola tangga Take Profit `50/30/20` (sisa pembulatan `stepSize` dialokasikan ke TP3): | **P0** |
| | - **TP1 Hit:** Market-close 50% (reduce-only), batalkan SL lama, pasang `BEP_SL` pada harga break-even (`entry +/- BEP_FEE_BUFFER_PCT 0.08%`, tick-rounded), ubah status trade ke `PARTIALLY_CLOSED` (target TP1 ditandai `FILLED` di `trade_targets`). | |
| | - **TP2 Hit:** Market-close 30% (reduce-only), batalkan `BEP_SL`, pasang `TRAILING_SL` di level `TP1`, pertahankan status trade `PARTIALLY_CLOSED` (target TP2 ditandai `FILLED` di `trade_targets`). | |
| | - **TP3 Hit:** Market-close sisa 20% (reduce-only), batalkan seluruh sisa open order (regular + algo), hitung net realized PnL (setelah taker fee) & ROI %, tutup trade ke `CLOSED` (`exit_reason = 'ALL_TARGETS_HIT'`), kirim laporan performa. | |
| | - **SL / BEP_SL / TRAILING_SL Hit:** Deteksi via `ALGO_UPDATE` / `ORDER_TRADE_UPDATE` (atau SL fallback buffer `0.15%` di mark price monitor), batalkan seluruh open order terkait, catat realized PnL ke ledger risiko, ubah status ke `SL_HIT`. | |
| **FR-19** | Sistem **MUST** menjalankan shared public Mark Price WebSocket (`!markPrice@arr@1s`) dan per-tenant isolated User Data Stream (`listenKey` keep-alive setiap 25-30 menit, auto-reconnect < 3s). Reconciliation loop periodik (setiap 60 detik) dan perintah one-shot CLI (`laravel autopilot:reconcile`) **MUST** menyinkronkan regular + algo open orders, memasang ulang SL jika terdeteksi hilang di exchange, dan menyelesaikan (`MANUAL_CLOSE`) posisi yang ditutup manual di luar sistem. | **P0** |
| **FR-20** | Sistem **MUST** menyediakan Emergency Close (`POST /trades/{id}/emergency-close` di Web/API dan tombol inline di Telegram) untuk menutup 100% sisa posisi di market dan membatalkan seluruh order regular maupun algo yang masih terbuka. | **P0** |

### 4.6 Module F: Multi-Tenant Risk Governance & Rolling 24h Circuit Breaker

| ID | Kebutuhan Fungsional (RFC 2119) | Prioritas |
| :--- | :--- | :---: |
| **FR-21** | Sistem **MUST** mencatat realized PnL ke tabel `daily_risk_ledgers` (PostgreSQL) dan mengakumulasi realized loss pada jendela 24 jam berjalan di Redis Sorted Set (`user_losses:{exchange_account_id}`). Ketika kumulatif rugi >= `daily_loss_limit_pct` (default `5.00%`), status `exchange_accounts.circuit_breaker_status` **MUST** berubah menjadi `LOCKED`, approval sinyal baru ditolak (`403 CIRCUIT_BREAKER_ACTIVE`), posisi terbuka tetap terlindungi, dan notifikasi darurat dikirim. | **P0** |
| **FR-22** | Sistem **MUST** mengaktifkan kembali tenant secara otomatis setelah cooldown 24 jam berakhir (via janitor / scheduler), dan menyediakan manual reset override via API/Web/Telegram yang **MUST** mensyaratkan konfirmasi eksplisit (`confirm: true`) serta mencatat event `CIRCUIT_BREAKER_RESET` di `trade_events`. | **P0** |

### 4.7 Module G: Market Data Ingestion & Web Dashboard (Inertia v3 + React 19)

| ID | Kebutuhan Fungsional (RFC 2119) | Prioritas |
| :--- | :--- | :---: |
| **FR-23** | Sistem **SHOULD** menyediakan pipeline ingesti market data multi-provider untuk `instruments` (sync filter & precision trading perluasan M3 pada katalog M-Chart), `candles_1m` (hypertable TimescaleDB OHLCV beserta 9 continuous aggregates), `market_funding_rates`, dan `market_open_interest`, serta mendeteksi dan mencatat anomali data di `market_data_issues` (gap waktu, spike tidak wajar, volume nol). | **P1** |
| **FR-24** | Sistem **SHOULD** menyediakan Web Dashboard berbasis **Inertia v3 + React 19 + TypeScript + Tailwind CSS v4** dengan halaman terstruktur: Dashboard Overview (live active exchange balance USDT, unrealized PnL, gross & net realized PnL `24h`/`7d`/`30d`, active exchange positions, equity, active trades, 24h risk gauge, stream health), Signal Ingestion & History, Trade Lifecycle Detail (orders regular & algo + audit timeline), Risk & Circuit Breaker Panel, Credential Vault Manager, dan Market Data Explorer. | **P1 (Done)** |
| **FR-25** | Web Dashboard **SHOULD** menerima pembaruan real-time atas status trade, harga mark, dan alert circuit breaker melalui Axum WebSocket Hub (`GET /ws`, `CandlePubSubHub` + Redis Pub/Sub `trade:user:{uid}`, `risk:user:{uid}`, `alert:user:{uid}`) tanpa perlu refresh halaman manual. | **P1 (Done)** |
| **FR-26** | Telegram Bot **MUST** tetap menerapkan **Zero-Slash Navigation Policy** (`/start` satu-satunya slash command), menggunakan persistent Reply Keyboard + Inline Keyboards dengan tombol `[Back]` dan `[Cancel]` di setiap alur modal. | **P0** |

### 4.8 Module H: Obsidian Pro Charting Terminal (`/chart`) [Implemented: Phase 1-4]

| ID | Kebutuhan Fungsional (RFC 2119) | Prioritas |
| :--- | :--- | :---: |
| **FR-30** | Sistem **MUST** menyediakan full-viewport charting terminal (`/chart`) di dalam `TerminalShell` (`100dvh`, desktop dan responsive mobile dengan slide-over drawer, `< md` Tools Bottom Sheet, dan `Range` popover) menggunakan `lightweight-charts` dengan 7 gaya chart (`Candlestick`, `Hollow Candles`, `Heikin Ashi`, `OHLC Bars`, `Line`, `Area`, `Baseline`), Volume histogram, live candle countdown, scale toggles (`%`, `log`, `auto`), quick date range presets (`1D`..`All`), clock + sinkronisasi timezone (UTC & lokal browser), fullscreen toggle, dan export screenshot PNG (`{TICKER}_{tf}.png`). | **P1 (Done)** |
| **FR-31** | Sistem **MUST** menyajikan data OHLCV historis dari **10 timeframe** TimescaleDB (`candles_1m` hypertable + 9 continuous aggregates: `3m`, `5m`, `15m`, `30m`, `1h`, `2h`, `4h`, `1d`, `1w`) dengan pagination infinite-scroll (`to`, `limit`), menggabungkan candle live dari Redis (`live:{SYMBOL}:{tf}`), menerima pembaruan WebSocket `/ws` (`series.update()`), dan menjalankan **9 indikator teknikal** (`EMA`, `SMA`, `RSI`, `MACD`, `BB`, `VWAP`, `ATR`, `STOCH`, `SUPERTREND`) dengan Web Worker offload (`> 5000` bars) serta on-canvas interactive legend (toggle visibilitas, edit parameter/warna, hapus). | **P1 (Done)** |
| **FR-32** | Sistem **MUST** mendukung manajemen multi-watchlist (`watchlists` + `watchlist_items` dengan daftar bawaan `"Favorites"`, badge warna, reorder `item_ids`, pencarian simbol `all=true` untuk instrumen Binance USD-M Futures dan aktivasi streaming on-demand `is_streaming`) serta panel **Symbol Details** real-time (24h ticker, Mark Price, Funding Rate + countdown, Day's Range, 52-Week High/Low, dan rata-rata volume 30 hari dari `/api/v1/instruments/{id}/stats`). | **P1 (Done)** |
| **FR-33** | Sistem **MUST** menyediakan **9 drawing tools persisten** berbasis `ISeriesPrimitive` (`trendline`, `ray`, `hline`, `vline`, `fib_retracement`, `rectangle`, `long_position`, `short_position`, `text`) plus tool pengukuran sementara `ruler`, magnet crosshair snapping, floating `DrawingToolbar`, kontrol global Lock All / Hide All / Clear All, client-side Undo/Redo, serta persistensi ke PostgreSQL (`chart_drawings`, `chart_layouts`, `layout_indicators`). | **P1 (Done)** |
| **FR-34** | Sistem **MUST** menyediakan **Price Alerts** (`crossing_up`, `crossing_down`, `crossing`, one-shot maupun `is_repeating`) yang dievaluasi real-time oleh `PriceAlertEvaluator` di `market:ingest`, mengirim notifikasi toast WebSocket (`alert:user:{user_id}`) + audio chime dan notifikasi Telegram opsional, merender garis harga horizontal di chart, serta menyediakan **Bar Replay Mode** (pick cut point, play/pause, `+1` step, `1x`/`2x`/`5x`/`10x`) dan keyboard shortcuts (`/`, `Alt+H`, `Alt+T`, `Alt+F`, `Alt+A`, `Delete`/`Backspace`, `Ctrl/Cmd+Z`, `Ctrl/Cmd+Shift+Z`, `Ctrl+Y`, `Esc`). | **P1 (Done)** |

### 4.9 Backlog Fitur Lanjutan (Post-MVP - P2)

| ID | Kebutuhan Fungsional (RFC 2119) | Prioritas |
| :--- | :--- | :---: |
| **FR-27** | Sistem **MAY** menambahkan konektor produksi untuk **Bybit Linear Perpetuals** dan **OKX Perpetual Swaps** menggunakan trait `ExchangeConnector` yang sama. | **P2** |
| **FR-28** | Sistem **MAY** mendukung mode paper trading berbasis `MockConnector` menggunakan feed harga live `!markPrice@arr@1s` tanpa menyentuh saldo riil. | **P2** |
| **FR-29** | Sistem **MAY** mendukung rasio split Take Profit yang dapat dikustomisasi per tenant (misal `40/40/20` atau `70/20/10`), multi-entry DCA laddering, serta whitelist channel VIP untuk auto-approval terverifikasi. | **P2** |

---

## 5. User Stories & Acceptance Criteria (Given-When-Then)

### US-01: Registrasi Kredensial Exchange Non-Custodial (P0)
> *Sebagai trader*, saya ingin mendaftarkan API key Binance Futures lewat Telegram atau Web Dashboard dengan validasi otomatis izin non-custodial, agar dana saya tidak pernah berisiko ditarik oleh sistem.

```gherkin
Scenario: Penolakan API Key yang memiliki izin withdrawal
  Given seorang tenant terautentikasi sedang mendaftarkan kredensial provider "BINANCE_FUTURES"
  When sistem memanggil BinanceConnector::verify_credentials()
  And endpoint API restrictions mengembalikan enableWithdrawals = true
  Then sistem menolak pendaftaran dengan error code "WITHDRAWAL_PERMISSION_NOT_ALLOWED" (HTTP 403)
  And tidak ada baris yang disimpan ke tabel "exchange_accounts" maupun "exchange_credential_secrets"
  And buffer plaintext API key/secret di memori langsung di-zeroize
  And jika via Telegram, pesan berisi secret sudah terhapus dalam < 500 ms
```

### US-02: Parsing Sinyal, Normalisasi 1000x & Rekomendasi Order Type (P0)
> *Sebagai trader*, saya ingin sinyal berformat bebas yang saya kirim di-parse menjadi parameter tervalidasi lengkap dengan rekomendasi `MARKET` atau `LIMIT`, agar saya tidak salah entry saat harga bergerak cepat.

```gherkin
Scenario: Sinyal LONG valid dengan deviasi +0.35% merekomendasikan LIMIT order
  Given tenant berstatus "ACTIVE" memiliki kredensial terverifikasi
  And mark price live "1000PEPEUSDT" di Redis ticker cache adalah "0.01003500" (usia < 1500 ms)
  When tenant mengirim teks sinyal "Pair: PEPE/USDT | LONG | Entry: 0.010000 | SL: 0.009700 | TP1: 0.010300 | TP2: 0.010600 | TP3: 0.011000 | Lev: 15x"
  Then parser menormalisasi symbol menjadi "1000PEPEUSDT"
  And validator memastikan SL < Entry < TP1 < TP2 < TP3 dan jarak SL 3.00% berada dalam batas 0.10%..15.00%
  And deviation engine menghitung deviasi "+0.3500%" (> +0.20%)
  And sistem membuat record signal "VALID" dan trade "PENDING_APPROVAL" dengan proposed_order_type = "LIMIT"
```

### US-03: Approval Atomik, Anti-FOMO Guard & Dynamic Sizing (P0)
> *Sebagai trader*, saya ingin sistem memblokir klik ganda, mengecek ulang kondisi Anti-FOMO saat approval, dan menghitung ukuran posisi tepat 2% dari ekuitas live, agar risiko per transaksi terkontrol ketat.

```gherkin
Scenario: Approval ditolak oleh Pre-Flight Anti-FOMO ketika harga sudah menyentuh TP1
  Given trade berstatus "PENDING_APPROVAL" untuk "BTCUSDT" LONG dengan planned_entry "64000.00", SL "63000.00", TP1 "65000.00" dan belum melewati TTL 180s
  When tenant menekan tombol Approve (dan Redis lock "lock:trade:approval:{user}:{trade}" berhasil diperoleh)
  And mark price live terbaru yang diambil saat approval adalah "65020.00" (>= TP1)
  Then Anti-FOMO guard menggagalkan eksekusi
  And tidak ada order yang dikirim ke Binance
  And status trade berubah menjadi "ABORTED_FOMO" dengan exit_reason "FOMO_ABORT"
  And event "FOMO_ABORTED" dicatat di "trade_events" serta kartu Telegram/Web diperbarui
```

### US-04: Eksekusi Entry & Penempatan Algo SL dengan Proteksi Fail-Closed (P0)
> *Sebagai trader*, saya ingin setiap posisi terbuka langsung mendapat native conditional Stop-Market order di Binance `/fapi/v1/algoOrder`, dan langsung ditutup darurat jika pemasangan SL gagal, agar posisi tidak pernah telanjang.

```gherkin
Scenario: Entry MARKET terisi dan Algo Stop-Loss ditempatkan dengan presisi tickSize
  Given pre-flight Anti-FOMO lulus dan PositionSizer menghitung qty "0.066" BTC (stepSize "0.001") dari 2% ekuitas
  When BinanceConnector mengirim entry MARKET ke POST /fapi/v1/order dan mendapat status "FILLED" di harga "64050.00"
  Then sistem segera memanggil BinanceConnector::place_order() untuk STOP_MARKET reduceOnly=true di harga SL yang sudah dibulatkan ke tickSize
  And konektor memetakan request STOP_MARKET ke POST /fapi/v1/algoOrder dengan algoType="CONDITIONAL" dan triggerPrice
  And tabel "orders" menyimpan baris SL dengan order_category="ALGO_CONDITIONAL" dan exchange_algo_id terisi
  And status trade berubah menjadi "OPEN"
```

### US-05: Autopilot TP1/TP2/TP3 & Rekonsiliasi Dual Endpoint OpenOrders (P0)
> *Sebagai trader*, saya ingin autopilot memindahkan SL ke BEP saat TP1 tercapai dan rekonsiliasi mengenali order kondisional Algo di Binance, agar SL aktif tidak salah dideteksi sebagai order yang dibatalkan.

```gherkin
Scenario: Rekonsiliasi memverifikasi Algo SL aktif dan TP1 memindahkan SL ke BEP
  Given trade "BTCUSDT" LONG berstatus "OPEN" memiliki SL aktif di tabel "orders" dengan order_category="ALGO_CONDITIONAL" dan exchange_algo_id = 99887766
  When Autopilot menjalankan reconcile sweep untuk tenant tersebut
  Then BinanceConnector::get_open_orders("BTCUSDT") memanggil GET /fapi/v1/openOrders dan GET /fapi/v1/openAlgoOrders secara paralel
  And order algo 99887766 ditemukan dalam daftar open algo orders sehingga tidak ditandai "CANCELED"
  When mark price berikutnya menyentuh TP1
  Then sistem menutup 50% posisi di market, membatalkan Algo SL 99887766 via DELETE /fapi/v1/algoOrder, dan menempatkan Algo BEP_SL untuk sisa 50%
```

### US-06: Rolling 24h Circuit Breaker & Manual Reset (P0)
> *Sebagai trader*, saya ingin sistem otomatis membekukan pembukaan trade baru ketika kerugian realisasi 24 jam mencapai 5%, agar saya terlindung dari emotional revenge trading.

```gherkin
Scenario: Circuit breaker mengunci akun saat loss 24 jam mencapai batas
  Given tenant dengan starting_equity "10000.00" USDT dan daily_loss_limit_pct "5.00%"
  And akumulasi loss realisasi dalam 24 jam terakhir di Redis dan PostgreSQL adalah "350.00" USDT
  When sebuah posisi tertutup di Stop-Loss dengan net loss tambahan "-160.00" USDT (total 5.10%)
  Then RiskService memperbarui status `exchange_accounts.circuit_breaker_status` menjadi "LOCKED" dan menyetel cooldown 24 jam di Redis
  And event "CIRCUIT_BREAKER_TRIPPED" tercatat di "trade_events"
  And semua percobaan approval baru ditolak dengan "CIRCUIT_BREAKER_ACTIVE" (HTTP 403) hingga cooldown habis atau di-reset manual dengan confirm=true
```

### US-07: Monitoring & Emergency Close via Web Dashboard (P1)
> *Sebagai trader*, saya ingin melihat posisi aktif, order regular/algo, dan metrik risiko di Web Dashboard serta melakukan emergency close bila diperlukan, agar kontrol penuh tersedia di desktop maupun mobile.

```gherkin
Scenario: Tenant menutup posisi aktif dari halaman Trade Detail di Web Dashboard
  Given tenant telah login pada Web Dashboard Inertia v3 / React 19
  When tenant membuka "/trades/{id}" dan menekan tombol "Emergency Close" lalu mengonfirmasi modal
  Then server memvalidasi kepemilikan melalui TradePolicy
  And sistem menutup sisa kuantitas di market serta membatalkan seluruh open regular dan algo orders
  And status trade menjadi "CLOSED" dengan exit_reason "MANUAL_CLOSE" dan tampilan UI diperbarui via redirect/broadcast
```

---

## 6. Non-Functional Requirements (NFR)

| ID | Dimensi | Target SLA Kuantitatif | Metode Verifikasi |
| :--- | :--- | :--- | :--- |
| **NFR-PERF-01** | **Signal Parsing Latency** | P95 `< 10 ms` (in-memory Rust regex + Unicode normalization) | Benchmark / unit test timing |
| **NFR-PERF-02** | **Signal Parse-to-Card Latency** | P95 `< 400 ms` (P99 `< 800 ms`) dari webhook masuk hingga render card Telegram | Tracing span `trace_id` |
| **NFR-PERF-03** | **Order Dispatch Latency** | P95 `< 200 ms` dari klik Approve (internal engine) hingga kirim HTTP ke Binance (di luar network RTT exchange) | Structured tracing & metrics |
| **NFR-PERF-04** | **Database Query Latency** | P95 `< 10 ms` untuk query berindeks per tenant pada PostgreSQL 17 | SQLx query timing & `EXPLAIN ANALYZE` |
| **NFR-PREC-01** | **Financial Arithmetic Precision** | `100%` `rust_decimal::Decimal` + PostgreSQL `NUMERIC(18, 8)` / `NUMERIC(8, 4)`; nol `f64` untuk harga, qty, margin, fee, atau PnL | Clippy rules + code audit |
| **NFR-SEC-01** | **Credential Encryption & Zeroization** | `100%` AES-256-GCM + AAD `user_id` + `zeroize` plaintext di drop; nol secret di log, DB plaintext, atau Inertia props | Unit test vault + `tracing` redaction test |
| **NFR-SEC-02** | **Telegram Secret Hygiene** | Penghapusan pesan berisi API key/secret dalam `< 500 ms` (`within_budget`) | Log telemetry `purge_ms` |
| **NFR-SEC-03** | **Webhook & API Hardening** | Constant-time comparison untuk `X-Telegram-Bot-Api-Secret-Token` & `X-Internal-Token`; Redis replay guard (`update_id`); rate limiting per IP & tenant | Feature/contract security tests |
| **NFR-REL-01** | **Stream Recovery & Uptime** | Auto-reconnect WebSocket `< 3.0 detik` dengan exponential backoff + jitter; keep-alive `listenKey` tiap `25 menit`; ketersediaan stream `>= 99.9%` | Integration tests & heartbeat monitor |
| **NFR-REL-02** | **Naked Position Prevention** | `100%` posisi terisi wajib memiliki protective SL aktif atau langsung di-flatten darurat apabila placement SL gagal | Fault-injection test `MockConnector` |
| **NFR-REL-03** | **Idempotency & Concurrency** | `0` order duplikat akibat double-click/replay melalui Redis `SET NX EX` lock + Lua compare-and-delete + `client_order_id` deterministik | Concurrency stress test |
| **NFR-OBS-01** | **Observability & Tracing** | Structured JSON logs (`tracing`) membawa `trace_id`, `tenant_id`, `trade_id`; dukungan OpenTelemetry OTLP; endpoint probe `/up` dan `/api/v1/health/{live,ready}` | Healthcheck & log schema test |

---

## 7. Out of Scope

Lingkup berikut **secara eksplisit dikeluarkan** dari rilis `crypto-rust` (MVP & P1) untuk mencegah scope creep:
1. **Spot, Options, Coin-M Direct Execution, atau DeFi Protocols:** Eksekusi utama berfokus pada USDⓈ-M Perpetual Futures (meski sistem sadar terhadap shared `dualSidePosition` Binance CM-UM).
2. **Custodial Fund Management & Fiat On/Off-Ramp:** Platform tidak menerima deposit dana user, tidak mengelola transfer wallet internal/eksternal, dan menolak API key dengan hak withdrawal.
3. **Proprietary AI Signal Generation / Auto-Predictor:** Sistem adalah execution, risk management, dan market data telemetry engine; bukan penghasil sinyal trading berbasis ML/AI.
4. **Discretionary Order Execution, DOM Orderbook & Crypto News Feed:** Terminal `/chart` berfokus penuh pada charting teknikal, analitik pasar multi-timeframe, drawing primitives, watchlist, Bar Replay, dan price alerts; eksekusi order diskresioner langsung dari UI chart (manual order ticket), Depth of Market (DOM / L2 orderbook ladder), serta agregator berita kripto tetap berada di luar lingkup rilis saat ini (kandidat backlog masa depan).
5. **Native Mobile Apps (iOS / Android):** Akses mobile dilayani oleh Telegram Bot dan responsive Web Dashboard + `/chart` terminal (Tailwind CSS v4).

---

## 8. Success Metrics (KPIs)

| Metrik Bisnis / Teknis | Target Rilis `crypto-rust` | Cara Pengukuran |
| :--- | :---: | :--- |
| **Binance OpenAPI 3.0.2 Compliance Score** | `100%` (0 endpoint v2/deprecated, 0 gap algo/regular reconciliation) | Contract test suite + checklist audit terhadap OpenAPI 3.0.2 |
| **Runaway FOMO Entries Permitted** | `0.0%` | Rasio trade dieksekusi saat `deviation > 2.0%` atau pasca TP1/SL di `trade_events` |
| **Break-Even (BEP) Relocation Reliability** | `100.0%` | Rasio event `TP1_HIT_BEP_MOVED` sukses dibanding total posisi yang mencapai TP1 |
| **False Reconciliation SL Discrepancy Rate** | `0.0%` (turun dari risiko tinggi di v2 akibat missing `openAlgoOrders`) | Jumlah false-positive `RECONCILED_MISSING_STOP` di log produksi/staging |
| **Signal Parse-to-Card Latency (P95)** | `< 400 ms` | Histograms pada span ingress Telegram hingga `sendMessage` ACK |
| **Single-Trade Max Loss at SL Compliance** | `<= configured risk_per_trade_pct` (default `2.00%`) | Audit selisih `risk_amount_usdt / live_equity` pada seluruh trade tertutup |
| **Zero Plaintext Credential Exposure** | `0` insiden | Static analysis, test log masking, dan audit props Inertia |
