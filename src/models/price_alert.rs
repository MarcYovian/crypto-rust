use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::numeric::Decimal;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::{Instrument, User};

#[model(table = "price_alerts")]
pub struct PriceAlert {
    #[key]
    pub id: Uuid,
    pub user_id: u64,
    pub instrument_id: i32,
    pub condition: String,
    pub target_price: Decimal,
    #[default]
    pub message: String,
    #[default]
    pub is_active: bool,
    #[default]
    pub is_repeating: bool,
    #[default]
    pub notify_telegram: bool,
    pub triggered_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub instrument: BelongsTo<Instrument>,
}

pub struct PriceAlertPolicy;

#[policy]
impl PriceAlertPolicy {
    pub fn view(user: &User, alert: &PriceAlert) -> Access {
        Self::owns(user, alert)
    }

    pub fn update(user: &User, alert: &PriceAlert) -> Access {
        Self::owns(user, alert)
    }

    pub fn delete(user: &User, alert: &PriceAlert) -> Access {
        Self::owns(user, alert)
    }
}

impl PriceAlertPolicy {
    fn owns(user: &User, alert: &PriceAlert) -> Access {
        if alert.user_id == user.id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

#[factory(PriceAlert)]
pub struct PriceAlertFactory;

impl PriceAlertFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<PriceAlert> {
        create!(PriceAlert {
            user: User::factory(),
            instrument: Instrument::factory(),
            condition: "crossing_up",
            target_price: "95000.00".parse::<Decimal>().expect("valid target_price"),
            message: "Price alert triggered",
            is_active: true,
            is_repeating: false,
            notify_telegram: true,
        })
    }

    pub fn inactive(self) -> Self {
        self.state(|alert, _| alert.is_active(false))
    }

    pub fn repeating(self) -> Self {
        self.state(|alert, _| alert.is_repeating(true))
    }
}
