use laravel::db;
use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde_json::json;

use crate::models::{SafeUser, User};

#[derive(Clone, Debug, serde::Serialize, db::FromRow)]
pub struct RiskBannerDto {
    pub is_bot_paused: bool,
    pub locked_accounts_count: i64,
}

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let auth_user = request.user::<User>().await?;
        let risk_banner = match auth_user.as_ref() {
            Some(user) => {
                let uid = i64::try_from(user.id).map_err(|_| laravel::Error::msg("invalid user_id"))?;
                db::query!(
                    "SELECT
                        COALESCE((SELECT is_bot_paused FROM user_trading_profiles WHERE user_id = {uid}), FALSE) AS is_bot_paused,
                        (SELECT COUNT(*)::bigint FROM exchange_accounts WHERE user_id = {uid} AND is_active = TRUE AND circuit_breaker_status = 'LOCKED') AS locked_accounts_count"
                )
                .select_one_as::<RiskBannerDto>()
                .await?
            }
            None => None,
        };
        let user = auth_user.map(SafeUser::from);
        let session = request.session().ok();
        let status = session.and_then(|s| s.get::<String>("status"));
        let success = session.and_then(|s| s.get::<String>("success"));
        let error = session.and_then(|s| s.get::<String>("error"));
        let telegram_link_token = session.and_then(|s| s.get::<String>("telegram_link_token"));

        Ok(props! {
            name => laravel::config().app.name.clone(),
            auth => json!({
                "user": user,
            }),
            status => status.clone(),
            flash => json!({
                "status": status,
                "success": success,
                "error": error,
                "telegram_link_token": telegram_link_token,
            }),
            risk_banner => risk_banner,
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
