use laravel::auth::Auth;
use laravel::inertia::{self, props};
use laravel::prelude::*;

use crate::http::handlers::dashboard;
use crate::models::User;

pub async fn show(auth: Auth<User>) -> laravel::Result<Response> {
    if auth.check().await? {
        return Ok(Redirect::route(dashboard::index, ()).into_response());
    }

    Ok(inertia::render("Welcome", props! { laravelVersion => laravel::VERSION }).into_response())
}
