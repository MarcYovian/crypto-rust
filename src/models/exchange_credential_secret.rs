use laravel::model::{BelongsTo, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::ExchangeAccount;

#[model(table = "exchange_credential_secrets")]
pub struct ExchangeCredentialSecret {
    #[key]
    #[serde(skip)]
    pub exchange_account_id: Uuid,
    #[serde(skip)]
    pub api_key_masked: String,
    #[serde(skip)]
    pub encrypted_api_key: String,
    #[serde(skip)]
    pub encrypted_api_secret: String,
    #[serde(skip)]
    pub encrypted_passphrase: Option<String>,
    #[serde(skip)]
    pub api_key_iv: String,
    #[serde(skip)]
    pub api_secret_iv: String,
    #[serde(skip)]
    pub passphrase_iv: Option<String>,
    #[serde(skip)]
    pub api_key_auth_tag: String,
    #[serde(skip)]
    pub api_secret_auth_tag: String,
    #[serde(skip)]
    pub passphrase_auth_tag: Option<String>,
    #[serde(skip)]
    pub key_salt: String,
    #[serde(skip)]
    #[default]
    pub encryption_version: i16,
    #[serde(skip)]
    pub created_at: Timestamp,
    #[serde(skip)]
    pub updated_at: Timestamp,

    #[belongs_to]
    #[serde(skip)]
    pub exchange_account: BelongsTo<ExchangeAccount>,
}
