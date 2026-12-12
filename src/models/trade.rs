use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::numeric::Decimal;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::{ExchangeAccount, Instrument, Signal, User};

#[model(table = "trades")]
pub struct Trade {
    #[key]
    pub id: Uuid,
    pub user_id: u64,
    pub signal_id: Uuid,
    pub exchange_account_id: Uuid,
    pub instrument_id: i32,
    pub side: String,
    #[default]
    pub position_mode: String,
    #[default]
    pub margin_mode: String,
    #[default]
    pub leverage: i32,
    #[default]
    pub status: String,
    pub planned_entry: Decimal,
    pub executed_entry: Option<Decimal>,
    pub stop_loss: Decimal,
    pub current_stop_loss: Decimal,
    #[default]
    pub lot_size: Decimal,
    #[default]
    pub remaining_qty: Decimal,
    #[default]
    pub initial_margin: Decimal,
    #[default]
    pub risk_amount_usdt: Decimal,
    pub risk_pct_snapshot: Decimal,
    #[default]
    pub realized_pnl: Decimal,
    #[default]
    pub total_fee_usdt: Decimal,
    #[default]
    pub net_roi_pct: Decimal,
    pub exit_reason: Option<String>,
    pub approval_expires_at: Timestamp,
    pub opened_at: Option<Timestamp>,
    pub closed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub signal: BelongsTo<Signal>,
    #[belongs_to]
    pub exchange_account: BelongsTo<ExchangeAccount>,
    #[belongs_to]
    pub instrument: BelongsTo<Instrument>,
    #[has_many(foreign_key = "trade_id")]
    pub targets: HasMany<TradeTarget>,
    #[has_many(foreign_key = "trade_id")]
    pub orders: HasMany<Order>,
    #[has_many(foreign_key = "trade_id")]
    pub fills: HasMany<OrderFill>,
}

pub struct TradePolicy;

#[policy]
impl TradePolicy {
    pub fn view(user: &User, trade: &Trade) -> Access {
        Self::owns(user, trade)
    }

    pub fn update(user: &User, trade: &Trade) -> Access {
        Self::owns(user, trade)
    }

    pub fn delete(user: &User, trade: &Trade) -> Access {
        Self::owns(user, trade)
    }
}

impl TradePolicy {
    fn owns(user: &User, trade: &Trade) -> Access {
        if trade.user_id == user.id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

#[factory(Trade)]
pub struct TradeFactory;

impl TradeFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Trade> {
        let stop_loss = "93000.00".parse::<Decimal>().expect("valid stop_loss");

        create!(Trade {
            id: Uuid::new_v4(),
            user: User::factory(),
            signal: Signal::factory(),
            exchange_account: ExchangeAccount::factory(),
            instrument: Instrument::factory(),
            side: "LONG",
            position_mode: "ONE_WAY",
            margin_mode: "CROSSED",
            leverage: 10_i32,
            status: "PENDING_APPROVAL",
            planned_entry: "95000.00".parse::<Decimal>().expect("valid planned_entry"),
            stop_loss: stop_loss.clone(),
            current_stop_loss: stop_loss,
            risk_pct_snapshot: "2.00".parse::<Decimal>().expect("valid risk_pct_snapshot"),
            approval_expires_at: laravel::now(),
        })
    }
}

#[model(table = "trade_targets")]
pub struct TradeTarget {
    #[key]
    pub id: Uuid,
    pub trade_id: Uuid,
    pub target_index: i16,
    pub target_price: Decimal,
    pub allocation_pct: Decimal,
    #[default]
    pub planned_qty: Decimal,
    #[default]
    pub executed_qty: Decimal,
    pub avg_fill_price: Option<Decimal>,
    #[default]
    pub status: String,
    #[default]
    pub sl_action_on_hit: String,
    pub hit_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "trade_id")]
    pub trade: BelongsTo<Trade>,
    #[has_many(foreign_key = "target_id")]
    pub orders: HasMany<Order>,
}

#[model(table = "orders")]
pub struct Order {
    #[key]
    pub id: Uuid,
    pub trade_id: Uuid,
    pub user_id: u64,
    pub target_id: Option<Uuid>,
    pub parent_algo_order_id: Option<Uuid>,
    #[default]
    pub order_category: String,
    pub exchange_order_id: Option<String>,
    pub exchange_algo_id: Option<String>,
    pub client_order_id: String,
    pub order_type: String,
    pub purpose: String,
    pub side: String,
    #[default]
    pub position_side: String,
    #[default]
    pub working_type: Option<String>,
    pub price: Option<Decimal>,
    pub trigger_price: Option<Decimal>,
    pub activate_price: Option<Decimal>,
    pub callback_rate: Option<Decimal>,
    pub quantity: Decimal,
    #[default]
    pub executed_quantity: Decimal,
    pub avg_fill_price: Option<Decimal>,
    #[default]
    pub status: String,
    #[default]
    pub reduce_only: bool,
    #[default]
    pub close_position: bool,
    #[default]
    pub raw_exchange_response: serde_json::Value,
    pub executed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub trade: BelongsTo<Trade>,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "target_id")]
    pub target: BelongsTo<Option<TradeTarget>>,
    #[belongs_to(foreign_key = "parent_algo_order_id")]
    pub parent_algo_order: BelongsTo<Option<Order>>,
    #[has_many(foreign_key = "order_id")]
    pub fills: HasMany<OrderFill>,
}

#[model(table = "order_fills")]
pub struct OrderFill {
    #[key]
    pub id: Uuid,
    pub order_id: Uuid,
    pub trade_id: Uuid,
    pub exchange_trade_id: String,
    pub price: Decimal,
    pub quantity: Decimal,
    pub quote_qty: Decimal,
    #[default]
    pub commission: Decimal,
    pub commission_asset: String,
    #[default]
    pub commission_usdt: Decimal,
    #[default]
    pub realized_pnl: Decimal,
    #[default]
    pub is_maker: bool,
    pub filled_at: Timestamp,
    pub created_at: Timestamp,

    #[belongs_to]
    pub order: BelongsTo<Order>,
    #[belongs_to]
    pub trade: BelongsTo<Trade>,
}
