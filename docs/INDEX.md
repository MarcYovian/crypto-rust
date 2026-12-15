# Documentation Index

Central routing table for `crypto-rust` documentation. Organized by audience and Diataxis quadrant (**Explanation**, **Reference**, **How-to Guides**, and **Project Specs**) so both engineers and AI agents can locate exact context in one hop without scanning the entire codebase.

---

## Core Architecture & Domain Context (Start Here)

| Document | Quadrant | Read When... |
| :--- | :--- | :--- |
| [../README.md](../README.md) | Overview | Onboarding as a human engineer or checking quickstart commands |
| [../AGENTS.md](../AGENTS.md) | AI Entry | Starting an AI coding session (CLI commands, invariants, workspace rules) |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Explanation | Understanding C4 system topology, 3-layer exchange connectors, runtime workers, or `/ws` + Redis Pub/Sub flows |
| [GLOSSARY.md](GLOSSARY.md) | Reference | Resolving domain terms (Anti-FOMO, Algo orders, Vault v2, Circuit Breaker, 1000x aliases) to exact code/DB symbols |
| [../DESIGN.md](../DESIGN.md) | Reference | Styling UI components, Tailwind v4 Obsidian Nebula tokens, or `/chart` terminal ergonomics |

---

## Architecture Decision Records (`docs/adr/`)

Immutable records capturing **why** key architectural trade-offs were made and which alternatives were rejected.

| Document | Status | Read When... |
| :--- | :--- | :--- |
| [adr/README.md](adr/README.md) | Index | Scanning all ADRs before proposing a refactor or dependency change |
| [adr/0001-exchange-connector-laravel-rust.md](adr/0001-exchange-connector-laravel-rust.md) | Accepted | Understanding why `laravel-rust` + 3-layer exchange connector was chosen over Python/CCXT/pure Axum |
| [adr/0002-crypto-vault-v2-non-custodial.md](adr/0002-crypto-vault-v2-non-custodial.md) | Accepted | Touching credential encryption, PBKDF2/HKDF/AES-256-GCM parameters, or `can_withdraw = FALSE` gates |
| [adr/0003-axum-ws-hub-over-broadcast-channels.md](adr/0003-axum-ws-hub-over-broadcast-channels.md) | Accepted | Working on `/ws`, `CandlePubSubHub`, Redis Pub/Sub, or wondering why `src/routes/channels.rs` is unused |
| [adr/0004-timescaledb-caggs-and-single-flight-hydration.md](adr/0004-timescaledb-caggs-and-single-flight-hydration.md) | Accepted | Modifying `candles_1m`, continuous aggregates, or `/api/v1/candles` hydration locks |
| [adr/0005-single-writer-lifecycle-fsm-and-redis-locks.md](adr/0005-single-writer-lifecycle-fsm-and-redis-locks.md) | Accepted | Modifying trade approval, 50/30/20 autopilot transitions, or Redis distributed locks |
| [adr/0006-dual-pk-strategy-and-encrypted-queue-envelopes.md](adr/0006-dual-pk-strategy-and-encrypted-queue-envelopes.md) | Accepted | Adding new DB tables (`BIGINT` vs `UUID` PKs) or queued jobs handling sensitive payloads |
| [adr/0007-step-risk-sizing-daily-snapshot.md](adr/0007-step-risk-sizing-daily-snapshot.md) | Accepted | Working on `STEP` risk sizing (`risk_sizing_mode`, `risk_balance_step`) or daily 00:00 UTC equity snapshots |

---

## Machine-Readable Contracts (`docs/contracts/`)

Exact structural truth derived from database migrations and route handlers. Prefer these over prose summaries.

| Document | Quadrant | Read When... |
| :--- | :--- | :--- |
| [contracts/README.md](contracts/README.md) | Reference | Checking how contracts are maintained and verified against source |
| [contracts/schema.sql](contracts/schema.sql) | Reference | Inspecting exact PostgreSQL 17 / TimescaleDB tables, columns, CHECK constraints, views, and indexes |
| [contracts/openapi.yaml](contracts/openapi.yaml) | Reference | Inspecting `/api/v1/*` REST routes, auth requirements, rate limits, and response envelopes |
| [vendors/binance-usdm-futures-openapi.yaml](vendors/binance-usdm-futures-openapi.yaml) | Reference | Verifying upstream Binance USD-M Futures OpenAPI 3.0.2 request/response schemas |

---

## Operational & Developer Guides (`docs/guides/`)

Task-oriented recipes and runbooks.

| Document | Quadrant | Read When... |
| :--- | :--- | :--- |
| [guides/local-dev.md](guides/local-dev.md) | How-to | Setting up Docker dev vs native toolchain, env vars, seeding, and Playwright E2E |
| [guides/adding-a-feature.md](guides/adding-a-feature.md) | How-to | Implementing a new end-to-end vertical slice in `laravel-rust` + Inertia React |
| [guides/cutover-runbook.md](guides/cutover-runbook.md) | How-to | Executing M5 soak test, shadow run, production cutover, or emergency rollback |

---

## Product & Delivery Specifications (`docs/specs/`)

Historical and active product requirements, roadmap tracking, and risk governance (primarily Indonesian).

| Document | Quadrant | Read When... |
| :--- | :--- | :--- |
| [specs/PRD.md](specs/PRD.md) | Spec | Checking functional requirements (FR-01..FR-34), user stories, and NFR/SLA targets |
| [specs/WBS_AND_ROADMAP.md](specs/WBS_AND_ROADMAP.md) | Spec | Checking milestone status (M0-M5, M-Chart, M6+) and remaining cutover items |
| [specs/RISK_REGISTER.md](specs/RISK_REGISTER.md) | Spec | Checking security/trading risk mitigations and Go/No-Go checklist |
| [specs/DATA_AND_API_SPEC.md](specs/DATA_AND_API_SPEC.md) | Spec | Reading detailed Redis keyspace conventions, Telegram UX flows, and ERD design rationale |
| [specs/BATCH2_QA_AND_SECURITY_PLAN.md](specs/BATCH2_QA_AND_SECURITY_PLAN.md) | Archive | Reviewing completed Batch 2 AppSec hardening (`APPSEC-07`..`10`) and QA expansion history |
