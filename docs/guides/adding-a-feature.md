# Adding a Feature (Vertical Slice Checklist)

End-to-end checklist for adding a new domain feature in `crypto-rust` while keeping backend, frontend, security boundaries, tests, and documentation synchronized.

---

## 1. Pre-Flight Context Check

1. Check [../ARCHITECTURE.md](../ARCHITECTURE.md) and [../adr/README.md](../adr/README.md) to confirm your change does not violate existing invariants (e.g., `rust_decimal`, non-custodial vault, single-writer Redis locks, `/ws` over `channels.rs`).
2. Check installed `laravel-rust` APIs via `.agents/skills/writing-laravel-rust-apps/SKILL.md` (never guess from Laravel PHP).

---

## 2. Database & Model Layer

1. **Forward-only migration** in `database/migrations/<timestamp>_<description>.rs`:
   - Use `UUID` PKs for domain tables and `user_id BIGINT REFERENCES users(id)` (see [ADR-0006](../adr/0006-dual-pk-strategy-and-encrypted-queue-envelopes.md)).
   - Add explicit `CHECK` constraints for status enums, numeric ranges, and tenant integrity.
   - Register the migration in `database/migrations/mod.rs`.
2. **Model, Factory & Policy** in `src/models/<domain>.rs`:
   - Keep `#[model]`, factory, and tenant-scoped `#[policy]` in the same file.
   - Ensure cross-tenant policy checks return `404` (never leak resource existence with `403`).

---

## 3. Domain Action & HTTP Handler Layer

1. **Action module** in `src/actions/<domain>.rs`:
   - Keep business logic, DB transactions, Redis distributed locks (`src/services/redis_lock.rs`), and audit logging (`trade_events`) inside actions, not handlers.
   - Use `rust_decimal::Decimal` for any financial calculation.
2. **Resource handlers**:
   - Web/Inertia handler in `src/http/handlers/<resource>.rs`, registered in `src/routes/web.rs`.
   - REST API handler in `src/http/handlers/api/<resource>.rs`, registered in `src/routes/api.rs` under Session + CSRF + `Authenticate`, returning `src/http/envelope.rs` (`Envelope::ok` / `Envelope::err`).
   - Add `Throttle` middleware on sensitive write endpoints.
3. **Real-time updates & Redis keys (if needed)**:
   - Publish to user-scoped Redis channels (`trade:user:{uid}`, `risk:user:{uid}`, `alert:user:{uid}`) via `src/services/ws_publisher.rs`.
   - Always wrap new Redis keys and Pub/Sub channel names with `crate::services::redis_ns::key(...)` / `redis_ns::channel(...)` so parallel `#[laravel::test]` runs stay isolated automatically.

---

## 4. Frontend Layer (`resources/js/`)

1. Mirror any new DTOs in `resources/js/types/index.ts`.
2. Add or update the Inertia page in `resources/js/pages/<Feature>/Index.tsx` using `AppShell` (or `TerminalShell` for `/chart`), styled with Obsidian Nebula tokens from [../../DESIGN.md](../../DESIGN.md).
3. Ensure WCAG 2.2 AA compliance (visible or `sr-only` `<h1>`, keyboard focus states, no console errors).

---

## 5. Tests & Documentation Sync (Same PR)

1. **Backend tests (`tests/<feature>.rs`):**
   - Test `401` unauthenticated access, happy path, validation errors, and cross-tenant `404` IDOR isolation.
   - Use `MockConnector` (`src/exchange/connectors/mock.rs`) for exchange interactions.
2. **Frontend & E2E verification:**
   - Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `npm run types:check`, `npm run check`, and `npm run build`.
3. **Update docs & contracts in the same PR:**
   - Update [../contracts/schema.sql](../contracts/schema.sql) if migrations were added.
   - Update [../contracts/openapi.yaml](../contracts/openapi.yaml) if `/api/v1/*` routes changed.
   - Add an ADR in `docs/adr/` if you introduced a new architectural trade-off.
   - Run `bash scripts/verify-docs.sh`.
