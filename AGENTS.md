# crypto-rust

Multi-tenant crypto futures trading, non-custodial vault, Telegram bot, and `/chart` terminal on `laravel-rust` (Rust 2024), TimescaleDB (PG 17), Redis 7, Inertia v3, React 19, Tailwind v4. Scope: **Personal workspace**.

<!-- AGENTS-GENERATED:START -->
## Commands

Run inside Docker dev (`docker compose -f docker-compose.yml -f docker-compose.dev.yml exec app <cmd>`) or natively:

- Dev stack: `docker compose -f docker-compose.yml -f docker-compose.dev.yml up -d --build` (`:8095`, Vite `:5173`)
- Migrate & seed: `cargo run -- migrate` / `cargo run -- db:seed`
- Rust tests: `cargo test` (filter: `cargo test <suite>`)
- Rust lint/fmt: `cargo clippy --all-targets -- -D warnings` / `cargo fmt --check`
- Frontend: `npm run types:check` / `npm run check` / `npm run build`
- E2E tests: `npm run test:e2e` (needs running app + `EXCHANGE_CONNECTOR_DRIVER=mock`)
- Doc gate: `bash scripts/verify-docs.sh`

Services: `app`, `market_worker` (`market:ingest`), `scheduler` (`schedule:work`), `postgres`, `redis`; dev `queue` (`queue:work`) & `autopilot` (`autopilot:run`) use `--profile workers`.
<!-- AGENTS-GENERATED:END -->

## Docs Map (Read Before Deep Exploration)

| Doc | Read When... |
| :--- | :--- |
| [docs/INDEX.md](docs/INDEX.md) | Finding any doc, ADR, guide, contract, or spec |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Tracing C4 topology, workers, exchange layers, or `/ws` + Redis flows |
| [docs/GLOSSARY.md](docs/GLOSSARY.md) | Mapping domain terms (Anti-FOMO, Algo order, Vault v2, CB) to code |
| [docs/contracts/schema.sql](docs/contracts/schema.sql) | Checking exact PG 17 / TimescaleDB DDL, CHECKs, or indexes |
| [docs/contracts/openapi.yaml](docs/contracts/openapi.yaml) | Checking `/api/v1/*` routes, auth, or JSON envelope contracts |
| [docs/adr/README.md](docs/adr/README.md) | Checking architectural trade-offs before refactoring |
| [docs/guides/local-dev.md](docs/guides/local-dev.md) | Setting up Docker dev, env keys, seeding, or E2E |
| [docs/guides/adding-a-feature.md](docs/guides/adding-a-feature.md) | Building a vertical slice (migration, model, action, handler, page, test) |
| [DESIGN.md](DESIGN.md) | Styling UI or `/chart` with Obsidian Nebula tokens |

## Key Locations

- Bootstrap, middleware & startup guards: `src/app.rs`, `src/config/services.rs`
- Routes & `/ws` hub: `src/routes/web.rs`, `src/routes/api.rs`, `src/http/handlers/ws.rs`
- 3-layer exchange connectors: `src/exchange/` (`traits.rs`, `connectors/binance/`, `connectors/mock.rs`)
- Vault & risk guards: `src/services/crypto_vault.rs`, `src/services/anti_fomo.rs`, `src/services/redis_risk.rs`

## Gotchas & Boundaries

- **Always** check `laravel-rust` docs via `.agents/skills/writing-laravel-rust-apps/SKILL.md` (reason: `laravel-rust 0.1` APIs differ from Laravel PHP).
- **Always** use `rust_decimal::Decimal` for prices, qty, margin, fees, PnL (reason: floats cause rounding bugs).
- **Always** enforce tenant `#[policy]` returning `404` on cross-tenant access and Redis locks (`src/services/redis_lock.rs`) before mutating trade state (reason: prevents IDOR and double-execution races).
- **Never** use `src/routes/channels.rs` for live updates (reason: unused starter stub; all live broadcasts use `GET /ws` + Redis Pub/Sub `CandlePubSubHub`).
- **Never** force-switch Binance `dualSidePosition` or store `can_withdraw = TRUE` keys (reason: CM-UM `-4067`/`-4068` errors and non-custodial vault invariant).
- **Never** read `.env` values or invoke office MCPs (`odoo-18-*`, `django-lokal`, `postgres-*`) (reason: secret hygiene and personal/office isolation).
- **Ask First** before destructive DB resets, changing `CryptoVault` v2 crypto params, or production deploys.

## Framework Skills (`.agents/skills/`)

`writing-laravel-rust-apps`, `database-and-models`, `validation-and-input`, `auth-and-authorization`, `queues-and-workflows`, `testing-laravel-rust-apps`, `inertia-frontend`.
