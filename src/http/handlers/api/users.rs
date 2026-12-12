use laravel::auth::{Auth, Authenticated};
use laravel::prelude::*;
use laravel::validation::Valid;
use serde_json::json;

use crate::actions::{credentials, risk, settings, telegram};
use crate::http::envelope::ApiResponse;
use crate::http::handlers::profile::{UpdatePasswordRequest, UpdateProfileRequest};
use crate::http::handlers::risk::UpdateTradingSettingsRequest;
use crate::http::middleware::TraceId;
use crate::models::{SafeUser, User, UserTradingProfile};

pub async fn me(Authenticated(user): Authenticated<User>, trace_id: TraceId) -> laravel::Result<Response> {
    let trading_profile = UserTradingProfile::find(user.id).await?;
    let telegram_identity = telegram::get_identity_summary_for_user(user.id).await?;
    let exchange_accounts = credentials::list_for_user(user.id).await?;

    Ok(ApiResponse::ok(
        json!({
            "user": SafeUser::from(&user),
            "trading_profile": trading_profile,
            "telegram_identity": telegram_identity,
            "exchange_accounts": exchange_accounts,
        }),
        trace_id.0,
    ))
}

pub async fn create_telegram_link_token(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    let token = telegram::generate_linking_token(user.id).await?;

    Ok(ApiResponse::ok(token, trace_id.0))
}

pub async fn unlink_telegram(Authenticated(user): Authenticated<User>, trace_id: TraceId) -> laravel::Result<Response> {
    telegram::unlink_telegram(&user).await?;

    Ok(ApiResponse::ok(
        json!({
            "unlinked": true,
        }),
        trace_id.0,
    ))
}

pub async fn update_settings(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Valid(form): Valid<UpdateTradingSettingsRequest>,
) -> laravel::Result<Response> {
    let trading_profile = settings::update_trading_profile(&user, form.into()).await?;

    Ok(ApiResponse::ok(
        json!({
            "trading_profile": trading_profile,
        }),
        trace_id.0,
    ))
}

pub async fn update_profile(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Valid(form): Valid<UpdateProfileRequest>,
) -> laravel::Result<Response> {
    let updated_user = settings::update_user_profile(user, form.name, form.email).await?;

    Ok(ApiResponse::ok(
        json!({
            "user": SafeUser::from(&updated_user),
        }),
        trace_id.0,
    ))
}

pub async fn update_password(
    auth: Auth<User>,
    trace_id: TraceId,
    Valid(form): Valid<UpdatePasswordRequest>,
) -> laravel::Result<Response> {
    auth.update_password(&form.password).await?;

    Ok(ApiResponse::ok(
        json!({
            "message": "Password updated successfully.",
        }),
        trace_id.0,
    ))
}

#[laravel::query]
pub struct AuditLogsQuery {
    #[default = 50]
    #[validate(between(1, 200))]
    pub limit: u32,
}

pub async fn audit_logs(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Query(query): Query<AuditLogsQuery>,
) -> laravel::Result<Response> {
    let audit_logs = risk::list_audit_logs_for_user(user.id, query.limit).await?;

    Ok(ApiResponse::ok(
        json!({
            "audit_logs": audit_logs,
        }),
        trace_id.0,
    ))
}
