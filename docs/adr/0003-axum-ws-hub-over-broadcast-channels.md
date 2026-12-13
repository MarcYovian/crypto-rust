# ADR-0003: Unified Axum `/ws` `CandlePubSubHub` over Framework Broadcast Channels

- **Status:** Accepted
- **Date:** 2026-12-05
- **Deciders:** Core Engineering

## Context

`crypto-rust` requires high-frequency, low-latency WebSocket fan-out for two workloads:
1. Public market streams (`candle:{SYMBOL}:{tf}`, `ticker:{SYMBOL}`) powering the `/chart` terminal across 10 timeframes.
2. Private user-scoped real-time notifications (`alert:user:{uid}`, `trade:user:{uid}`, `risk:user:{uid}`) powering live toasts, `/dashboard`, `/trades`, and `/risk`.

The starter `laravel-rust` template includes `src/routes/channels.rs` for Reverb-style broadcasting, which expects an external Reverb server protocol and adds protocol overhead for high-frequency kline ticks.

## Decision

Implement a native, unified Axum WebSocket endpoint at `GET /ws` (`src/http/handlers/ws.rs`) backed by `CandlePubSubHub` and Redis Pub/Sub (`src/services/ws_publisher.rs`), leaving `src/routes/channels.rs` as an unused starter stub:

1. **Authentication & Origin Guard:** `GET /ws` runs behind session `Authenticate` middleware and validates the `Origin` header against `APP_URL` / loopback origins.
2. **Automatic Private Channel Binding:** On connection, the server automatically subscribes the socket to `alert:user:{uid}`, `trade:user:{uid}`, and `risk:user:{uid}` for the authenticated `user_id`.
3. **Strict Client Subscription Boundaries:** Client `subscribe` frames are restricted to public market channels (`candle:*`, `ticker:*`), capped at `MAX_SUBSCRIPTIONS = 64` per socket. Any attempt to subscribe to `*:user:*` channels is rejected immediately.

## Consequences

- **Positive:** Eliminates a separate Reverb runtime container; delivers sub-millisecond Redis-to-browser tick fan-out; enforces strict tenant isolation verified by `tests/ws_live.rs`.
- **Negative:** Engineers familiar with Laravel Echo / Reverb may look at `src/routes/channels.rs` first unless explicitly guided by `AGENTS.md` and `docs/ARCHITECTURE.md`.
