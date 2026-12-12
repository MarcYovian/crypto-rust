use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, HasOne, IntoCreate, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::{Exchange, ExchangeCredentialSecret, User};

#[model]
pub struct ExchangeAccount {
    pub id: Uuid,
    pub user_id: u64,
    pub exchange_id: i16,
    pub label: String,
    #[default]
    pub is_testnet: bool,
    #[default]
    pub is_default: bool,
    #[default]
    pub is_active: bool,
    #[default]
    pub position_mode: String,
    #[default]
    pub multi_assets_margin: bool,
    #[default]
    pub permissions_verified: bool,
    #[default]
    pub can_trade: bool,
    #[default]
    pub can_withdraw: bool,
    pub last_verified_at: Option<Timestamp>,
    #[default]
    pub circuit_breaker_status: String,
    pub circuit_breaker_until: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub exchange: BelongsTo<Exchange>,
    #[has_one(foreign_key = "exchange_account_id")]
    #[serde(skip)]
    pub secret: HasOne<Option<ExchangeCredentialSecret>>,
}

pub struct ExchangeAccountPolicy;

#[policy]
impl ExchangeAccountPolicy {
    pub fn view(user: &User, account: &ExchangeAccount) -> Access {
        Self::owns(user, account)
    }

    pub fn update(user: &User, account: &ExchangeAccount) -> Access {
        Self::owns(user, account)
    }

    pub fn delete(user: &User, account: &ExchangeAccount) -> Access {
        Self::owns(user, account)
    }
}

impl ExchangeAccountPolicy {
    fn owns(user: &User, account: &ExchangeAccount) -> Access {
        if account.user_id == user.id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

#[factory(ExchangeAccount)]
pub struct ExchangeAccountFactory;

impl ExchangeAccountFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<ExchangeAccount> {
        create!(ExchangeAccount {
            user: User::factory(),
            exchange_id: 2_i16,
            label: format!("Account {}", fake.unique().number(1000..9999)),
            is_testnet: false,
            is_default: false,
            is_active: true,
            position_mode: "ONE_WAY",
            multi_assets_margin: false,
            permissions_verified: true,
            can_trade: true,
            can_withdraw: false,
            circuit_breaker_status: "NORMAL",
        })
    }

    pub fn default_account(self) -> Self {
        self.state(|account, _| account.is_default(true))
    }

    pub fn testnet(self) -> Self {
        self.state(|account, _| account.is_testnet(true))
    }

    pub fn locked(self, until: Timestamp) -> Self {
        self.state(move |account, _| account.circuit_breaker_status("LOCKED").circuit_breaker_until(until))
    }
}
