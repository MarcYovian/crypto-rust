use std::str::FromStr;

use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::json;

use crate::actions::risk::record_audit_event;
use crate::exchange::errors::sanitize_upstream_message;
use crate::exchange::{ConnectorRegistry, ExchangeCredentials, ExchangeError, ExchangeProvider};
use crate::models::{Exchange, ExchangeAccount, ExchangeAccountPolicy, ExchangeCredentialSecret, User};
use crate::services::crypto_vault::{CryptoVault, SecretString, VaultError};

#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct ExchangeAccountSummaryDto {
    pub id: Uuid,
    pub exchange_id: i16,
    pub exchange_code: String,
    pub exchange_name: String,
    pub label: String,
    pub is_testnet: bool,
    pub is_default: bool,
    pub is_active: bool,
    pub position_mode: String,
    pub multi_assets_margin: bool,
    pub permissions_verified: bool,
    pub can_trade: bool,
    pub can_withdraw: bool,
    pub api_key_masked: Option<String>,
    pub circuit_breaker_status: String,
    pub circuit_breaker_until: Option<Timestamp>,
    pub last_verified_at: Option<Timestamp>,
}

pub struct CreateCredentialInput {
    pub exchange_code: String,
    pub label: String,
    pub is_testnet: bool,
    pub is_default: bool,
    pub api_key: SecretString,
    pub api_secret: SecretString,
    pub passphrase: Option<SecretString>,
}

#[derive(Debug, thiserror::Error)]
pub enum CredentialActionError {
    #[error("Exchange provider `{0}` is not supported or currently inactive.")]
    UnsupportedExchange(String),

    #[error("API passphrase is required for this exchange.")]
    PassphraseRequired,

    #[error("API key has withdrawal permissions enabled. Only trade-only non-custodial keys are allowed.")]
    WithdrawalPermissionNotAllowed,

    #[error("API key must have futures and trading permissions enabled.")]
    TradingPermissionMissing,

    #[error("Exchange API authentication failed. Please check your API key, secret, and passphrase.")]
    AuthenticationFailed,

    #[error("Upstream exchange verification failed: {0}")]
    UpstreamError(String),

    #[error("Vault encryption failed: {0}")]
    Vault(#[from] VaultError),

    #[error("{0}")]
    Internal(laravel::Error),
}

impl From<laravel::Error> for CredentialActionError {
    fn from(err: laravel::Error) -> Self {
        Self::Internal(err)
    }
}

pub async fn list_active_exchanges() -> laravel::Result<Vec<Exchange>> {
    Exchange::query()
        .filter(Exchange::is_active.eq(true))
        .order_by(Exchange::id.asc())
        .get()
        .await
}

pub async fn list_for_user(user_id: u64) -> laravel::Result<Vec<ExchangeAccountSummaryDto>> {
    let uid = i64::try_from(user_id).map_err(|_| laravel::Error::msg("invalid user_id"))?;

    db::query!(
        "SELECT
            ea.id,
            ea.exchange_id,
            ex.code AS exchange_code,
            ex.name AS exchange_name,
            ea.label,
            ea.is_testnet,
            ea.is_default,
            ea.is_active,
            ea.position_mode,
            ea.multi_assets_margin,
            ea.permissions_verified,
            ea.can_trade,
            ea.can_withdraw,
            ecs.api_key_masked,
            ea.circuit_breaker_status,
            ea.circuit_breaker_until,
            ea.last_verified_at
        FROM exchange_accounts ea
        JOIN exchanges ex ON ex.id = ea.exchange_id
        LEFT JOIN exchange_credential_secrets ecs ON ecs.exchange_account_id = ea.id
        WHERE ea.user_id = {uid}
        ORDER BY ea.is_default DESC, ea.created_at ASC, ea.id ASC"
    )
    .select_as::<ExchangeAccountSummaryDto>()
    .await
}

pub async fn find_summary_for_user(
    user_id: u64,
    account_id: Uuid,
) -> laravel::Result<Option<ExchangeAccountSummaryDto>> {
    let uid = i64::try_from(user_id).map_err(|_| laravel::Error::msg("invalid user_id"))?;

    db::query!(
        "SELECT
            ea.id,
            ea.exchange_id,
            ex.code AS exchange_code,
            ex.name AS exchange_name,
            ea.label,
            ea.is_testnet,
            ea.is_default,
            ea.is_active,
            ea.position_mode,
            ea.multi_assets_margin,
            ea.permissions_verified,
            ea.can_trade,
            ea.can_withdraw,
            ecs.api_key_masked,
            ea.circuit_breaker_status,
            ea.circuit_breaker_until,
            ea.last_verified_at
        FROM exchange_accounts ea
        JOIN exchanges ex ON ex.id = ea.exchange_id
        LEFT JOIN exchange_credential_secrets ecs ON ecs.exchange_account_id = ea.id
        WHERE ea.user_id = {uid} AND ea.id = {account_id}"
    )
    .select_one_as::<ExchangeAccountSummaryDto>()
    .await
}

pub async fn create_credential(
    user: &User,
    input: CreateCredentialInput,
) -> Result<ExchangeAccountSummaryDto, CredentialActionError> {
    let exchange_code = input.exchange_code.trim().to_ascii_uppercase();
    let clean_label = input.label.trim().to_owned();

    let Some(exchange) = Exchange::first_where(Exchange::code.eq(&exchange_code)).await? else {
        return Err(CredentialActionError::UnsupportedExchange(exchange_code));
    };
    if !exchange.is_active {
        return Err(CredentialActionError::UnsupportedExchange(exchange.code));
    }

    let passphrase = input
        .passphrase
        .filter(|secret| !secret.expose_secret().trim().is_empty());

    if exchange.requires_passphrase && passphrase.is_none() {
        return Err(CredentialActionError::PassphraseRequired);
    }

    let provider = ExchangeProvider::from_str(&exchange.code)
        .map_err(|_| CredentialActionError::UnsupportedExchange(exchange.code.clone()))?;
    let credentials = ExchangeCredentials::new(input.api_key.clone(), input.api_secret.clone(), passphrase.clone());
    let connector = ConnectorRegistry::new()
        .build_authenticated(provider, input.is_testnet, credentials)
        .map_err(|_| CredentialActionError::UnsupportedExchange(exchange.code.clone()))?;

    let verification = connector
        .verify_credentials()
        .await
        .map_err(map_verify_exchange_error)?;

    if verification.enable_withdrawals {
        return Err(CredentialActionError::WithdrawalPermissionNotAllowed);
    }
    if !verification.can_trade || !verification.enable_futures {
        return Err(CredentialActionError::TradingPermissionMissing);
    }

    let encrypted =
        CryptoVault::encrypt_credentials_async(user.id, input.api_key, input.api_secret, passphrase).await?;
    let api_key_masked = encrypted.api_key_masked.clone();
    let verified_at = laravel::now().timestamp();
    let uid = i64::try_from(user.id).map_err(|_| laravel::Error::msg("invalid user_id"))?;

    let account = db::transaction(async |tx| {
        db::query!(tx, "SELECT id FROM users WHERE id = {uid} FOR UPDATE")
            .select_one()
            .await?;

        let existing_count = ExchangeAccount::query()
            .filter(ExchangeAccount::user_id.eq(user.id))
            .count()
            .await?;

        let should_be_default = input.is_default || existing_count == 0;
        if should_be_default && existing_count > 0 {
            update!(ExchangeAccount::query().filter(
                ExchangeAccount::user_id.eq(user.id) & ExchangeAccount::is_default.eq(true)
            ) {
                is_default: false,
            })
            .await?;
        }

        let account = ExchangeAccount::create()
            .user_id(user.id)
            .exchange_id(exchange.id)
            .label(clean_label.clone())
            .is_testnet(input.is_testnet)
            .is_default(should_be_default)
            .is_active(true)
            .position_mode(verification.position_mode.clone())
            .multi_assets_margin(verification.multi_assets_margin)
            .permissions_verified(true)
            .can_trade(verification.can_trade)
            .can_withdraw(false)
            .last_verified_at(verified_at)
            .circuit_breaker_status("NORMAL")
            .await?;

        let mut secret_create = ExchangeCredentialSecret::create()
            .exchange_account_id(account.id)
            .api_key_masked(encrypted.api_key_masked.clone())
            .encrypted_api_key(encrypted.encrypted_api_key.clone())
            .encrypted_api_secret(encrypted.encrypted_api_secret.clone())
            .api_key_iv(encrypted.api_key_iv.clone())
            .api_secret_iv(encrypted.api_secret_iv.clone())
            .api_key_auth_tag(encrypted.api_key_auth_tag.clone())
            .api_secret_auth_tag(encrypted.api_secret_auth_tag.clone())
            .key_salt(encrypted.key_salt.clone())
            .encryption_version(encrypted.encryption_version);

        if let (Some(ct), Some(iv), Some(tag)) = (
            encrypted.encrypted_passphrase.as_ref(),
            encrypted.passphrase_iv.as_ref(),
            encrypted.passphrase_auth_tag.as_ref(),
        ) {
            secret_create = secret_create
                .encrypted_passphrase(ct.clone())
                .passphrase_iv(iv.clone())
                .passphrase_auth_tag(tag.clone());
        }

        secret_create.await?;

        record_audit_event(
            user.id,
            Some(account.id),
            None,
            "CREDENTIAL_ADDED",
            json!({
                "exchange_code": exchange.code,
                "label": account.label,
                "is_testnet": account.is_testnet,
                "is_default": account.is_default,
                "api_key_masked": api_key_masked,
            }),
        )
        .await?;

        Ok::<_, laravel::Error>(account)
    })
    .await?;

    Ok(ExchangeAccountSummaryDto {
        id: account.id,
        exchange_id: account.exchange_id,
        exchange_code: exchange.code,
        exchange_name: exchange.name,
        label: account.label,
        is_testnet: account.is_testnet,
        is_default: account.is_default,
        is_active: account.is_active,
        position_mode: account.position_mode,
        multi_assets_margin: account.multi_assets_margin,
        permissions_verified: account.permissions_verified,
        can_trade: account.can_trade,
        can_withdraw: account.can_withdraw,
        api_key_masked: Some(api_key_masked),
        circuit_breaker_status: account.circuit_breaker_status,
        circuit_breaker_until: account.circuit_breaker_until,
        last_verified_at: account.last_verified_at,
    })
}

pub async fn set_default(user: &User, account_id: Uuid) -> laravel::Result<ExchangeAccountSummaryDto> {
    let account = ExchangeAccount::find_or_fail(account_id).await?;
    user.authorize(ExchangeAccountPolicy::update, &account).await?;

    let uid = i64::try_from(user.id).map_err(|_| laravel::Error::msg("invalid user_id"))?;

    db::transaction(async |tx| {
        db::query!(tx, "SELECT id FROM users WHERE id = {uid} FOR UPDATE")
            .select_one()
            .await?;

        update!(ExchangeAccount::query().filter(
            ExchangeAccount::user_id.eq(user.id)
                & ExchangeAccount::is_default.eq(true)
                & ExchangeAccount::id.ne(account.id)
        ) {
            is_default: false,
        })
        .await?;

        let mut current = ExchangeAccount::find_or_fail(account.id).await?;
        if !current.is_default {
            update!(current { is_default: true }).await?;
        }

        record_audit_event(
            user.id,
            Some(account.id),
            None,
            "CREDENTIAL_DEFAULT_CHANGED",
            json!({
                "exchange_account_id": account.id,
                "label": current.label,
                "is_testnet": current.is_testnet,
            }),
        )
        .await?;

        Ok::<_, laravel::Error>(())
    })
    .await?;

    find_summary_for_user(user.id, account_id).await?.or_abort(404)
}

pub async fn shred_credential(user: &User, account_id: Uuid) -> laravel::Result<()> {
    let account = ExchangeAccount::find_or_fail(account_id).await?;
    user.authorize(ExchangeAccountPolicy::delete, &account).await?;

    let uid = i64::try_from(user.id).map_err(|_| laravel::Error::msg("invalid user_id"))?;
    let was_default = account.is_default;
    let target_id = account.id;
    let exchange_code = Exchange::find(account.exchange_id)
        .await?
        .map(|ex| ex.code)
        .unwrap_or_else(|| "UNKNOWN".to_owned());
    let deleted_label = account.label.clone();
    let deleted_is_testnet = account.is_testnet;

    db::transaction(async |tx| {
        db::query!(tx, "SELECT id FROM users WHERE id = {uid} FOR UPDATE")
            .select_one()
            .await?;

        record_audit_event(
            user.id,
            Some(target_id),
            None,
            "CREDENTIAL_SHREDDED",
            json!({
                "exchange_account_id": target_id,
                "exchange_code": exchange_code,
                "label": deleted_label,
                "is_testnet": deleted_is_testnet,
            }),
        )
        .await?;

        ExchangeCredentialSecret::query()
            .filter(ExchangeCredentialSecret::exchange_account_id.eq(target_id))
            .delete()
            .await?;

        let deleted_account = ExchangeAccount::find_or_fail(target_id).await?;
        deleted_account.delete().await?;

        if was_default
            && let Some(mut next_default) = ExchangeAccount::query()
                .filter(ExchangeAccount::user_id.eq(user.id))
                .order_by(ExchangeAccount::created_at.asc())
                .first()
                .await?
        {
            update!(next_default { is_default: true }).await?;
        }

        Ok::<_, laravel::Error>(())
    })
    .await?;

    Ok(())
}

fn map_verify_exchange_error(err: ExchangeError) -> CredentialActionError {
    match err {
        ExchangeError::WithdrawalPermissionForbidden => CredentialActionError::WithdrawalPermissionNotAllowed,
        ExchangeError::TradingPermissionMissing => CredentialActionError::TradingPermissionMissing,
        ExchangeError::AuthenticationFailed => CredentialActionError::AuthenticationFailed,
        ExchangeError::UnsupportedProvider(code) => CredentialActionError::UnsupportedExchange(code),
        ExchangeError::TimestampOutOfWindow => {
            CredentialActionError::UpstreamError("Exchange server clock drift (-1021); please retry.".to_owned())
        }
        ExchangeError::RateLimited { retry_after_ms } => CredentialActionError::UpstreamError(format!(
            "Exchange rate limit exceeded; retry after {retry_after_ms} ms."
        )),
        ExchangeError::NetworkTimeoutOrTransport(_) => CredentialActionError::UpstreamError(
            "Exchange network timeout or transport error; please retry.".to_owned(),
        ),
        ExchangeError::UpstreamUnavailable(status, _) => {
            CredentialActionError::UpstreamError(format!("Exchange service unavailable (HTTP {status}); please retry."))
        }
        ExchangeError::UpstreamError(msg) => CredentialActionError::UpstreamError(sanitize_upstream_message(&msg)),
        ExchangeError::InsufficientMargin { code, message }
        | ExchangeError::ImmediateTriggerRejected { code, message }
        | ExchangeError::PositionModeConflict { code, message }
        | ExchangeError::AlgoOrderRejected { code, message } => CredentialActionError::UpstreamError(format!(
            "Exchange error ({code}): {}",
            sanitize_upstream_message(&message)
        )),
        ExchangeError::FilterViolation { field, message } => CredentialActionError::UpstreamError(format!(
            "Validation error on {field}: {}",
            sanitize_upstream_message(&message)
        )),
        ExchangeError::OrderNotFound => CredentialActionError::UpstreamError("Order not found".to_owned()),
        ExchangeError::SymbolNotFound(sym) => {
            CredentialActionError::UpstreamError(format!("Symbol not found: {}", sanitize_upstream_message(&sym)))
        }
    }
}
