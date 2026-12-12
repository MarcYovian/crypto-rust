use laravel::auth::{Auth, Authenticated};
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::Valid;

use crate::actions::{settings, telegram};
use crate::models::User;

#[laravel::input]
#[derive(Debug)]
#[validate(authenticated)]
pub struct UpdateProfileRequest {
    #[validate(required, min_length(2), max_length(100))]
    pub name: String,

    #[transform(lowercase)]
    #[validate(bail, required, email, max_length(255), unique(User::email, ignore = user))]
    pub email: String,
}

#[laravel::input]
#[derive(Debug)]
#[validate(authenticated)]
pub struct UpdatePasswordRequest {
    #[validate(required, current_password)]
    pub current_password: Password,

    #[validate(required, min_length(8), max_length(128), confirmed, different(current_password))]
    pub password: Password,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let telegram_identity = telegram::get_identity_summary_for_user(user.id).await?;

    Ok(inertia::render(
        "Profile/Index",
        props! {
            telegram_identity => telegram_identity,
        },
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<UpdateProfileRequest>,
) -> laravel::Result<Redirect> {
    settings::update_user_profile(user, form.name, form.email).await?;

    Ok(Redirect::back().with("success", "Profile updated successfully."))
}

pub async fn update_password(auth: Auth<User>, Valid(form): Valid<UpdatePasswordRequest>) -> laravel::Result<Redirect> {
    auth.update_password(&form.password).await?;

    Ok(Redirect::back().with("success", "Password updated successfully."))
}

pub async fn create_telegram_link_token(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    let token = telegram::generate_linking_token(user.id).await?;

    Ok(Redirect::route(index, ())
        .with("telegram_link_token", token.token)
        .with(
            "success",
            "Telegram linking token generated. Send /start <token> to the bot within 10 minutes.",
        ))
}

pub async fn unlink_telegram(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    telegram::unlink_telegram(&user).await?;

    Ok(Redirect::route(index, ()).with("success", "Telegram account unlinked successfully."))
}
