use std::collections::{HashMap, HashSet};

use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::http::envelope::PaginationMeta;
use crate::models::{Exchange, Instrument, Order, OrderFill, Trade, TradeEvent, TradePolicy, TradeTarget, User};

#[derive(Clone, Debug, Serialize)]
pub struct TradeInstrumentDto {
    pub id: i32,
    pub exchange_code: String,
    pub symbol: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct TradeSummaryDto {
    pub id: Uuid,
    pub signal_id: Uuid,
    pub exchange_account_id: Uuid,
    pub instrument: TradeInstrumentDto,
    pub status: String,
    pub side: String,
    pub position_mode: String,
    pub margin_mode: String,
    pub leverage: i32,
    pub planned_entry: Decimal,
    pub executed_entry: Option<Decimal>,
    pub stop_loss: Decimal,
    pub current_stop_loss: Decimal,
    pub lot_size: Decimal,
    pub remaining_qty: Decimal,
    pub initial_margin: Decimal,
    pub risk_amount_usdt: Decimal,
    pub risk_pct_snapshot: Decimal,
    pub realized_pnl: Decimal,
    pub total_fee_usdt: Decimal,
    pub net_roi_pct: Decimal,
    pub exit_reason: Option<String>,
    pub approval_expires_at: Timestamp,
    pub opened_at: Option<Timestamp>,
    pub closed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub targets: Option<Vec<TradeTargetDto>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TradeTargetDto {
    pub id: Uuid,
    pub target_index: i16,
    pub target_price: Decimal,
    pub allocation_pct: Decimal,
    pub planned_qty: Decimal,
    pub executed_qty: Decimal,
    pub avg_fill_price: Option<Decimal>,
    pub status: String,
    pub sl_action_on_hit: String,
    pub hit_at: Option<Timestamp>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TradeOrderFillDto {
    pub id: Uuid,
    pub exchange_trade_id: String,
    pub price: Decimal,
    pub quantity: Decimal,
    pub quote_qty: Decimal,
    pub commission: Decimal,
    pub commission_asset: String,
    pub commission_usdt: Decimal,
    pub realized_pnl: Decimal,
    pub is_maker: bool,
    pub filled_at: Timestamp,
}

#[derive(Clone, Debug, Serialize)]
pub struct TradeOrderDto {
    pub id: Uuid,
    pub purpose: String,
    pub target_id: Option<Uuid>,
    pub parent_algo_order_id: Option<Uuid>,
    pub order_category: String,
    pub order_type: String,
    pub side: String,
    pub position_side: String,
    pub working_type: Option<String>,
    pub client_order_id: String,
    pub exchange_order_id: Option<String>,
    pub exchange_algo_id: Option<String>,
    pub price: Option<Decimal>,
    pub trigger_price: Option<Decimal>,
    pub activate_price: Option<Decimal>,
    pub callback_rate: Option<Decimal>,
    pub quantity: Decimal,
    pub executed_quantity: Decimal,
    pub avg_fill_price: Option<Decimal>,
    pub status: String,
    pub reduce_only: bool,
    pub close_position: bool,
    pub executed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub fills: Vec<TradeOrderFillDto>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TradeEventDto {
    pub id: Uuid,
    pub event_type: String,
    pub payload: serde_json::Value,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize)]
pub struct TradeDetailDto {
    pub id: Uuid,
    pub signal_id: Uuid,
    pub exchange_account_id: Uuid,
    pub instrument: TradeInstrumentDto,
    pub status: String,
    pub side: String,
    pub position_mode: String,
    pub margin_mode: String,
    pub leverage: i32,
    pub planned_entry: Decimal,
    pub executed_entry: Option<Decimal>,
    pub stop_loss: Decimal,
    pub current_stop_loss: Decimal,
    pub lot_size: Decimal,
    pub remaining_qty: Decimal,
    pub initial_margin: Decimal,
    pub risk_amount_usdt: Decimal,
    pub risk_pct_snapshot: Decimal,
    pub realized_pnl: Decimal,
    pub total_fee_usdt: Decimal,
    pub net_roi_pct: Decimal,
    pub exit_reason: Option<String>,
    pub approval_expires_at: Timestamp,
    pub opened_at: Option<Timestamp>,
    pub closed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub targets: Vec<TradeTargetDto>,
    pub orders: Vec<TradeOrderDto>,
    pub events: Vec<TradeEventDto>,
}

pub async fn list_for_user(
    user_id: u64,
    status: Option<&str>,
    instrument_id: Option<i32>,
    include_targets: bool,
    page: u64,
    limit: u64,
) -> laravel::Result<(Vec<TradeSummaryDto>, PaginationMeta)> {
    let normalized_status = status
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_uppercase);

    let active_only = normalized_status.as_deref() == Some("ACTIVE");
    let exact_status = normalized_status.as_deref().filter(|s| *s != "ALL" && *s != "ACTIVE");

    let paginator = Trade::query()
        .filter(Trade::user_id.eq(user_id))
        .filter(instrument_id.map(|id| Trade::instrument_id.eq(id)))
        .filter(active_only.then(|| {
            Trade::status.is_in([
                "PENDING_APPROVAL",
                "APPROVED",
                "EXECUTING",
                "WAITING_ENTRY",
                "OPEN",
                "PARTIALLY_CLOSED",
            ])
        }))
        .filter(exact_status.map(|s| Trade::status.eq(s)))
        .with(Trade::instrument)
        .order_by(Trade::created_at.desc())
        .order_by(Trade::id.desc())
        .paginate(limit)
        .page(Some(page))
        .await?;

    let pagination = PaginationMeta {
        total: paginator.total(),
        page: paginator.current_page(),
        limit: paginator.per_page(),
        pages: paginator.last_page(),
    };

    let trades = paginator.into_items();
    let exchange_ids: Vec<i16> = trades
        .iter()
        .map(|t| t.instrument.exchange_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let mut exchange_codes = HashMap::new();
    if !exchange_ids.is_empty() {
        let exchanges = Exchange::query().filter(Exchange::id.is_in(exchange_ids)).get().await?;
        for ex in exchanges {
            exchange_codes.insert(ex.id, ex.code);
        }
    }

    let mut targets_by_trade: HashMap<Uuid, Vec<TradeTargetDto>> = HashMap::new();
    if include_targets && !trades.is_empty() {
        let trade_ids: Vec<Uuid> = trades.iter().map(|t| t.id).collect();
        let target_rows = TradeTarget::query()
            .filter(TradeTarget::trade_id.is_in(trade_ids))
            .order_by(TradeTarget::target_index.asc())
            .get()
            .await?;

        for target in target_rows {
            let trade_id = target.trade_id;
            targets_by_trade
                .entry(trade_id)
                .or_default()
                .push(to_target_dto(target));
        }
    }

    let items = trades
        .into_iter()
        .map(|trade| {
            let inst_id = trade.instrument.id;
            let exchange_code = exchange_codes
                .get(&trade.instrument.exchange_id)
                .cloned()
                .unwrap_or_default();
            let symbol = trade.instrument.ticker.clone();
            let targets = if include_targets {
                Some(targets_by_trade.remove(&trade.id).unwrap_or_default())
            } else {
                None
            };

            TradeSummaryDto {
                id: trade.id,
                signal_id: trade.signal_id,
                exchange_account_id: trade.exchange_account_id,
                instrument: TradeInstrumentDto {
                    id: inst_id,
                    exchange_code,
                    symbol,
                },
                status: trade.status,
                side: trade.side,
                position_mode: trade.position_mode,
                margin_mode: trade.margin_mode,
                leverage: trade.leverage,
                planned_entry: trade.planned_entry,
                executed_entry: trade.executed_entry,
                stop_loss: trade.stop_loss,
                current_stop_loss: trade.current_stop_loss,
                lot_size: trade.lot_size,
                remaining_qty: trade.remaining_qty,
                initial_margin: trade.initial_margin,
                risk_amount_usdt: trade.risk_amount_usdt,
                risk_pct_snapshot: trade.risk_pct_snapshot,
                realized_pnl: trade.realized_pnl,
                total_fee_usdt: trade.total_fee_usdt,
                net_roi_pct: trade.net_roi_pct,
                exit_reason: trade.exit_reason,
                approval_expires_at: trade.approval_expires_at,
                opened_at: trade.opened_at,
                closed_at: trade.closed_at,
                created_at: trade.created_at,
                updated_at: trade.updated_at,
                targets,
            }
        })
        .collect();

    Ok((items, pagination))
}

fn to_target_dto(t: TradeTarget) -> TradeTargetDto {
    TradeTargetDto {
        id: t.id,
        target_index: t.target_index,
        target_price: t.target_price,
        allocation_pct: t.allocation_pct,
        planned_qty: t.planned_qty,
        executed_qty: t.executed_qty,
        avg_fill_price: t.avg_fill_price,
        status: t.status,
        sl_action_on_hit: t.sl_action_on_hit,
        hit_at: t.hit_at,
    }
}

pub async fn find_detail_for_user(user: &User, id: Uuid) -> laravel::Result<TradeDetailDto> {
    let trade = Trade::find_or_fail(id).await?;
    user.authorize(TradePolicy::view, &trade).await?;

    let instrument = Instrument::find_or_fail(trade.instrument_id).await?;
    let exchange = Exchange::find_or_fail(instrument.exchange_id).await?;

    let targets = TradeTarget::query()
        .filter(TradeTarget::trade_id.eq(trade.id))
        .order_by(TradeTarget::target_index.asc())
        .get()
        .await?;

    let orders = Order::query()
        .filter(Order::trade_id.eq(trade.id))
        .order_by(Order::created_at.asc())
        .order_by(Order::id.asc())
        .get()
        .await?;

    let fills = OrderFill::query()
        .filter(OrderFill::trade_id.eq(trade.id))
        .order_by(OrderFill::filled_at.asc())
        .order_by(OrderFill::id.asc())
        .get()
        .await?;

    let events = TradeEvent::query()
        .filter(TradeEvent::trade_id.eq(trade.id))
        .order_by(TradeEvent::created_at.asc())
        .order_by(TradeEvent::id.asc())
        .get()
        .await?;

    let mut fills_by_order: HashMap<Uuid, Vec<TradeOrderFillDto>> = HashMap::new();
    for fill in fills {
        fills_by_order
            .entry(fill.order_id)
            .or_default()
            .push(TradeOrderFillDto {
                id: fill.id,
                exchange_trade_id: fill.exchange_trade_id,
                price: fill.price,
                quantity: fill.quantity,
                quote_qty: fill.quote_qty,
                commission: fill.commission,
                commission_asset: fill.commission_asset,
                commission_usdt: fill.commission_usdt,
                realized_pnl: fill.realized_pnl,
                is_maker: fill.is_maker,
                filled_at: fill.filled_at,
            });
    }

    let target_dtos = targets.into_iter().map(to_target_dto).collect();

    let order_dtos = orders
        .into_iter()
        .map(|o| {
            let order_fills = fills_by_order.remove(&o.id).unwrap_or_default();
            TradeOrderDto {
                id: o.id,
                purpose: o.purpose,
                target_id: o.target_id,
                parent_algo_order_id: o.parent_algo_order_id,
                order_category: o.order_category,
                order_type: o.order_type,
                side: o.side,
                position_side: o.position_side,
                working_type: o.working_type,
                client_order_id: o.client_order_id,
                exchange_order_id: o.exchange_order_id,
                exchange_algo_id: o.exchange_algo_id,
                price: o.price,
                trigger_price: o.trigger_price,
                activate_price: o.activate_price,
                callback_rate: o.callback_rate,
                quantity: o.quantity,
                executed_quantity: o.executed_quantity,
                avg_fill_price: o.avg_fill_price,
                status: o.status,
                reduce_only: o.reduce_only,
                close_position: o.close_position,
                executed_at: o.executed_at,
                created_at: o.created_at,
                fills: order_fills,
            }
        })
        .collect();

    let event_dtos = events
        .into_iter()
        .map(|e| TradeEventDto {
            id: e.id,
            event_type: e.event_type,
            payload: e.payload,
            created_at: e.created_at,
        })
        .collect();

    Ok(TradeDetailDto {
        id: trade.id,
        signal_id: trade.signal_id,
        exchange_account_id: trade.exchange_account_id,
        instrument: TradeInstrumentDto {
            id: instrument.id,
            exchange_code: exchange.code,
            symbol: instrument.ticker,
        },
        status: trade.status,
        side: trade.side,
        position_mode: trade.position_mode,
        margin_mode: trade.margin_mode,
        leverage: trade.leverage,
        planned_entry: trade.planned_entry,
        executed_entry: trade.executed_entry,
        stop_loss: trade.stop_loss,
        current_stop_loss: trade.current_stop_loss,
        lot_size: trade.lot_size,
        remaining_qty: trade.remaining_qty,
        initial_margin: trade.initial_margin,
        risk_amount_usdt: trade.risk_amount_usdt,
        risk_pct_snapshot: trade.risk_pct_snapshot,
        realized_pnl: trade.realized_pnl,
        total_fee_usdt: trade.total_fee_usdt,
        net_roi_pct: trade.net_roi_pct,
        exit_reason: trade.exit_reason,
        approval_expires_at: trade.approval_expires_at,
        opened_at: trade.opened_at,
        closed_at: trade.closed_at,
        created_at: trade.created_at,
        updated_at: trade.updated_at,
        targets: target_dtos,
        orders: order_dtos,
        events: event_dtos,
    })
}
