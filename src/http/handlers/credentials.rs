use std::fmt;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::{Valid, invalid};

use crate::actions::credentials::{self, CreateCredentialInput, CredentialActionError};
use crate::models::User;
use crate::services::crypto_vault::SecretString;

#[laravel::input]
#[validate(authenticated)]
pub struct CreateCredentialRequest {
    #[transform(uppercase)]
    #[validate(required, max_length(32))]
    pub exchange_code: String,

    #[validate(required, min_length(1), max_length(64))]
    pub label: String,

    #[serde(default)]
    pub is_testnet: bool,

    #[serde(default)]
    pub is_default: bool,

    #[validate(required, min_length(1), max_length(256))]
    pub api_key: String,

    #[validate(required, min_length(1), max_length(256))]
    pub api_secret: String,

    #[validate(max_length(256))]
    pub passphrase: Option<String>,
}

impl fmt::Debug for CreateCredentialRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CreateCredentialRequest")
            .field("exchange_code", &self.exchange_code)
            .field("label", &self.label)
            .field("is_testnet", &self.is_testnet)
            .field("is_default", &self.is_default)
            .field("api_key", &"[REDACTED]")
            .field("api_secret", &"[REDACTED]")
            .field("passphrase", &self.passphrase.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

impl From<CreateCredentialRequest> for CreateCredentialInput {
    fn from(req: CreateCredentialRequest) -> Self {
        Self {
            exchange_code: req.exchange_code,
            label: req.label,
            is_testnet: req.is_testnet,
            is_default: req.is_default,
            api_key: SecretString::new(req.api_key),
            api_secret: SecretString::new(req.api_secret),
            passphrase: req.passphrase.map(SecretString::new),
        }
    }
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let accounts = credentials::list_for_user(user.id).await?;
    let exchanges = credentials::list_active_exchanges().await?;

    Ok(inertia::render(
        "Credentials/Index",
        props! {
            accounts,
            exchanges,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<CreateCredentialRequest>,
) -> laravel::Result<Redirect> {
    match credentials::create_credential(&user, form.into()).await {
        Ok(_) => Ok(Redirect::back().with(
            "success",
            "Exchange API credentials verified and stored in encrypted vault.",
        )),
        Err(CredentialActionError::UnsupportedExchange(code)) => {
            invalid!(exchange_code => format!("Exchange `{code}` is not supported or currently inactive."));
        }
        Err(CredentialActionError::PassphraseRequired) => {
            invalid!(passphrase => "API passphrase is required for this exchange.");
        }
        Err(CredentialActionError::WithdrawalPermissionNotAllowed) => {
            invalid!(
                api_key => "API key must NOT have withdrawal permissions enabled.",
                error => "Withdrawal permission detected and rejected (WITHDRAWAL_PERMISSION_NOT_ALLOWED)."
            );
        }
        Err(CredentialActionError::TradingPermissionMissing) => {
            invalid!(
                api_key => "API key must have trading and futures permissions enabled.",
                error => "Required trading and futures permissions are missing on this API key."
            );
        }
        Err(CredentialActionError::AuthenticationFailed) => {
            invalid!(
                api_key => "Exchange rejected the API key, secret, or passphrase.",
                error => "Exchange API authentication failed."
            );
        }
        Err(CredentialActionError::UpstreamError(msg)) => {
            invalid!(error => format!("Exchange verification failed: {msg}"));
        }
        Err(CredentialActionError::Vault(err)) => Err(laravel::Error::new(500, err)),
        Err(CredentialActionError::Internal(err)) => Err(err),
    }
}

pub async fn set_default(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
) -> laravel::Result<Redirect> {
    credentials::set_default(&user, id).await?;

    Ok(Redirect::back().with("success", "Default exchange account updated."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Redirect> {
    credentials::shred_credential(&user, id).await?;

    Ok(Redirect::back().with("success", "Exchange API credentials permanently shredded."))
}
