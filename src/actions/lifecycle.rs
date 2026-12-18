use std::str::FromStr;

use laravel::db;
use laravel::model::update;
use laravel::numeric::Decimal as LaravelDecimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use rust_decimal::Decimal;
use serde_json::json;

use crate::actions::execution::{
    self, ExecutionError, TAKER_FEE_RATE, build_connector_for_account, compute_gross_pnl, exit_order_side,
    map_order_status_for_db, parse_signal_side, position_side_for_trade, recompute_trade_financials,
    record_order_fill_if_absent, resolve_client_order_id, save_order_record, to_laravel_decimal, to_rust_decimal,
};
use crate::actions::risk::{self, RiskActionError};
use crate::exchange::connectors::binance::validator::BinanceValidator;
use crate::exchange::errors::ExchangeError;
use crate::exchange::registry::ConnectorRegistry;
use crate::exchange::traits::ExchangeConnector;
use crate::exchange::types::{
    NormalizedStreamEvent, OrderCategory, OrderQuery, OrderStatus, OrderType, PlaceOrderRequest, PositionSide,
    WorkingType,
};
use crate::models::{
    DailyRiskLedger, ExchangeAccount, Instrument, Order, OrderFill, Trade, TradePolicy, TradeTarget, User,
    UserTradingProfile,
};
use crate::services::position_sizer;
use crate::services::redis_risk;
use crate::services::signal_parser::SignalSide;

const LIFECYCLE_LOCK_TTL_SECS: u64 = 30;
const BEP_FEE_BUFFER_BPS: Decimal = Decimal::from_parts(8, 0, 0, false, 4); // 0.0008 (0.08% round-trip taker buffer)

#[derive(Debug, thiserror::Error)]
pub enum LifecycleError {
    #[error("Trade lifecycle lock is currently busy.")]
    LockBusy,

    #[error("Invalid trade state: expected {expected}, got {actual}.")]
    InvalidTradeState { expected: String, actual: String },

    #[error("Trade target {target_index} not found for trade {trade_id}.")]
    TargetNotFound { trade_id: Uuid, target_index: i16 },

    #[error("Bracket order deployment failed: {0}")]
    BracketDeploymentFailed(String),

    #[error(transparent)]
    Execution(#[from] ExecutionError),

    #[error(transparent)]
    Exchange(#[from] ExchangeError),

    #[error(transparent)]
    Risk(#[from] RiskActionError),

    #[error("{0}")]
    Laravel(laravel::Error),
}

impl From<laravel::Error> for LifecycleError {
    fn from(err: laravel::Error) -> Self {
        Self::Laravel(err)
    }
}

#[derive(Debug, db::FromRow)]
struct TradeIdRow {
    id: Uuid,
}

impl From<laravel::validation::InvalidInput> for LifecycleError {
    fn from(err: laravel::validation::InvalidInput) -> Self {
        Self::Laravel(err.into())
    }
}

pub(crate) fn calculate_bep_price(
    side: SignalSide,
    entry_price: Decimal,
    tick_size: Decimal,
) -> Result<Decimal, LifecycleError> {
    let raw = match side {
        SignalSide::Long => entry_price * (Decimal::ONE + BEP_FEE_BUFFER_BPS),
        SignalSide::Short => entry_price * (Decimal::ONE - BEP_FEE_BUFFER_BPS),
    };
    Ok(BinanceValidator::round_to_tick(raw, tick_size)?)
}

fn emit_trade_ws_update(trade: &Trade) {
    crate::services::ws_publisher::publish_trade_update(
        trade.user_id,
        json!({
            "trade_id": trade.id,
            "exchange_account_id": trade.exchange_account_id,
            "status": trade.status,
            "exit_reason": trade.exit_reason,
            "current_stop_loss": trade.current_stop_loss,
            "remaining_qty": trade.remaining_qty,
            "realized_pnl": trade.realized_pnl,
        }),
    );
}

fn is_terminal_trade_status(status: &str) -> bool {
    matches!(
        status,
        "CLOSED" | "SL_HIT" | "FAILED" | "EXPIRED" | "REJECTED" | "ABORTED_FOMO"
    )
}

async fn with_lifecycle_lock<F, Fut, T>(trade_id: Uuid, op: F) -> Result<T, LifecycleError>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<T, LifecycleError>>,
{
    let lock_key = redis_risk::trade_lifecycle_lock_key(trade_id);
    let Some(lock_token) = redis_risk::acquire_lock(&lock_key, LIFECYCLE_LOCK_TTL_SECS).await? else {
        return Err(LifecycleError::LockBusy);
    };

    let result = op().await;

    if let Err(err) = redis_risk::release_lock(&lock_key, &lock_token).await {
        tracing::warn!(
            trade_id = %trade_id,
            error = %err,
            "Failed releasing trade lifecycle lock"
        );
    }

    result
}

async fn cancel_order_on_exchange_and_db(
    connector: &dyn ExchangeConnector,
    symbol: &str,
    order: &mut Order,
) -> Result<(), LifecycleError> {
    let query = OrderQuery {
        symbol: symbol.to_owned(),
        category: OrderCategory::from_str(&order.order_category).ok(),
        exchange_order_id: order.exchange_order_id.as_deref().and_then(|s| s.parse::<u64>().ok()),
        exchange_algo_id: order.exchange_algo_id.as_deref().and_then(|s| s.parse::<u64>().ok()),
        client_order_id: Some(order.client_order_id.clone()),
    };

    match connector.cancel_order(query).await {
        Ok(_) | Err(ExchangeError::OrderNotFound) => {}
        Err(err) => {
            tracing::warn!(
                order_id = %order.id,
                client_order_id = %order.client_order_id,
                error = %err,
                "Failed canceling order on exchange, marking CANCELED in DB"
            );
        }
    }

    update!(order { status: "CANCELED" }).await?;
    Ok(())
}

async fn cancel_all_open_orders_for_trade(
    connector: &dyn ExchangeConnector,
    symbol: &str,
    trade: &Trade,
) -> Result<(), LifecycleError> {
    let open_orders = Order::query()
        .filter(Order::trade_id.eq(trade.id) & (Order::status.eq("NEW") | Order::status.eq("PARTIALLY_FILLED")))
        .get()
        .await?;

    for mut order in open_orders {
        cancel_order_on_exchange_and_db(connector, symbol, &mut order).await?;
    }

    let sibling_active = Trade::query()
        .filter(
            Trade::exchange_account_id.eq(trade.exchange_account_id)
                & Trade::instrument_id.eq(trade.instrument_id)
                & Trade::id.ne(trade.id)
                & (Trade::status.eq("EXECUTING")
                    | Trade::status.eq("WAITING_ENTRY")
                    | Trade::status.eq("OPEN")
                    | Trade::status.eq("PARTIALLY_CLOSED")),
        )
        .count()
        .await?;

    if sibling_active == 0
        && let Err(err) = connector.cancel_all_open_orders(symbol).await
    {
        tracing::warn!(
            trade_id = %trade.id,
            symbol = %symbol,
            error = %err,
            "Failed calling cancel_all_open_orders on exchange"
        );
    }

    Ok(())
}

async fn cancel_pending_targets(trade_id: Uuid) -> Result<(), LifecycleError> {
    let targets = TradeTarget::query()
        .filter(TradeTarget::trade_id.eq(trade_id))
        .get()
        .await?;

    for mut target in targets {
        if !matches!(target.status.as_str(), "HIT" | "CANCELED") {
            update!(target { status: "CANCELED" }).await?;
        }
    }

    Ok(())
}

async fn record_loss_if_negative(
    trade: &Trade,
    net_pnl: Decimal,
    connector: &dyn ExchangeConnector,
) -> Result<(), LifecycleError> {
    if net_pnl >= Decimal::ZERO {
        return Ok(());
    }

    let loss_abs = net_pnl.abs();
    let daily_loss_limit_pct = UserTradingProfile::find(trade.user_id)
        .await?
        .map(|p| p.daily_loss_limit_pct)
        .unwrap_or_else(|| {
            "5.00"
                .parse::<LaravelDecimal>()
                .expect("valid fallback daily_loss_limit_pct")
        });

    let today = laravel::now().date();
    let starting_equity = match DailyRiskLedger::query()
        .filter(
            DailyRiskLedger::exchange_account_id.eq(trade.exchange_account_id) & DailyRiskLedger::trade_date.eq(today),
        )
        .first()
        .await?
    {
        Some(ledger) if ledger.starting_equity > LaravelDecimal::from(0) => ledger.starting_equity,
        _ => match connector.get_account_snapshot().await {
            Ok(snap) => to_laravel_decimal(snap.total_margin_balance)?,
            Err(err) => {
                tracing::warn!(
                    trade_id = %trade.id,
                    error = %err,
                    "Failed fetching account snapshot for starting_equity; falling back to trade risk snapshot"
                );
                let risk_amt = to_rust_decimal("risk_amount_usdt", &trade.risk_amount_usdt)?;
                let risk_pct = to_rust_decimal("risk_pct_snapshot", &trade.risk_pct_snapshot)?;
                let fallback = if risk_pct > Decimal::ZERO && risk_amt > Decimal::ZERO {
                    risk_amt * Decimal::ONE_HUNDRED / risk_pct
                } else {
                    Decimal::ZERO
                };
                to_laravel_decimal(fallback)?
            }
        },
    };

    risk::record_realized_loss(
        trade.user_id,
        trade.exchange_account_id,
        to_laravel_decimal(loss_abs)?,
        starting_equity,
        daily_loss_limit_pct,
    )
    .await?;

    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn emergency_flatten_on_sl_failure(
    trade: &mut Trade,
    symbol: &str,
    connector: &dyn ExchangeConnector,
    side: SignalSide,
    position_side: PositionSide,
    remaining_qty: Decimal,
    entry_price: Decimal,
    reference_price: Decimal,
    err_msg: String,
) -> Result<Trade, LifecycleError> {
    let now_ts = laravel::now().timestamp();
    let exit_side = exit_order_side(side);

    let mut flatten_error: Option<String> = None;
    if remaining_qty > Decimal::ZERO {
        let mut flatten_req = PlaceOrderRequest::market(symbol, exit_side, remaining_qty);
        flatten_req.position_side = Some(position_side);
        flatten_req.reduce_only = true;
        flatten_req.client_order_id = Some(resolve_client_order_id(trade.id, "FLATTEN").await?);
        flatten_req.reference_price = Some(reference_price);

        match connector.place_order(flatten_req).await {
            Ok(flatten_unified) => {
                let flatten_order = save_order_record(
                    trade,
                    &flatten_unified,
                    "EMERGENCY_FLATTEN",
                    None,
                    None,
                    remaining_qty,
                    Some(now_ts),
                )
                .await?;

                if flatten_unified.executed_quantity > Decimal::ZERO {
                    let fill_price = flatten_unified.avg_price.unwrap_or(reference_price);
                    let fill_qty = flatten_unified.executed_quantity;
                    let commission = fill_price * fill_qty * TAKER_FEE_RATE;
                    let gross_pnl = compute_gross_pnl(side, entry_price, fill_price, fill_qty);

                    record_order_fill_if_absent(
                        &flatten_order,
                        &format!("flatten-{}", flatten_order.id),
                        fill_price,
                        fill_qty,
                        commission,
                        "USDT",
                        gross_pnl,
                        false,
                        now_ts,
                    )
                    .await?;
                }
            }
            Err(flatten_err) => {
                tracing::error!(
                    trade_id = %trade.id,
                    symbol = %symbol,
                    sl_error = %err_msg,
                    flatten_error = %flatten_err,
                    "Emergency flatten failed after SL placement failure"
                );
                flatten_error = Some(flatten_err.to_string());
            }
        }
    }

    cancel_all_open_orders_for_trade(connector, symbol, trade).await?;
    cancel_pending_targets(trade.id).await?;

    let net_pnl = recompute_trade_financials(trade).await?;
    let zero_db = to_laravel_decimal(Decimal::ZERO)?;

    update!(trade {
        status: "FAILED",
        exit_reason: Some("SL_PLACEMENT_FLATTEN"),
        remaining_qty: zero_db,
        closed_at: Some(now_ts),
    })
    .await?;

    risk::record_audit_event(
        trade.user_id,
        Some(trade.exchange_account_id),
        Some(trade.id),
        "SL_PLACEMENT_FLATTEN",
        json!({
            "trade_id": trade.id,
            "symbol": symbol,
            "sl_error": err_msg,
            "flatten_error": flatten_error,
        }),
    )
    .await?;

    record_loss_if_negative(trade, net_pnl, connector).await?;
    emit_trade_ws_update(trade);

    let detail = match flatten_error {
        Some(fe) => format!("Protective SL replacement failed ({err_msg}); emergency flatten also failed ({fe})"),
        None => format!("Protective SL replacement failed ({err_msg}); emergency flatten executed"),
    };
    Err(LifecycleError::BracketDeploymentFailed(detail))
}

pub async fn process_tp_hit(
    trade_id: Uuid,
    target_index: i16,
    registry: &ConnectorRegistry,
) -> Result<Trade, LifecycleError> {
    let result = with_lifecycle_lock(trade_id, || process_tp_hit_inner(trade_id, target_index, registry)).await;
    if let Ok(ref trade) = result {
        emit_trade_ws_update(trade);
        if let Err(err) = crate::actions::telegram_bot::notify_trade_update(trade.id).await {
            tracing::warn!(trade_id = %trade_id, error = %err, "Failed sending Telegram TP notification");
        }
    }
    result
}

async fn process_tp_hit_inner(
    trade_id: Uuid,
    target_index: i16,
    registry: &ConnectorRegistry,
) -> Result<Trade, LifecycleError> {
    let mut trade = Trade::find_or_fail(trade_id).await?;
    if !matches!(trade.status.as_str(), "OPEN" | "PARTIALLY_CLOSED") {
        return Err(LifecycleError::InvalidTradeState {
            expected: "OPEN or PARTIALLY_CLOSED".to_owned(),
            actual: trade.status.clone(),
        });
    }

    let mut targets = TradeTarget::query()
        .filter(TradeTarget::trade_id.eq(trade.id))
        .order_by(TradeTarget::target_index.asc())
        .get()
        .await?;

    let Some(target_pos) = targets.iter().position(|t| t.target_index == target_index) else {
        return Err(LifecycleError::TargetNotFound { trade_id, target_index });
    };

    if targets[target_pos].status == "HIT" {
        return Ok(trade);
    }

    if !redis_risk::claim_autopilot_trigger(trade_id, &format!("TP_{target_index}"), 10).await? {
        return Ok(trade);
    }

    let instrument = Instrument::find_or_fail(trade.instrument_id).await?;
    let account = ExchangeAccount::find_or_fail(trade.exchange_account_id).await?;
    let connector = build_connector_for_account(&account, registry).await?;
    let side = parse_signal_side(&trade.side)?;
    let position_side = position_side_for_trade(&trade.position_mode, side);
    let exit_side = exit_order_side(side);

    let rules = position_sizer::fetch_symbol_rules_cached(
        connector.provider(),
        &instrument.ticker,
        connector.as_ref(),
        Some(&instrument),
    )
    .await
    .map_err(ExecutionError::from)?;

    let remaining_qty = to_rust_decimal("remaining_qty", &trade.remaining_qty)?;
    let entry_price = match trade.executed_entry.as_ref() {
        Some(ep) => to_rust_decimal("executed_entry", ep)?,
        None => to_rust_decimal("planned_entry", &trade.planned_entry)?,
    };

    let is_final = target_pos + 1 == targets.len();
    let target_price = to_rust_decimal("target_price", &targets[target_pos].target_price)?;
    let planned_qty = to_rust_decimal("planned_qty", &targets[target_pos].planned_qty)?;
    let qty_to_close = if is_final {
        remaining_qty
    } else if planned_qty > Decimal::ZERO {
        planned_qty.min(remaining_qty)
    } else {
        let alloc = to_rust_decimal("allocation_pct", &targets[target_pos].allocation_pct)?;
        position_sizer::floor_to_step(remaining_qty * alloc / Decimal::ONE_HUNDRED, rules.step_size)
            .map_err(ExecutionError::from)?
            .min(remaining_qty)
    };

    if qty_to_close <= Decimal::ZERO {
        return Err(LifecycleError::InvalidTradeState {
            expected: "remaining_qty > 0".to_owned(),
            actual: remaining_qty.to_string(),
        });
    }

    let now_ts = laravel::now().timestamp();
    let tp_cid = resolve_client_order_id(trade.id, &format!("TP{target_index}")).await?;
    let mut tp_req = PlaceOrderRequest::market(&instrument.ticker, exit_side, qty_to_close);
    tp_req.position_side = Some(position_side);
    tp_req.reduce_only = true;
    tp_req.client_order_id = Some(tp_cid);
    tp_req.reference_price = Some(target_price);

    let tp_unified = connector.place_order(tp_req).await?;
    let target_id = targets[target_pos].id;
    let tp_order = save_order_record(
        &trade,
        &tp_unified,
        "TP_EXIT",
        Some(target_id),
        None,
        qty_to_close,
        Some(now_ts),
    )
    .await?;

    let fill_qty = if tp_unified.executed_quantity > Decimal::ZERO {
        tp_unified.executed_quantity
    } else {
        qty_to_close
    };
    let fill_price = tp_unified.avg_price.unwrap_or(target_price);
    let commission = fill_price * fill_qty * TAKER_FEE_RATE;
    let gross_pnl = compute_gross_pnl(side, entry_price, fill_price, fill_qty);

    record_order_fill_if_absent(
        &tp_order,
        &format!("tp{target_index}-{}", tp_order.id),
        fill_price,
        fill_qty,
        commission,
        "USDT",
        gross_pnl,
        false,
        now_ts,
    )
    .await?;

    let fill_qty_db = to_laravel_decimal(fill_qty)?;
    let fill_price_db = to_laravel_decimal(fill_price)?;
    {
        let target = &mut targets[target_pos];
        update!(target {
            status: "HIT",
            executed_qty: fill_qty_db,
            avg_fill_price: Some(fill_price_db),
            hit_at: Some(now_ts),
        })
        .await?;
    }

    if is_final {
        cancel_all_open_orders_for_trade(connector.as_ref(), &instrument.ticker, &trade).await?;
        cancel_pending_targets(trade.id).await?;
        let net_pnl = recompute_trade_financials(&mut trade).await?;
        let zero_db = to_laravel_decimal(Decimal::ZERO)?;

        update!(trade {
            status: "CLOSED",
            exit_reason: Some("ALL_TARGETS_HIT"),
            remaining_qty: zero_db,
            closed_at: Some(now_ts),
        })
        .await?;

        risk::record_audit_event(
            trade.user_id,
            Some(trade.exchange_account_id),
            Some(trade.id),
            "TRADE_CLOSED",
            json!({
                "trade_id": trade.id,
                "symbol": instrument.ticker,
                "exit_reason": "ALL_TARGETS_HIT",
                "target_index": target_index,
                "realized_pnl": net_pnl.to_string(),
            }),
        )
        .await?;

        record_loss_if_negative(&trade, net_pnl, connector.as_ref()).await?;
        return Ok(trade);
    }

    let new_remaining = (remaining_qty - fill_qty).max(Decimal::ZERO);
    let new_remaining_db = to_laravel_decimal(new_remaining)?;
    let sl_action = targets[target_pos].sl_action_on_hit.clone();

    if (sl_action == "MOVE_BEP" || (sl_action == "NONE" && target_index == 1)) && new_remaining > Decimal::ZERO {
        let mut active_sl = Order::query()
            .filter(
                Order::trade_id.eq(trade.id)
                    & Order::purpose.eq("SL")
                    & (Order::status.eq("NEW") | Order::status.eq("PARTIALLY_FILLED")),
            )
            .first()
            .await?;

        let parent_id = if let Some(ref mut sl) = active_sl {
            cancel_order_on_exchange_and_db(connector.as_ref(), &instrument.ticker, sl).await?;
            Some(sl.id)
        } else {
            None
        };

        let bep_price = calculate_bep_price(side, entry_price, rules.tick_size)?;
        let bep_req = PlaceOrderRequest {
            symbol: instrument.ticker.clone(),
            side: exit_side,
            position_side: Some(position_side),
            order_type: OrderType::StopMarket,
            time_in_force: None,
            quantity: Some(new_remaining),
            price: None,
            trigger_price: Some(bep_price),
            activate_price: None,
            callback_rate: None,
            working_type: Some(WorkingType::MarkPrice),
            reduce_only: true,
            close_position: false,
            price_protect: false,
            client_order_id: Some(resolve_client_order_id(trade.id, "BEP_SL").await?),
            reference_price: None,
        };

        match connector.place_order(bep_req).await {
            Ok(bep_unified) => {
                save_order_record(&trade, &bep_unified, "BEP_SL", None, parent_id, new_remaining, None).await?;

                let bep_db = to_laravel_decimal(bep_price)?;
                update!(trade {
                    status: "PARTIALLY_CLOSED",
                    current_stop_loss: bep_db,
                    remaining_qty: new_remaining_db,
                })
                .await?;

                recompute_trade_financials(&mut trade).await?;

                risk::record_audit_event(
                    trade.user_id,
                    Some(trade.exchange_account_id),
                    Some(trade.id),
                    "TP1_HIT_BEP_MOVED",
                    json!({
                        "trade_id": trade.id,
                        "symbol": instrument.ticker,
                        "target_index": target_index,
                        "bep_stop_loss": bep_price.to_string(),
                        "remaining_qty": new_remaining.to_string(),
                    }),
                )
                .await?;
            }
            Err(err) => {
                return emergency_flatten_on_sl_failure(
                    &mut trade,
                    &instrument.ticker,
                    connector.as_ref(),
                    side,
                    position_side,
                    new_remaining,
                    entry_price,
                    fill_price,
                    err.to_string(),
                )
                .await;
            }
        }
    } else if (sl_action == "MOVE_TRAILING" || (sl_action == "NONE" && target_index == 2))
        && new_remaining > Decimal::ZERO
    {
        let mut active_sl = Order::query()
            .filter(
                Order::trade_id.eq(trade.id)
                    & (Order::purpose.eq("BEP_SL") | Order::purpose.eq("SL"))
                    & (Order::status.eq("NEW") | Order::status.eq("PARTIALLY_FILLED")),
            )
            .first()
            .await?;

        let parent_id = if let Some(ref mut sl) = active_sl {
            cancel_order_on_exchange_and_db(connector.as_ref(), &instrument.ticker, sl).await?;
            Some(sl.id)
        } else {
            None
        };

        let prev_target = if target_pos > 0 {
            &targets[target_pos - 1]
        } else {
            &targets[0]
        };
        let prev_target_price = to_rust_decimal("prev_target.target_price", &prev_target.target_price)?;
        let trailing_price = BinanceValidator::round_to_tick(prev_target_price, rules.tick_size)?;

        let trailing_req = PlaceOrderRequest {
            symbol: instrument.ticker.clone(),
            side: exit_side,
            position_side: Some(position_side),
            order_type: OrderType::StopMarket,
            time_in_force: None,
            quantity: Some(new_remaining),
            price: None,
            trigger_price: Some(trailing_price),
            activate_price: None,
            callback_rate: None,
            working_type: Some(WorkingType::MarkPrice),
            reduce_only: true,
            close_position: false,
            price_protect: false,
            client_order_id: Some(resolve_client_order_id(trade.id, "TRAILING_SL").await?),
            reference_price: None,
        };

        match connector.place_order(trailing_req).await {
            Ok(trail_unified) => {
                save_order_record(
                    &trade,
                    &trail_unified,
                    "TRAILING_SL",
                    None,
                    parent_id,
                    new_remaining,
                    None,
                )
                .await?;

                let trail_db = to_laravel_decimal(trailing_price)?;
                update!(trade {
                    status: "PARTIALLY_CLOSED",
                    current_stop_loss: trail_db,
                    remaining_qty: new_remaining_db,
                })
                .await?;

                recompute_trade_financials(&mut trade).await?;

                risk::record_audit_event(
                    trade.user_id,
                    Some(trade.exchange_account_id),
                    Some(trade.id),
                    "TP2_HIT_TRAILING_MOVED",
                    json!({
                        "trade_id": trade.id,
                        "symbol": instrument.ticker,
                        "target_index": target_index,
                        "trailing_stop_loss": trailing_price.to_string(),
                        "remaining_qty": new_remaining.to_string(),
                    }),
                )
                .await?;
            }
            Err(err) => {
                return emergency_flatten_on_sl_failure(
                    &mut trade,
                    &instrument.ticker,
                    connector.as_ref(),
                    side,
                    position_side,
                    new_remaining,
                    entry_price,
                    fill_price,
                    err.to_string(),
                )
                .await;
            }
        }
    } else {
        update!(trade {
            status: "PARTIALLY_CLOSED",
            remaining_qty: new_remaining_db,
        })
        .await?;

        recompute_trade_financials(&mut trade).await?;

        risk::record_audit_event(
            trade.user_id,
            Some(trade.exchange_account_id),
            Some(trade.id),
            "TP_HIT",
            json!({
                "trade_id": trade.id,
                "symbol": instrument.ticker,
                "target_index": target_index,
                "remaining_qty": new_remaining.to_string(),
            }),
        )
        .await?;
    }

    Ok(trade)
}

pub async fn on_mark_price_tick(
    trade_id: Uuid,
    mark_price: Decimal,
    registry: &ConnectorRegistry,
) -> Result<Option<Trade>, LifecycleError> {
    let trade = Trade::find_or_fail(trade_id).await?;
    if !matches!(trade.status.as_str(), "OPEN" | "PARTIALLY_CLOSED") {
        return Ok(None);
    }

    let side = parse_signal_side(&trade.side)?;
    let targets = TradeTarget::query()
        .filter(TradeTarget::trade_id.eq(trade.id))
        .order_by(TradeTarget::target_index.asc())
        .get()
        .await?;

    let mut last_trade = None;
    for target in targets {
        if !matches!(target.status.as_str(), "PENDING" | "ORDER_PLACED") {
            continue;
        }
        let target_price = to_rust_decimal("target_price", &target.target_price)?;
        let touched = match side {
            SignalSide::Long => mark_price >= target_price,
            SignalSide::Short => mark_price <= target_price,
        };
        if touched {
            let updated = process_tp_hit(trade_id, target.target_index, registry).await?;
            let is_terminal = is_terminal_trade_status(&updated.status);
            last_trade = Some(updated);
            if is_terminal {
                break;
            }
        }
    }

    Ok(last_trade)
}

#[derive(Debug, db::FromRow)]
struct MatchedOrderRef {
    id: Uuid,
    trade_id: Uuid,
}

async fn find_order_for_stream_event(
    account_id: Option<Uuid>,
    client_order_id: &str,
    exchange_order_id: Option<u64>,
    exchange_algo_id: Option<u64>,
) -> laravel::Result<Option<MatchedOrderRef>> {
    let client_oid = client_order_id.trim();

    if let Some(acct_id) = account_id {
        if !client_oid.is_empty()
            && let Some(found) = db::query!(
                "SELECT o.id, o.trade_id
                 FROM orders o
                 JOIN trades t ON t.id = o.trade_id
                 WHERE t.exchange_account_id = {acct_id}
                   AND o.client_order_id = {client_oid}
                 LIMIT 1"
            )
            .select_one_as::<MatchedOrderRef>()
            .await?
        {
            return Ok(Some(found));
        }

        if let Some(oid) = exchange_order_id {
            let oid_str = oid.to_string();
            if let Some(found) = db::query!(
                "SELECT o.id, o.trade_id
                 FROM orders o
                 JOIN trades t ON t.id = o.trade_id
                 WHERE t.exchange_account_id = {acct_id}
                   AND o.exchange_order_id = {oid_str}
                 LIMIT 1"
            )
            .select_one_as::<MatchedOrderRef>()
            .await?
            {
                return Ok(Some(found));
            }
        }

        if let Some(aid) = exchange_algo_id {
            let aid_str = aid.to_string();
            if let Some(found) = db::query!(
                "SELECT o.id, o.trade_id
                 FROM orders o
                 JOIN trades t ON t.id = o.trade_id
                 WHERE t.exchange_account_id = {acct_id}
                   AND o.exchange_algo_id = {aid_str}
                 LIMIT 1"
            )
            .select_one_as::<MatchedOrderRef>()
            .await?
            {
                return Ok(Some(found));
            }
        }

        return Ok(None);
    }

    if !client_oid.is_empty()
        && let Some(found) = Order::query()
            .filter(Order::client_order_id.eq(client_oid))
            .first()
            .await?
    {
        return Ok(Some(MatchedOrderRef {
            id: found.id,
            trade_id: found.trade_id,
        }));
    }

    if let Some(oid) = exchange_order_id
        && let Some(found) = Order::query()
            .filter(Order::exchange_order_id.eq(oid.to_string()))
            .first()
            .await?
    {
        return Ok(Some(MatchedOrderRef {
            id: found.id,
            trade_id: found.trade_id,
        }));
    }

    if let Some(aid) = exchange_algo_id
        && let Some(found) = Order::query()
            .filter(Order::exchange_algo_id.eq(aid.to_string()))
            .first()
            .await?
    {
        return Ok(Some(MatchedOrderRef {
            id: found.id,
            trade_id: found.trade_id,
        }));
    }

    Ok(None)
}

pub async fn handle_stream_event(
    event: NormalizedStreamEvent,
    registry: &ConnectorRegistry,
) -> Result<Option<Trade>, LifecycleError> {
    handle_stream_event_for_account(None, event, registry).await
}

pub async fn handle_stream_event_for_account(
    account_id: Option<Uuid>,
    event: NormalizedStreamEvent,
    registry: &ConnectorRegistry,
) -> Result<Option<Trade>, LifecycleError> {
    match event {
        NormalizedStreamEvent::OrderUpdate {
            order,
            realized_pnl,
            commission,
            commission_asset,
            trade_id: exchange_trade_id,
            event_time_ms,
            ..
        } => {
            let Some(initial_order) = find_order_for_stream_event(
                account_id,
                &order.client_order_id,
                order.exchange_order_id,
                order.exchange_algo_id,
            )
            .await?
            else {
                return Ok(None);
            };

            let trade_id = initial_order.trade_id;
            let order_id = initial_order.id;

            let updated = with_lifecycle_lock(trade_id, || async move {
                let mut db_order = Order::find_or_fail(order_id).await?;
                let mut trade = Trade::find_or_fail(trade_id).await?;
                let previous_status = trade.status.clone();
                let now_ts = laravel::now().timestamp();

                let ex_oid = order
                    .exchange_order_id
                    .map(|id| id.to_string())
                    .or_else(|| db_order.exchange_order_id.clone());
                let ex_aid = order
                    .exchange_algo_id
                    .map(|id| id.to_string())
                    .or_else(|| db_order.exchange_algo_id.clone());
                let exec_qty_db = to_laravel_decimal(order.executed_quantity)?;
                let avg_price_db = order
                    .avg_price
                    .map(to_laravel_decimal)
                    .transpose()?
                    .or_else(|| db_order.avg_fill_price.clone());
                let status_str = map_order_status_for_db(order.status, order.executed_quantity);
                let executed_at = if order.executed_quantity > Decimal::ZERO {
                    Some(now_ts)
                } else {
                    db_order.executed_at
                };

                update!(db_order {
                    exchange_order_id: ex_oid,
                    exchange_algo_id: ex_aid,
                    executed_quantity: exec_qty_db,
                    avg_fill_price: avg_price_db,
                    status: status_str,
                    raw_exchange_response: order.raw_payload.clone(),
                    executed_at: executed_at,
                })
                .await?;

                let instrument = Instrument::find_or_fail(trade.instrument_id).await?;
                let account = ExchangeAccount::find_or_fail(trade.exchange_account_id).await?;
                let connector = build_connector_for_account(&account, registry).await?;
                let side = parse_signal_side(&trade.side)?;
                let position_side = position_side_for_trade(&trade.position_mode, side);

                if db_order.purpose == "ENTRY" {
                    let is_fill = matches!(order.status, OrderStatus::Filled | OrderStatus::PartiallyFilled)
                        && order.executed_quantity > Decimal::ZERO;

                    if is_fill {
                        let fill_price = order
                            .avg_price
                            .or(order.price)
                            .unwrap_or(to_rust_decimal("planned_entry", &trade.planned_entry)?);
                        let existing_fills = OrderFill::query()
                            .filter(OrderFill::order_id.eq(db_order.id))
                            .get()
                            .await?;
                        let mut already_filled_real = Decimal::ZERO;
                        for f in &existing_fills {
                            if !is_synthetic_entry_fill_id(db_order.id, &f.exchange_trade_id) {
                                already_filled_real += to_rust_decimal("fill.quantity", &f.quantity)?;
                            }
                        }
                        let delta_qty = extract_last_fill_qty(&order.raw_payload)
                            .unwrap_or_else(|| (order.executed_quantity - already_filled_real).max(Decimal::ZERO));
                        let comm_asset = commission_asset.as_deref().unwrap_or("USDT");

                        if let Some(ref ext_id) = exchange_trade_id {
                            let already_recorded = existing_fills.iter().any(|f| f.exchange_trade_id == *ext_id);
                            if !already_recorded && delta_qty > Decimal::ZERO {
                                let mut replaced_synthetic = false;
                                for fill in existing_fills
                                    .into_iter()
                                    .filter(|f| is_synthetic_entry_fill_id(db_order.id, &f.exchange_trade_id))
                                {
                                    fill.delete().await?;
                                    replaced_synthetic = true;
                                }

                                let comm = commission.unwrap_or_else(|| fill_price * delta_qty * TAKER_FEE_RATE);
                                record_order_fill_if_absent(
                                    &db_order,
                                    ext_id,
                                    fill_price,
                                    delta_qty,
                                    comm,
                                    comm_asset,
                                    Decimal::ZERO,
                                    false,
                                    now_ts,
                                )
                                .await?;

                                if replaced_synthetic || trade.status != "WAITING_ENTRY" {
                                    let _ = recompute_trade_financials(&mut trade).await?;
                                }
                            }
                        } else if existing_fills.is_empty() && order.executed_quantity > Decimal::ZERO {
                            let ext_id = format!("ws-entry-{}", db_order.id);
                            let comm =
                                commission.unwrap_or_else(|| fill_price * order.executed_quantity * TAKER_FEE_RATE);
                            record_order_fill_if_absent(
                                &db_order,
                                &ext_id,
                                fill_price,
                                order.executed_quantity,
                                comm,
                                comm_asset,
                                Decimal::ZERO,
                                false,
                                now_ts,
                            )
                            .await?;
                        }

                        let total_entry_qty = order.executed_quantity;
                        if trade.status == "WAITING_ENTRY" && order.status == OrderStatus::Filled {
                            let rules = position_sizer::fetch_symbol_rules_cached(
                                connector.provider(),
                                &instrument.ticker,
                                connector.as_ref(),
                                Some(&instrument),
                            )
                            .await
                            .map_err(ExecutionError::from)?;

                            execution::deploy_protective_sl_or_flatten(
                                &mut trade,
                                &instrument.ticker,
                                connector.as_ref(),
                                side,
                                position_side,
                                total_entry_qty,
                                fill_price,
                                rules.tick_size,
                            )
                            .await?;
                        }
                    } else if matches!(
                        order.status,
                        OrderStatus::Canceled | OrderStatus::Expired | OrderStatus::Rejected
                    ) && trade.status == "WAITING_ENTRY"
                    {
                        cancel_pending_targets(trade.id).await?;
                        let zero_db = to_laravel_decimal(Decimal::ZERO)?;
                        let (next_status, exit_reason, event_type) = if order.status == OrderStatus::Expired {
                            ("EXPIRED", "APPROVAL_EXPIRED", "ENTRY_ORDER_EXPIRED")
                        } else {
                            ("FAILED", "EXECUTION_ERROR", "ENTRY_ORDER_FAILED")
                        };

                        update!(trade {
                            status: next_status,
                            exit_reason: Some(exit_reason),
                            remaining_qty: zero_db,
                            closed_at: Some(now_ts),
                        })
                        .await?;

                        risk::record_audit_event(
                            trade.user_id,
                            Some(trade.exchange_account_id),
                            Some(trade.id),
                            event_type,
                            json!({
                                "trade_id": trade.id,
                                "order_id": db_order.id,
                                "status": order.status.as_str(),
                            }),
                        )
                        .await?;
                    }
                } else if matches!(db_order.purpose.as_str(), "SL" | "BEP_SL" | "TRAILING_SL") {
                    let sl_triggered = matches!(
                        order.status,
                        OrderStatus::Filled | OrderStatus::Triggered | OrderStatus::Finished
                    );

                    if sl_triggered && !is_terminal_trade_status(&trade.status) {
                        let remaining_qty = to_rust_decimal("remaining_qty", &trade.remaining_qty)?;
                        let fill_qty = if order.executed_quantity > Decimal::ZERO {
                            order.executed_quantity
                        } else {
                            remaining_qty
                        };
                        let entry_price = match trade.executed_entry.as_ref() {
                            Some(ep) => to_rust_decimal("executed_entry", ep)?,
                            None => to_rust_decimal("planned_entry", &trade.planned_entry)?,
                        };
                        let fill_price = order
                            .avg_price
                            .or(order.trigger_price)
                            .unwrap_or(to_rust_decimal("current_stop_loss", &trade.current_stop_loss)?);

                        if fill_qty > Decimal::ZERO && fill_price > Decimal::ZERO {
                            let ext_id =
                                exchange_trade_id.unwrap_or_else(|| format!("ws-sl-{event_time_ms}-{}", db_order.id));
                            let comm = commission.unwrap_or_else(|| fill_price * fill_qty * TAKER_FEE_RATE);
                            let comm_asset = commission_asset.as_deref().unwrap_or("USDT");
                            let gross_pnl = realized_pnl
                                .unwrap_or_else(|| compute_gross_pnl(side, entry_price, fill_price, fill_qty));

                            record_order_fill_if_absent(
                                &db_order, &ext_id, fill_price, fill_qty, comm, comm_asset, gross_pnl, false, now_ts,
                            )
                            .await?;
                        }

                        cancel_all_open_orders_for_trade(connector.as_ref(), &instrument.ticker, &trade).await?;
                        cancel_pending_targets(trade.id).await?;

                        let net_pnl = recompute_trade_financials(&mut trade).await?;
                        let zero_db = to_laravel_decimal(Decimal::ZERO)?;

                        let (next_status, exit_reason, event_type) = match db_order.purpose.as_str() {
                            "BEP_SL" => ("CLOSED", "BEP_STOP_LOSS", "BEP_SL_HIT"),
                            "TRAILING_SL" => ("CLOSED", "TRAILING_STOP_LOSS", "TRAILING_SL_HIT"),
                            _ => ("SL_HIT", "STOP_LOSS", "SL_HIT"),
                        };

                        update!(trade {
                            status: next_status,
                            exit_reason: Some(exit_reason),
                            remaining_qty: zero_db,
                            closed_at: Some(now_ts),
                        })
                        .await?;

                        risk::record_audit_event(
                            trade.user_id,
                            Some(trade.exchange_account_id),
                            Some(trade.id),
                            event_type,
                            json!({
                                "trade_id": trade.id,
                                "symbol": instrument.ticker,
                                "order_id": db_order.id,
                                "exit_reason": exit_reason,
                                "realized_pnl": net_pnl.to_string(),
                            }),
                        )
                        .await?;

                        record_loss_if_negative(&trade, net_pnl, connector.as_ref()).await?;
                    }
                }

                let status_changed = trade.status != previous_status;
                Ok(Some((trade, status_changed)))
            })
            .await?;

            if let Some((ref trade, status_changed)) = updated {
                emit_trade_ws_update(trade);
                if status_changed && let Err(err) = crate::actions::telegram_bot::notify_trade_update(trade.id).await {
                    tracing::warn!(trade_id = %trade.id, error = %err, "Failed sending Telegram stream notification");
                }
            }

            Ok(updated.map(|(trade, _)| trade))
        }
        NormalizedStreamEvent::MarkPriceTick { symbol, mark_price, .. } => {
            let sym = symbol.trim().to_ascii_uppercase();
            let active_rows = db::query!(
                "SELECT t.id
                FROM trades t
                JOIN instruments i ON i.id = t.instrument_id
                WHERE i.ticker = {sym}
                  AND t.status IN ('OPEN', 'PARTIALLY_CLOSED')"
            )
            .select_as::<TradeIdRow>()
            .await?;

            let mut last_updated = None;
            for row in active_rows {
                if let Some(updated) = on_mark_price_tick(row.id, mark_price, registry).await? {
                    last_updated = Some(updated);
                }
            }
            Ok(last_updated)
        }
        NormalizedStreamEvent::AccountUpdate { .. } | NormalizedStreamEvent::StreamExpired => Ok(None),
    }
}

pub async fn emergency_close_trade(
    user: &User,
    trade_id: Uuid,
    registry: &ConnectorRegistry,
) -> Result<Trade, LifecycleError> {
    let trade_check = Trade::find_or_fail(trade_id).await?;
    user.authorize(TradePolicy::update, &trade_check).await?;

    with_lifecycle_lock(trade_id, || emergency_close_trade_inner(trade_id, registry)).await
}

async fn emergency_close_trade_inner(trade_id: Uuid, registry: &ConnectorRegistry) -> Result<Trade, LifecycleError> {
    close_trade_inner(trade_id, registry, "MANUAL_CLOSE").await
}

/// Force-closes a trade on behalf of the autopilot (e.g. missed stop-loss).
pub async fn force_close_trade(
    trade_id: Uuid,
    registry: &ConnectorRegistry,
    exit_reason: &str,
) -> Result<Trade, LifecycleError> {
    with_lifecycle_lock(trade_id, || close_trade_inner(trade_id, registry, exit_reason)).await
}

async fn close_trade_inner(
    trade_id: Uuid,
    registry: &ConnectorRegistry,
    exit_reason: &str,
) -> Result<Trade, LifecycleError> {
    let mut trade = Trade::find_or_fail(trade_id).await?;
    if !matches!(
        trade.status.as_str(),
        "WAITING_ENTRY" | "OPEN" | "PARTIALLY_CLOSED" | "EXECUTING" | "APPROVED"
    ) {
        return Err(LifecycleError::InvalidTradeState {
            expected: "WAITING_ENTRY, OPEN, PARTIALLY_CLOSED, EXECUTING, or APPROVED".to_owned(),
            actual: trade.status.clone(),
        });
    }

    let instrument = Instrument::find_or_fail(trade.instrument_id).await?;
    let account = ExchangeAccount::find_or_fail(trade.exchange_account_id).await?;
    let connector = build_connector_for_account(&account, registry).await?;
    let side = parse_signal_side(&trade.side)?;
    let position_side = position_side_for_trade(&trade.position_mode, side);
    let exit_side = exit_order_side(side);

    cancel_all_open_orders_for_trade(connector.as_ref(), &instrument.ticker, &trade).await?;
    cancel_pending_targets(trade.id).await?;

    let now_ts = laravel::now().timestamp();
    let remaining_qty = to_rust_decimal("remaining_qty", &trade.remaining_qty)?;
    let position_opened =
        matches!(trade.status.as_str(), "OPEN" | "PARTIALLY_CLOSED") || trade.executed_entry.is_some();

    if remaining_qty > Decimal::ZERO && position_opened {
        let mark_price = connector
            .get_mark_price(&instrument.ticker)
            .await
            .map(|q| q.mark_price)
            .unwrap_or(to_rust_decimal("planned_entry", &trade.planned_entry)?);
        let entry_price = match trade.executed_entry.as_ref() {
            Some(ep) => to_rust_decimal("executed_entry", ep)?,
            None => to_rust_decimal("planned_entry", &trade.planned_entry)?,
        };

        let mut close_req = PlaceOrderRequest::market(&instrument.ticker, exit_side, remaining_qty);
        close_req.position_side = Some(position_side);
        close_req.reduce_only = true;
        close_req.client_order_id = Some(resolve_client_order_id(trade.id, "MANUAL_EXIT").await?);
        close_req.reference_price = Some(mark_price);

        let close_unified = connector.place_order(close_req).await?;
        let close_order = save_order_record(
            &trade,
            &close_unified,
            "MANUAL_EXIT",
            None,
            None,
            remaining_qty,
            Some(now_ts),
        )
        .await?;

        let fill_qty = if close_unified.executed_quantity > Decimal::ZERO {
            close_unified.executed_quantity
        } else {
            remaining_qty
        };
        let fill_price = close_unified.avg_price.unwrap_or(mark_price);
        let commission = fill_price * fill_qty * TAKER_FEE_RATE;
        let gross_pnl = compute_gross_pnl(side, entry_price, fill_price, fill_qty);

        record_order_fill_if_absent(
            &close_order,
            &format!("manual-exit-{}", close_order.id),
            fill_price,
            fill_qty,
            commission,
            "USDT",
            gross_pnl,
            false,
            now_ts,
        )
        .await?;
    }

    let net_pnl = recompute_trade_financials(&mut trade).await?;
    let zero_db = to_laravel_decimal(Decimal::ZERO)?;

    let exit_reason_owned = exit_reason.to_owned();
    update!(trade {
        status: "CLOSED",
        exit_reason: Some(exit_reason_owned),
        remaining_qty: zero_db,
        closed_at: Some(now_ts),
    })
    .await?;

    risk::record_audit_event(
        trade.user_id,
        Some(trade.exchange_account_id),
        Some(trade.id),
        "EMERGENCY_CLOSE",
        json!({
            "trade_id": trade.id,
            "symbol": instrument.ticker,
            "exit_reason": exit_reason,
            "realized_pnl": net_pnl.to_string(),
        }),
    )
    .await?;

    record_loss_if_negative(&trade, net_pnl, connector.as_ref()).await?;
    emit_trade_ws_update(&trade);

    Ok(trade)
}

/// Closes a trade because its exchange position disappeared (e.g. manually closed
/// outside the bot). No closing order is placed.
pub async fn mark_trade_closed_externally(
    trade_id: Uuid,
    registry: &ConnectorRegistry,
) -> Result<Trade, LifecycleError> {
    with_lifecycle_lock(trade_id, || async move {
        let mut trade = Trade::find_or_fail(trade_id).await?;
        if is_terminal_trade_status(&trade.status) {
            return Ok(trade);
        }

        let instrument = Instrument::find_or_fail(trade.instrument_id).await?;
        let account = ExchangeAccount::find_or_fail(trade.exchange_account_id).await?;
        let connector = build_connector_for_account(&account, registry).await?;

        cancel_pending_targets(trade.id).await?;
        let net_pnl = recompute_trade_financials(&mut trade).await?;
        let zero_db = to_laravel_decimal(Decimal::ZERO)?;
        let now_ts = laravel::now().timestamp();

        update!(trade {
            status: "CLOSED",
            exit_reason: Some("MANUAL_CLOSE"),
            remaining_qty: zero_db,
            closed_at: Some(now_ts),
        })
        .await?;

        risk::record_audit_event(
            trade.user_id,
            Some(trade.exchange_account_id),
            Some(trade.id),
            "POSITION_CLOSED_EXTERNALLY",
            json!({
                "trade_id": trade.id,
                "symbol": instrument.ticker,
                "realized_pnl": net_pnl.to_string(),
            }),
        )
        .await?;

        record_loss_if_negative(&trade, net_pnl, connector.as_ref()).await?;
        emit_trade_ws_update(&trade);
        Ok(trade)
    })
    .await
}

fn is_synthetic_entry_fill_id(order_id: Uuid, exchange_trade_id: &str) -> bool {
    exchange_trade_id == format!("entry-{order_id}") || exchange_trade_id == format!("ws-entry-{order_id}")
}

fn extract_last_fill_qty(raw_payload: &serde_json::Value) -> Option<Decimal> {
    let raw_l = raw_payload.get("o")?.get("l")?;
    let parsed = match raw_l {
        serde_json::Value::String(s) => Decimal::from_str(s.trim()).ok(),
        serde_json::Value::Number(n) => Decimal::from_str(&n.to_string()).ok(),
        _ => None,
    }?;
    (parsed > Decimal::ZERO).then_some(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bep_price_calculation_adds_fee_buffer_and_rounds_to_tick() {
        let tick = Decimal::new(1, 1); // 0.1
        let entry = Decimal::new(64_000, 0);

        // LONG: 64000 * 1.0008 = 64051.2
        assert_eq!(
            calculate_bep_price(SignalSide::Long, entry, tick).unwrap(),
            Decimal::new(640_512, 1)
        );
        // SHORT: 64000 * 0.9992 = 63948.8
        assert_eq!(
            calculate_bep_price(SignalSide::Short, entry, tick).unwrap(),
            Decimal::new(639_488, 1)
        );
    }

    #[test]
    fn synthetic_entry_fill_id_matches_only_placeholder_ids() {
        let order_id = Uuid::new_v4();
        assert!(is_synthetic_entry_fill_id(order_id, &format!("entry-{order_id}")));
        assert!(is_synthetic_entry_fill_id(order_id, &format!("ws-entry-{order_id}")));
        assert!(!is_synthetic_entry_fill_id(order_id, "77902009"));
        assert!(!is_synthetic_entry_fill_id(
            order_id,
            &format!("entry-{}", Uuid::new_v4())
        ));
    }
}
