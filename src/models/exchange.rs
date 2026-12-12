use laravel::model::{HasMany, model};
use laravel::time::Timestamp;

use crate::models::ExchangeAccount;

#[model]
pub struct Exchange {
    pub id: i16,
    pub code: String,
    pub name: String,
    pub market_type: String,
    #[default]
    pub requires_passphrase: bool,
    #[default]
    pub is_active: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub accounts: HasMany<ExchangeAccount>,
}
