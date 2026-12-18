use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::{PreventRequestForgery, Throttle};
use laravel::prelude::*;

use crate::http::handlers::{
    auth, chart, circuit_breaker_resets, credentials, dashboard, market_data, profile, risk, signals, trades, welcome,
    ws,
};

pub fn routes(route: &mut Router) {
    route.get("/", welcome::show);

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", auth::show_login);
        route.post("/login", auth::login);
        route.get("/register", auth::show_register);
        route
            .post("/register", auth::register)
            .middleware(Throttle::per_minute(5).bucket("auth-register"));
    });

    route.middleware(Authenticate).group(|route| {
        route.get("/dashboard", dashboard::index);
        route.get("/credentials", credentials::index);
        route
            .post("/credentials", credentials::store)
            .middleware(Throttle::per_minute(5).bucket("web-credentials"));
        route.post("/credentials/{id}/default", credentials::set_default);
        route.delete("/credentials/{id}", credentials::destroy);
        route.get("/risk", risk::index);
        route.put("/risk/settings", risk::update_settings);
        route.post("/risk/circuit-breaker-resets", circuit_breaker_resets::store);
        route.get("/profile", profile::index);
        route.put("/profile", profile::update);
        route
            .put("/profile/password", profile::update_password)
            .middleware(Throttle::per_minute(5).bucket("profile-password"));
        route
            .post("/profile/telegram/link-token", profile::create_telegram_link_token)
            .middleware(Throttle::per_minute(10).bucket("web-telegram-link-token"));
        route.delete("/profile/telegram", profile::unlink_telegram);
        route.post("/logout", auth::logout);
        route.get("/chart", chart::index);
        route.get("/signals", signals::index);
        route
            .post("/signals", signals::store)
            .middleware(Throttle::per_minute(20).bucket("web-signals"));
        route.get("/trades", trades::index);
        route.get("/trades/{id}", trades::show);
        route
            .post("/trades/{id}/approve", trades::approve)
            .middleware(Throttle::per_minute(15).bucket("web-trades-approve"));
        route
            .post("/trades/{id}/reject", trades::reject)
            .middleware(Throttle::per_minute(20).bucket("web-trades-reject"));
        route
            .post("/trades/{id}/emergency-close", trades::emergency_close)
            .middleware(Throttle::per_minute(15).bucket("web-trades-emergency-close"));
        route.get("/market-data", market_data::index);
        route.get("/ws", ws::connect);
    });

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
