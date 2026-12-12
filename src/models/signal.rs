use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::numeric::Decimal;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::{Exchange, Instrument, User};

#[model(table = "instrument_aliases")]
pub struct InstrumentAlias {
    pub id: i64,
    pub exchange_id: i16,
    pub instrument_id: i32,
    pub alias: String,
    #[default]
    pub source: String,
    #[default]
    pub is_active: bool,
    pub created_at: Timestamp,

    #[belongs_to]
    pub exchange: BelongsTo<Exchange>,
    #[belongs_to]
    pub instrument: BelongsTo<Instrument>,
}

#[model(table = "signals")]
pub struct Signal {
    #[key]
    pub id: Uuid,
    pub user_id: u64,
    pub exchange_id: i16,
    pub instrument_id: Option<i32>,
    pub raw_symbol: String,
    pub raw_message: String,
    pub channel_source: Option<String>,
    pub side: String,
    pub entry_min: Option<Decimal>,
    pub entry_max: Option<Decimal>,
    pub entry_target: Decimal,
    pub stop_loss: Decimal,
    pub leverage: i32,
    #[default]
    pub confidence_score: i32,
    pub validation_status: String,
    pub rejection_reason: Option<String>,
    pub live_price_at_parse: Option<Decimal>,
    pub price_deviation_pct: Option<Decimal>,
    pub proposed_order_type: String,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub exchange: BelongsTo<Exchange>,
    #[belongs_to]
    pub instrument: BelongsTo<Option<Instrument>>,
    #[has_many(foreign_key = "signal_id")]
    pub targets: HasMany<SignalTarget>,
}

pub struct SignalPolicy;

#[policy]
impl SignalPolicy {
    pub fn view(user: &User, signal: &Signal) -> Access {
        Self::owns(user, signal)
    }

    pub fn update(user: &User, signal: &Signal) -> Access {
        Self::owns(user, signal)
    }

    pub fn delete(user: &User, signal: &Signal) -> Access {
        Self::owns(user, signal)
    }
}

impl SignalPolicy {
    fn owns(user: &User, signal: &Signal) -> Access {
        if signal.user_id == user.id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

#[factory(Signal)]
pub struct SignalFactory;

impl SignalFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Signal> {
        create!(Signal {
            user: User::factory(),
            exchange_id: 2_i16,
            instrument: Instrument::factory(),
            raw_symbol: "BTCUSDT",
            raw_message: "BTCUSDT LONG\nEntry: 95000\nSL: 93000\nTP1: 97000\nTP2: 99000\nTP3: 101000",
            side: "LONG",
            entry_target: "95000.00".parse::<Decimal>().expect("valid entry_target"),
            stop_loss: "93000.00".parse::<Decimal>().expect("valid stop_loss"),
            leverage: 10_i32,
            confidence_score: 80_i32,
            validation_status: "VALID",
            proposed_order_type: "LIMIT",
        })
    }

    pub fn short(self) -> Self {
        self.state(|signal, _| {
            signal
                .side("SHORT")
                .stop_loss("97000.00".parse::<Decimal>().expect("valid stop_loss"))
        })
    }

    pub fn rejected(self, reason: impl Into<String>) -> Self {
        let reason = reason.into();
        self.state(move |signal, _| signal.validation_status("REJECTED").rejection_reason(reason.clone()))
    }
}

#[model(table = "signal_targets")]
pub struct SignalTarget {
    #[key]
    pub id: Uuid,
    pub signal_id: Uuid,
    pub target_index: i16,
    pub target_price: Decimal,
    pub allocation_pct: Decimal,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "signal_id")]
    pub signal: BelongsTo<Signal>,
}
