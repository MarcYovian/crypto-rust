use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;

use crate::models::User;

#[model(table = "user_trading_profiles")]
pub struct UserTradingProfile {
    #[key]
    pub user_id: u64,
    #[default]
    pub risk_per_trade_pct: Decimal,
    #[default]
    pub risk_sizing_mode: String,
    pub risk_balance_step: Option<Decimal>,
    #[default]
    pub daily_loss_limit_pct: Decimal,
    #[default]
    pub default_leverage: i32,
    #[default]
    pub max_concurrent_trades: i32,
    #[default]
    pub max_fomo_deviation_pct: Decimal,
    #[default]
    pub default_tp_allocations: serde_json::Value,
    #[default]
    pub is_bot_paused: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct UserTradingProfilePolicy;

#[policy]
impl UserTradingProfilePolicy {
    pub fn view(user: &User, profile: &UserTradingProfile) -> Access {
        Self::owns(user, profile)
    }

    pub fn update(user: &User, profile: &UserTradingProfile) -> Access {
        Self::owns(user, profile)
    }

    pub fn delete(user: &User, profile: &UserTradingProfile) -> Access {
        Self::owns(user, profile)
    }
}

impl UserTradingProfilePolicy {
    fn owns(user: &User, profile: &UserTradingProfile) -> Access {
        if profile.user_id == user.id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

#[factory(UserTradingProfile)]
pub struct UserTradingProfileFactory;

impl UserTradingProfileFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<UserTradingProfile> {
        create!(UserTradingProfile {
            user: User::factory(),
            risk_per_trade_pct: "2.00".parse::<Decimal>().expect("valid risk_per_trade_pct"),
            risk_sizing_mode: "PERCENT",
            risk_balance_step: None::<Decimal>,
            daily_loss_limit_pct: "5.00".parse::<Decimal>().expect("valid daily_loss_limit_pct"),
            default_leverage: 10,
            max_concurrent_trades: 3,
            max_fomo_deviation_pct: "1.50".parse::<Decimal>().expect("valid max_fomo_deviation_pct"),
            default_tp_allocations: serde_json::from_str::<serde_json::Value>("[50.00, 30.00, 20.00]")
                .expect("valid default_tp_allocations"),
            is_bot_paused: false,
        })
    }

    pub fn paused(self) -> Self {
        self.state(|profile, _| profile.is_bot_paused(true))
    }

    pub fn step_mode(self, step: Decimal) -> Self {
        self.state(move |profile, _| {
            profile
                .risk_sizing_mode("STEP")
                .risk_balance_step(Some(step.clone()))
        })
    }
}
