# ADR-0005: Single-Writer Lifecycle FSM & Distributed Redis Locks

- **Status:** Accepted
- **Date:** 2026-12-07
- **Deciders:** Core Engineering & Risk Governance

## Context

In `crypto-rust`, trade state can be triggered concurrently from multiple sources: a user double-clicking Approve on Web/Telegram, `autopilot:run` user-data stream events (`ORDER_TRADE_UPDATE`, `ALGO_UPDATE`), periodic `reconcile_loop`, or manual `emergency-close`. Without strict serialization and idempotency, concurrent writers can open duplicate leveraged positions or leave an open entry without a stop loss.

## Decision

1. **Redis Distributed Locks (`src/services/redis_lock.rs`):** Every state-mutating trade or circuit-breaker operation must acquire an exclusive `SET NX EX` lock with atomic Lua-verified release (`lock:trade:approval:{user}:{trade}`, `lock:trade:lifecycle:{trade}`, `lock:risk:reset:{account}`), plus trigger dedup keys (`autopilot:trigger:{trade}:{key}`).
2. **Deterministic `client_order_id`:** Every outgoing exchange order carries a deterministic `client_order_id` backed by a `UNIQUE` index on `orders.client_order_id`, preventing duplicate exchange placements on network retries.
3. **Fail-Closed Protective Stop (`SL_PLACEMENT_FLATTEN`):** Immediately after an entry fills, `src/actions/execution.rs` places the conditional Algo SL. If SL placement fails, the engine immediately issues an emergency market flatten (`reduceOnly = true`) and marks `exit_reason = 'SL_PLACEMENT_FLATTEN'`.
4. **Canonical 12-State FSM (`trades.status`):** Enforce valid states and exit reasons via PostgreSQL `CHECK` constraints (`PENDING_APPROVAL`, `EXPIRED`, `REJECTED`, `ABORTED_FOMO`, `APPROVED`, `EXECUTING`, `WAITING_ENTRY`, `OPEN`, `PARTIALLY_CLOSED`, `SL_HIT`, `CLOSED`, `FAILED`) while tracking per-target TP1/TP2/TP3 state in `trade_targets`.

## Consequences

- **Positive:** Eliminates double-execution race conditions (verified by concurrent `tokio::join!` tests in `tests/m3_qa_suite.rs`); guarantees no naked position survives an SL placement outage.
- **Negative:** Redis availability is mandatory for trade approvals and lifecycle mutations (fail-closed behavior by design).
