# Machine-Readable Contracts (`docs/contracts/`)

Exact structural contracts derived from PostgreSQL 17 / TimescaleDB migrations and `src/routes/api.rs`. Both engineers and AI coding agents should consult these files instead of hand-written prose tables.

## Files

| File | Source of Truth | Regeneration / Sync |
| :--- | :--- | :--- |
| [schema.sql](schema.sql) | `database/migrations/` (14 migrations on TimescaleDB PG 17) | Auto-dumped via `pg_dump --schema-only` |
| [openapi.yaml](openapi.yaml) | `src/routes/api.rs`, `src/http/envelope.rs`, `src/http/handlers/api/` | Updated in the same PR whenever `/api/v1/*` routes or envelopes change |

## Regenerating `schema.sql`

After adding or modifying any migration in `database/migrations/` and running `cargo run -- migrate`:

```bash
docker exec crypto_rust_postgres sh -c \
  'pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" --schema-only --no-owner --no-privileges --schema=public' \
  | sed '/^\\restrict /d; /^\\unrestrict /d' > docs/contracts/schema.sql
```

## Notes

- All authenticated `/api/v1/*` routes enforce **Session Cookie + CSRF** (`EncryptCookies`, `StartSession`, `PreventRequestForgery`, `Authenticate`) and return `401` when unauthenticated or `404` on cross-tenant resource access.
- Real-time streaming is served via `GET /ws` (`src/http/handlers/ws.rs`, `CandlePubSubHub`) rather than REST polling.
- Upstream Binance USD-M Futures OpenAPI 3.0.2 reference lives in [../vendors/binance-usdm-futures-openapi.yaml](../vendors/binance-usdm-futures-openapi.yaml).
