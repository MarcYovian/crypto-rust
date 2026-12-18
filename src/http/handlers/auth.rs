use laravel::auth::Auth;
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page};
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::time::ToSpan;
use laravel::validation::{Valid, ValidRequest, Validate, invalid};
use serde::Deserialize;

use crate::http::handlers::dashboard;
use crate::models::{User, UserTradingProfile};

const MAX_LOGIN_ATTEMPTS_PER_MINUTE: u32 = 5;
const MAX_LOGIN_ATTEMPTS_PER_EMAIL_WINDOW: u32 = 20;

#[derive(Debug, Deserialize, Validate)]
#[validate(anyone)]
pub struct LoginRequest {
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    pub email: String,

    #[validate(required, min_length(8), max_length(128))]
    pub password: Password,

    #[serde(default)]
    pub remember: bool,
}

#[derive(Debug, Deserialize, Validate)]
#[validate(anyone)]
pub struct RegisterRequest {
    #[validate(required, min_length(2), max_length(100))]
    pub name: String,

    #[transform(lowercase)]
    #[validate(bail, required, email, max_length(255), unique(User::email))]
    pub email: String,

    #[validate(required, min_length(8), max_length(128), confirmed)]
    pub password: Password,
}

#[laravel::auth::page(login)]
pub async fn show_login() -> Page {
    inertia::render("Auth/Login", ())
}

pub async fn show_register() -> Page {
    inertia::render("Auth/Register", ())
}

pub async fn login(auth: Auth<User>, input: ValidRequest<LoginRequest>) -> laravel::Result<Redirect> {
    let client_ip = input.request().ip();
    let throttle_key = format!("login:{}|{}", input.email, client_ip);
    let email_throttle_key = format!("login_email:{}", input.email);
    let limit = Limit::per_minute(MAX_LOGIN_ATTEMPTS_PER_MINUTE);
    let email_limit = Limit::per(MAX_LOGIN_ATTEMPTS_PER_EMAIL_WINDOW, 15.minutes());

    rate_limit::check(&throttle_key, limit).await??;
    rate_limit::check(&email_throttle_key, email_limit).await??;

    let Some(user) = auth.validate(&input.email, &input.password).await? else {
        rate_limit::hit(&throttle_key, limit).await?;
        rate_limit::hit(&email_throttle_key, email_limit).await?;
        invalid!(email => "These credentials do not match our records.");
    };

    if !user.is_active {
        laravel::abort!(403, "This account has been deactivated.");
    }

    rate_limit::clear(&throttle_key).await?;
    rate_limit::clear(&email_throttle_key).await?;
    auth.login(&user).remember(input.remember).await?;

    Ok(Redirect::intended(dashboard::index, ()))
}

pub async fn register(auth: Auth<User>, Valid(form): Valid<RegisterRequest>) -> laravel::Result<Redirect> {
    let risk_per_trade_pct = "2.00".parse::<Decimal>()?;
    let daily_loss_limit_pct = "5.00".parse::<Decimal>()?;
    let max_fomo_deviation_pct = "1.50".parse::<Decimal>()?;
    let default_tp_allocations = serde_json::from_str::<serde_json::Value>("[50.00, 30.00, 20.00]")?;
    let password_hash = laravel::hash::make(&form.password).await?;

    let user = match db::transaction(async |_| {
        let user = User::create()
            .name(form.name.trim().to_owned())
            .email(Some(form.email.clone()))
            .password(Some(password_hash.clone()))
            .is_active(true)
            .await?;

        UserTradingProfile::create()
            .user_id(user.id)
            .risk_per_trade_pct(risk_per_trade_pct)
            .daily_loss_limit_pct(daily_loss_limit_pct)
            .default_leverage(10)
            .max_concurrent_trades(3)
            .max_fomo_deviation_pct(max_fomo_deviation_pct)
            .default_tp_allocations(default_tp_allocations.clone())
            .is_bot_paused(false)
            .await?;

        Ok::<_, laravel::Error>(user)
    })
    .await
    {
        Ok(user) => user,
        Err(err) if db::is_unique_violation(&err) => {
            invalid!(email => "The email has already been taken.");
        }
        Err(err) => return Err(err),
    };

    auth.login(&user).await?;

    Ok(Redirect::route(dashboard::index, ()).with("success", "Account created successfully."))
}

pub async fn logout(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia.clear_history();

    Ok(Redirect::route(show_login, ()).with("status", "You have been logged out."))
}
