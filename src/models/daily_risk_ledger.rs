use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, model};
use laravel::numeric::Decimal;
use laravel::str::Uuid;
use laravel::time::{Timestamp, civil::Date};

use crate::models::{ExchangeAccount, User};

#[model(table = "daily_risk_ledgers")]
pub struct DailyRiskLedger {
    #[key]
    pub id: Uuid,
    pub user_id: u64,
    pub exchange_account_id: Uuid,
    pub trade_date: Date,
    pub starting_equity: Decimal,
    pub current_equity: Decimal,
    #[default]
    pub cumulative_realized_loss: Decimal,
    #[default]
    pub circuit_breaker_triggered: bool,
    pub triggered_at: Option<Timestamp>,
    pub reset_at: Option<Timestamp>,
    pub reset_reason: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub exchange_account: BelongsTo<ExchangeAccount>,
}

pub struct DailyRiskLedgerPolicy;

#[policy]
impl DailyRiskLedgerPolicy {
    pub fn view(user: &User, ledger: &DailyRiskLedger) -> Access {
        Self::owns(user, ledger)
    }

    pub fn update(user: &User, ledger: &DailyRiskLedger) -> Access {
        Self::owns(user, ledger)
    }
}

impl DailyRiskLedgerPolicy {
    fn owns(user: &User, ledger: &DailyRiskLedger) -> Access {
        if ledger.user_id == user.id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}
