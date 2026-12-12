use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};

use crate::actions::{instruments, layouts};
use crate::models::User;

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let instruments = instruments::list_active(None).await?;
    let layouts = layouts::list_for_user(user.id).await?;

    Ok(inertia::render(
        "Chart/Index",
        props! {
            instruments,
            layouts,
        },
    ))
}
