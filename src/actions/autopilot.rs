use std::collections::HashMap;
use std::sync::Arc;

use laravel::db;
use laravel::model::update;
use laravel::numeric::Decimal as LaravelDecimal;
use laravel::str::Uuid;
use laravel::time::ToSpan;
use rust_decimal::Decimal;
use serde_json::json;

use crate::actions::execution::{
    self, build_connector_for_account, exit_order_side, parse_signal_side, position_side_for_trade,
    resolve_client_order_id, save_order_record, to_laravel_decimal, to_rust_decimal,
};
use crate::actions::{lifecycle, risk};
use crate::exchange::registry::ConnectorRegistry;
use crate::exchange::traits::ExchangeConnector;
use crate::exchange::types::{
    NormalizedStreamEvent, OrderCategory, OrderQuery, OrderStatus, OrderType, PlaceOrderRequest, PositionSide,
    WorkingType,
};
use crate::models::{ExchangeAccount, Instrument, Order, Trade};
use crate::services::binance_market_stream::TickerSnapshot;
use crate::services::redis_ns;
use crate::services::redis_risk;
use crate::services::signal_parser::SignalSide;

/// A mark price older than this is considered stale and skipped.
const MARK_PRICE_FRESHNESS_SECS: i64 = 30;

#[derive(Debug, Default)]
pub struct AutopilotSummary {
    pub mark_price_ticks: usize,
    pub entries_checked: usize,
    pub reconciled: usize,
    pub expired_approvals: usize,
    pub released_breakers: usize,
}

#[derive(Debug, db::FromRow)]
struct OpenTradeRow {
    id: Uuid,
    exchange_account_id: Uuid,
    ticker: String,
    exchange_order_id: Option<String>,
    exchange_algo_id: Option<String>,
    client_order_id: Option<String>,
}

#[derive(Debug, db::FromRow)]
struct ActiveTradeRow {
    id: Uuid,
    exchange_account_id: Uuid,
    instrument_id: i32,
    ticker: String,
    side: String,
    position_mode: String,
    remaining_qty: LaravelDecimal,
    current_stop_loss: LaravelDecimal,
}

async fn cached_connector(
    account_id: Uuid,
    cache: &mut HashMap<Uuid, Arc<dyn ExchangeConnector>>,
    registry: &ConnectorRegistry,
) -> Result<Arc<dyn ExchangeConnector>, execution::ExecutionError> {
    if let Some(connector) = cache.get(&account_id) {
        return Ok(Arc::clone(connector));
    }
    let account = ExchangeAccount::find_or_fail(account_id).await?;
    let connector = build_connector_for_account(&account, registry).await?;
    cache.insert(account_id, Arc::clone(&connector));
    Ok(connector)
}

async fn redis_mark_price(symbol: &str) -> Option<(Decimal, i64)> {
    let key = redis_ns::key(&format!("ticker:{symbol}"));
    let raw = laravel::redis::get(&key).await.ok().flatten()?;
    let snapshot: TickerSnapshot = serde_json::from_str(&raw).ok()?;
    let price = snapshot.mark_price.or(Some(snapshot.last_price))?;
    Some((price, snapshot.updated_at))
}

fn is_protective_order(order: &crate::exchange::types::UnifiedOrder) -> bool {
    matches!(
        order.status,
        OrderStatus::New | OrderStatus::PartiallyFilled | OrderStatus::Triggered
    ) && order.reduce_only
        && matches!(
            order.order_type,
            OrderType::Stop
                | OrderType::StopMarket
                | OrderType::TakeProfit
                | OrderType::TakeProfitMarket
                | OrderType::TrailingStopMarket
        )
}

fn position_qty_for_trade(
    position_mode: &str,
    side: SignalSide,
    positions: &[crate::exchange::types::PositionInfo],
) -> Decimal {
    let hedge = position_mode.eq_ignore_ascii_case("HEDGE");
    let wanted_side = match side {
        SignalSide::Long => PositionSide::Long,
        SignalSide::Short => PositionSide::Short,
    };

    positions
        .iter()
        .filter(|p| {
            if hedge {
                p.position_side == wanted_side
            } else {
                p.position_side == PositionSide::Both
            }
        })
        .map(|p| p.position_amt.abs())
        .sum()
}

/// Evaluates take-profit targets for every open trade using the mark prices
/// already published by `market:ingest`. Falls back to a forced close when the
/// mark price crosses the stop loss and no protective order is tracked.
pub async fn mark_price_scan(registry: &ConnectorRegistry) -> laravel::Result<usize> {
    let trades = db::query!(
        "SELECT t.id, t.exchange_account_id, t.instrument_id, i.ticker, t.side, t.position_mode,
                t.remaining_qty, t.current_stop_loss
         FROM trades t
         JOIN instruments i ON i.id = t.instrument_id
         WHERE t.status IN ('OPEN', 'PARTIALLY_CLOSED')"
    )
    .select_as::<ActiveTradeRow>()
    .await?;

    let mut prices: HashMap<String, Option<(Decimal, i64)>> = HashMap::new();
    let now_secs = laravel::now().timestamp().as_second();
    let mut ticks = 0;

    for row in trades {
        let symbol = row.ticker.to_ascii_uppercase();
        let entry = match prices.get(&symbol) {
            Some(entry) => *entry,
            None => {
                let fetched = redis_mark_price(&symbol).await;
                prices.insert(symbol.clone(), fetched);
                fetched
            }
        };

        let Some((mark_price, updated_at)) = entry else {
            continue;
        };
        if now_secs.saturating_sub(updated_at) > MARK_PRICE_FRESHNESS_SECS {
            continue;
        }

        match lifecycle::on_mark_price_tick(row.id, mark_price, registry).await {
            Ok(Some(_)) => ticks += 1,
            Ok(None) => {}
            Err(err) if is_benign_lifecycle_error(&err) => {}
            Err(err) => {
                tracing::warn!(trade_id = %row.id, error = %err, "Autopilot mark-price tick failed");
            }
        }

        let Ok(trade) = Trade::find_or_fail(row.id).await else {
            continue;
        };
        if !matches!(trade.status.as_str(), "OPEN" | "PARTIALLY_CLOSED") {
            continue;
        }

        let sl = match to_rust_decimal("current_stop_loss", &trade.current_stop_loss) {
            Ok(value) => value,
            Err(_) => continue,
        };
        if sl <= Decimal::ZERO {
            continue;
        }
        let side = match parse_signal_side(&trade.side) {
            Ok(side) => side,
            Err(_) => continue,
        };
        let crossed = match side {
            SignalSide::Long => mark_price <= sl,
            SignalSide::Short => mark_price >= sl,
        };
        if !crossed {
            continue;
        }

        let active_protective = Order::query()
            .filter(
                Order::trade_id.eq(trade.id)
                    & (Order::status.eq("NEW") | Order::status.eq("PARTIALLY_FILLED"))
                    & (Order::purpose.eq("SL") | Order::purpose.eq("BEP_SL") | Order::purpose.eq("TRAILING_SL")),
            )
            .exists()
            .await?;
        if active_protective {
            continue;
        }

        match lifecycle::force_close_trade(trade.id, registry, "STOP_LOSS_FALLBACK").await {
            Ok(_) => ticks += 1,
            Err(err) if is_benign_lifecycle_error(&err) => {}
            Err(err) => {
                tracing::warn!(trade_id = %trade.id, error = %err, "Autopilot stop-loss fallback failed");
            }
        }
    }

    Ok(ticks)
}

fn is_benign_lifecycle_error(err: &lifecycle::LifecycleError) -> bool {
    matches!(
        err,
        lifecycle::LifecycleError::LockBusy | lifecycle::LifecycleError::InvalidTradeState { .. }
    )
}

/// Polls entry orders that have not yet produced a user-stream event, so
/// entries are not missed while the WebSocket is reconnecting.
pub async fn poll_waiting_entries(registry: &ConnectorRegistry) -> laravel::Result<usize> {
    let rows = db::query!(
        "SELECT t.id, t.exchange_account_id, i.ticker,
                o.exchange_order_id, o.exchange_algo_id, o.client_order_id
         FROM trades t
         JOIN instruments i ON i.id = t.instrument_id
         JOIN orders o ON o.trade_id = t.id
         WHERE t.status = 'WAITING_ENTRY'
           AND o.purpose = 'ENTRY'
           AND o.status IN ('NEW', 'PARTIALLY_FILLED')"
    )
    .select_as::<OpenTradeRow>()
    .await?;

    let mut connectors: HashMap<Uuid, Arc<dyn ExchangeConnector>> = HashMap::new();
    let mut checked = 0;

    for row in rows {
        let Some(client_order_id) = row.client_order_id.clone() else {
            continue;
        };
        let connector = match cached_connector(row.exchange_account_id, &mut connectors, registry).await {
            Ok(connector) => connector,
            Err(err) => {
                tracing::warn!(trade_id = %row.id, error = %err, "Autopilot could not build connector");
                continue;
            }
        };

        let query = OrderQuery {
            symbol: row.ticker.clone(),
            category: Some(OrderCategory::Regular),
            exchange_order_id: row.exchange_order_id.as_deref().and_then(|s| s.parse::<u64>().ok()),
            exchange_algo_id: row.exchange_algo_id.as_deref().and_then(|s| s.parse::<u64>().ok()),
            client_order_id: Some(client_order_id),
        };

        let order = match connector.get_order(query).await {
            Ok(order) => order,
            Err(crate::exchange::errors::ExchangeError::OrderNotFound) => continue,
            Err(err) => {
                tracing::warn!(trade_id = %row.id, error = %err, "Autopilot entry poll failed");
                continue;
            }
        };

        let event_time_ms = order
            .update_time_ms
            .unwrap_or_else(|| laravel::now().timestamp().as_millisecond());
        let event = NormalizedStreamEvent::OrderUpdate {
            category: order.category,
            order,
            realized_pnl: None,
            commission: None,
            commission_asset: None,
            trade_id: None,
            event_time_ms,
        };

        match lifecycle::handle_stream_event_for_account(Some(row.exchange_account_id), event, registry).await {
            Ok(_) => checked += 1,
            Err(err) if is_benign_lifecycle_error(&err) => {}
            Err(err) => {
                tracing::warn!(trade_id = %row.id, error = %err, "Autopilot entry poll event failed");
            }
        }
    }

    Ok(checked)
}

/// Reconciles local order state against the exchange: detects externally closed
/// positions, re-places missing protective stops, and flattens when price has
/// already crossed the stop loss.
///
/// Fails safe: if the exchange cannot be queried, the trade is skipped and no
/// local order is marked `CANCELED`.
pub async fn reconcile_active_trades(registry: &ConnectorRegistry) -> laravel::Result<usize> {
    let trades = db::query!(
        "SELECT t.id, t.exchange_account_id, t.instrument_id, i.ticker, t.side,
                t.position_mode, t.remaining_qty, t.current_stop_loss
         FROM trades t
         JOIN instruments i ON i.id = t.instrument_id
         WHERE t.status IN ('OPEN', 'PARTIALLY_CLOSED')"
    )
    .select_as::<ActiveTradeRow>()
    .await?;

    let mut connectors: HashMap<Uuid, Arc<dyn ExchangeConnector>> = HashMap::new();
    let mut reconciled = 0;

    for row in trades {
        let connector = match cached_connector(row.exchange_account_id, &mut connectors, registry).await {
            Ok(connector) => connector,
            Err(err) => {
                tracing::warn!(trade_id = %row.id, error = %err, "Reconcile could not build connector");
                continue;
            }
        };

        let open_orders = match connector.get_open_orders(Some(&row.ticker)).await {
            Ok(orders) => orders,
            Err(err) => {
                tracing::warn!(
                    trade_id = %row.id,
                    symbol = %row.ticker,
                    error = %err,
                    "Reconcile skipped: could not fetch open orders"
                );
                continue;
            }
        };

        let side = match parse_signal_side(&row.side) {
            Ok(side) => side,
            Err(_) => continue,
        };

        if let Ok(positions) = connector.get_positions(Some(&row.ticker)).await {
            let remaining = to_rust_decimal("remaining_qty", &row.remaining_qty).unwrap_or(Decimal::ZERO);
            let exchange_qty = position_qty_for_trade(&row.position_mode, side, &positions);
            if remaining > Decimal::ZERO && exchange_qty <= Decimal::ZERO {
                match lifecycle::mark_trade_closed_externally(row.id, registry).await {
                    Ok(_) => reconciled += 1,
                    Err(err) if is_benign_lifecycle_error(&err) => {}
                    Err(err) => {
                        tracing::warn!(trade_id = %row.id, error = %err, "Reconcile external close failed");
                    }
                }
                continue;
            }
        } else {
            tracing::warn!(trade_id = %row.id, symbol = %row.ticker, "Reconcile skipping position check");
        }

        let has_protective = open_orders.iter().any(is_protective_order);
        if has_protective {
            continue;
        }

        let remaining = to_rust_decimal("remaining_qty", &row.remaining_qty).unwrap_or(Decimal::ZERO);
        if remaining <= Decimal::ZERO {
            continue;
        }

        let stop_price = to_rust_decimal("current_stop_loss", &row.current_stop_loss).unwrap_or(Decimal::ZERO);

        let mark_price = match redis_mark_price(&row.ticker).await {
            Some((price, _)) => Some(price),
            None => connector.get_mark_price(&row.ticker).await.ok().map(|q| q.mark_price),
        };

        let crossed = match (mark_price, side) {
            (Some(price), SignalSide::Long) => stop_price > Decimal::ZERO && price <= stop_price,
            (Some(price), SignalSide::Short) => stop_price > Decimal::ZERO && price >= stop_price,
            _ => false,
        };

        if crossed {
            match lifecycle::force_close_trade(row.id, registry, "STOP_LOSS_RECONCILE").await {
                Ok(_) => reconciled += 1,
                Err(err) if is_benign_lifecycle_error(&err) => {}
                Err(err) => {
                    tracing::warn!(trade_id = %row.id, error = %err, "Reconcile stop-loss flatten failed");
                }
            }
            continue;
        }

        let trade = match Trade::find_or_fail(row.id).await {
            Ok(trade) => trade,
            Err(_) => continue,
        };
        let instrument = match Instrument::find_or_fail(row.instrument_id).await {
            Ok(instrument) => instrument,
            Err(_) => continue,
        };

        match replace_protective_stop(&trade, &instrument, connector.as_ref(), side, remaining, stop_price).await {
            Ok(()) => reconciled += 1,
            Err(err) => {
                tracing::warn!(trade_id = %row.id, error = %err, "Reconcile stop re-placement failed; flattening");
                if lifecycle::force_close_trade(row.id, registry, "PROTECTIVE_SL_FAILED")
                    .await
                    .is_ok()
                {
                    reconciled += 1;
                }
            }
        }
    }

    Ok(reconciled)
}

async fn replace_protective_stop(
    trade: &Trade,
    instrument: &Instrument,
    connector: &dyn ExchangeConnector,
    side: SignalSide,
    remaining: Decimal,
    stop_price: Decimal,
) -> Result<(), execution::ExecutionError> {
    let position_side = position_side_for_trade(&trade.position_mode, side);
    let client_order_id = resolve_client_order_id(trade.id, "SL_AUTO").await?;

    let request = PlaceOrderRequest {
        symbol: instrument.ticker.clone(),
        side: exit_order_side(side),
        position_side: Some(position_side),
        order_type: OrderType::StopMarket,
        time_in_force: None,
        quantity: Some(remaining),
        price: None,
        trigger_price: Some(stop_price),
        activate_price: None,
        callback_rate: None,
        working_type: Some(WorkingType::MarkPrice),
        reduce_only: true,
        close_position: false,
        price_protect: false,
        client_order_id: Some(client_order_id),
        reference_price: None,
    };

    let unified = connector.place_order(request).await?;
    save_order_record(trade, &unified, "SL", None, None, remaining, None).await?;

    risk::record_audit_event(
        trade.user_id,
        Some(trade.exchange_account_id),
        Some(trade.id),
        "PROTECTIVE_SL_RESTORED",
        json!({
            "trade_id": trade.id,
            "symbol": instrument.ticker,
            "stop_price": stop_price.to_string(),
            "quantity": remaining.to_string(),
        }),
    )
    .await?;

    Ok(())
}

/// Expires approvals that were never confirmed within their TTL.
pub async fn expire_pending_approvals() -> laravel::Result<usize> {
    let now_ts = laravel::now().timestamp();
    let rows = db::query!(
        "SELECT id FROM trades
         WHERE status = 'PENDING_APPROVAL' AND approval_expires_at <= {now_ts}"
    )
    .select_as::<TradeIdRow>()
    .await?;

    let mut expired = 0;
    for row in rows {
        if !redis_risk::claim_autopilot_trigger(row.id, "APPROVAL_EXPIRED", 60).await? {
            continue;
        }

        let mut trade = match Trade::find_or_fail(row.id).await {
            Ok(trade) => trade,
            Err(_) => continue,
        };
        if trade.status != "PENDING_APPROVAL" {
            continue;
        }

        let zero_db = to_laravel_decimal(Decimal::ZERO)?;
        update!(trade {
            status: "EXPIRED",
            exit_reason: Some("APPROVAL_EXPIRED"),
            remaining_qty: zero_db,
            closed_at: Some(laravel::now().timestamp()),
        })
        .await?;

        risk::record_audit_event(
            trade.user_id,
            Some(trade.exchange_account_id),
            Some(trade.id),
            "APPROVAL_EXPIRED",
            json!({ "trade_id": trade.id }),
        )
        .await?;

        expired += 1;
    }

    Ok(expired)
}

#[derive(Debug, db::FromRow)]
struct TradeIdRow {
    id: Uuid,
}

const LEGACY_AUTOPILOT_HEARTBEAT_KEY: &str = "worker:heartbeat";

/// Records that the autopilot loop is alive, for health checks.
pub async fn write_heartbeat(name: &str) -> laravel::Result<()> {
    let key = redis_ns::key(&format!("worker:heartbeat:{name}"));
    let payload = json!({
        "worker": name,
        "timestamp": laravel::now().timestamp().as_second(),
    })
    .to_string();

    if name == "autopilot" {
        const HEARTBEAT_TTL_SECS: u64 = 120;
        let legacy_key = redis_ns::key(LEGACY_AUTOPILOT_HEARTBEAT_KEY);
        let () = laravel::redis::default_connection()?
            .pipeline(|pipe| {
                pipe.set_ex(&key, &payload, HEARTBEAT_TTL_SECS).ignore();
                pipe.set_ex(&legacy_key, &payload, HEARTBEAT_TTL_SECS).ignore();
            })
            .await?;
        return Ok(());
    }

    laravel::redis::set_ex(&key, payload, 2.minutes()).await
}

/// Clears the stored autopilot heartbeat when the daemon stops.
pub async fn clear_heartbeat(name: &str) -> laravel::Result<()> {
    let key = redis_ns::key(&format!("worker:heartbeat:{name}"));
    if name == "autopilot" {
        let legacy_key = redis_ns::key(LEGACY_AUTOPILOT_HEARTBEAT_KEY);
        let _ = laravel::redis::del(&[key.as_str(), legacy_key.as_str()]).await;
    } else {
        let _ = laravel::redis::del(key).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_qty_matches_one_way_and_hedge_modes() {
        use crate::exchange::types::PositionInfo;

        let positions = vec![
            PositionInfo {
                symbol: "BTCUSDT".to_owned(),
                position_side: PositionSide::Long,
                position_amt: Decimal::new(2, 1),
                entry_price: Decimal::new(64_000, 0),
                break_even_price: Decimal::ZERO,
                mark_price: Decimal::new(64_000, 0),
                unrealized_pnl: Decimal::ZERO,
                liquidation_price: Decimal::ZERO,
                isolated_margin: Decimal::ZERO,
                notional: Decimal::ZERO,
                margin_asset: "USDT".to_owned(),
                initial_margin: Decimal::ZERO,
                maint_margin: Decimal::ZERO,
                update_time_ms: 0,
            },
            PositionInfo {
                symbol: "BTCUSDT".to_owned(),
                position_side: PositionSide::Short,
                position_amt: Decimal::new(-5, 1),
                entry_price: Decimal::new(64_000, 0),
                break_even_price: Decimal::ZERO,
                mark_price: Decimal::new(64_000, 0),
                unrealized_pnl: Decimal::ZERO,
                liquidation_price: Decimal::ZERO,
                isolated_margin: Decimal::ZERO,
                notional: Decimal::ZERO,
                margin_asset: "USDT".to_owned(),
                initial_margin: Decimal::ZERO,
                maint_margin: Decimal::ZERO,
                update_time_ms: 0,
            },
        ];

        assert_eq!(
            position_qty_for_trade("HEDGE", SignalSide::Long, &positions),
            Decimal::new(2, 1)
        );
        assert_eq!(
            position_qty_for_trade("HEDGE", SignalSide::Short, &positions),
            Decimal::new(5, 1)
        );
        assert_eq!(
            position_qty_for_trade("ONE_WAY", SignalSide::Long, &positions),
            Decimal::ZERO
        );
    }
}
