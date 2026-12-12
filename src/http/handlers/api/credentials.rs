use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::{Valid, invalid};
use serde_json::json;

use crate::actions::credentials::{self, CredentialActionError};
use crate::http::envelope::{ApiErrorDetail, ApiResponse};
use crate::http::handlers::credentials::CreateCredentialRequest;
use crate::http::middleware::TraceId;
use crate::models::User;

pub async fn index(Authenticated(user): Authenticated<User>, trace_id: TraceId) -> laravel::Result<Response> {
    let accounts = credentials::list_for_user(user.id).await?;

    Ok(ApiResponse::ok(
        json!({
            "exchange_accounts": accounts,
        }),
        trace_id.0,
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Valid(form): Valid<CreateCredentialRequest>,
) -> laravel::Result<Response> {
    match credentials::create_credential(&user, form.into()).await {
        Ok(account) => Ok(ApiResponse::created(
            json!({
                "exchange_account": account,
            }),
            trace_id.0,
        )),
        Err(CredentialActionError::UnsupportedExchange(code)) => Ok(ApiResponse::error(
            StatusCode::BAD_REQUEST,
            "EXCHANGE_PROVIDER_UNSUPPORTED",
            format!("Exchange provider `{code}` is not supported or currently inactive."),
            vec![ApiErrorDetail::new(
                Some("exchange_code"),
                Some("EXCHANGE_PROVIDER_UNSUPPORTED"),
                "Unsupported or inactive exchange provider.",
            )],
            trace_id.0,
        )),
        Err(CredentialActionError::PassphraseRequired) => {
            invalid!(passphrase => "API passphrase is required for this exchange.");
        }
        Err(CredentialActionError::WithdrawalPermissionNotAllowed) => Ok(ApiResponse::error(
            StatusCode::FORBIDDEN,
            "WITHDRAWAL_PERMISSION_NOT_ALLOWED",
            "API key has withdrawal permissions enabled. Only trade-only non-custodial keys are allowed.",
            vec![ApiErrorDetail::new(
                Some("api_key"),
                Some("WITHDRAWAL_PERMISSION_NOT_ALLOWED"),
                "Withdrawal permission must be disabled on your exchange API key.",
            )],
            trace_id.0,
        )),
        Err(CredentialActionError::TradingPermissionMissing) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "TRADING_PERMISSION_MISSING",
            "API key does not have required trading and futures permissions enabled.",
            vec![ApiErrorDetail::new(
                Some("api_key"),
                Some("TRADING_PERMISSION_MISSING"),
                "Enable futures trading permissions on your exchange API key.",
            )],
            trace_id.0,
        )),
        Err(CredentialActionError::AuthenticationFailed) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "EXCHANGE_AUTHENTICATION_FAILED",
            "Exchange API authentication failed. Please verify your API key, secret, and passphrase.",
            vec![ApiErrorDetail::new(
                Some("api_key"),
                Some("EXCHANGE_AUTHENTICATION_FAILED"),
                "Exchange rejected the submitted API credentials.",
            )],
            trace_id.0,
        )),
        Err(CredentialActionError::UpstreamError(message)) => Ok(ApiResponse::error(
            StatusCode::BAD_GATEWAY,
            "EXCHANGE_UPSTREAM_ERROR",
            message,
            vec![],
            trace_id.0,
        )),
        Err(CredentialActionError::Vault(err)) => Err(laravel::Error::new(500, err)),
        Err(CredentialActionError::Internal(err)) => Err(err),
    }
}

pub async fn set_default(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    let account = credentials::set_default(&user, id).await?;

    Ok(ApiResponse::ok(
        json!({
            "exchange_account": account,
        }),
        trace_id.0,
    ))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    credentials::shred_credential(&user, id).await?;

    Ok(ApiResponse::ok(
        json!({
            "deleted": true,
            "id": id,
        }),
        trace_id.0,
    ))
}
