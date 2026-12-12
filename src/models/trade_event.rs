use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::{ExchangeAccount, User};

#[model(table = "trade_events")]
pub struct TradeEvent {
    #[key]
    pub id: Uuid,
    pub user_id: u64,
    pub exchange_account_id: Option<Uuid>,
    pub trade_id: Option<Uuid>,
    pub event_type: String,
    #[default]
    pub payload: serde_json::Value,
    pub created_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub exchange_account: BelongsTo<Option<ExchangeAccount>>,
}

pub struct TradeEventPolicy;

#[policy]
impl TradeEventPolicy {
    pub fn view(user: &User, event: &TradeEvent) -> Access {
        if event.user_id == user.id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}
