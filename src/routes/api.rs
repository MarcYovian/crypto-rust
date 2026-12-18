use laravel::auth::Authenticate;
use laravel::cookie::EncryptCookies;
use laravel::http::middleware::{PreventRequestForgery, Throttle};
use laravel::prelude::*;
use laravel::session::StartSession;

use crate::http::handlers::api::{
    alerts, candles, credentials, drawings, exchange_balance, health, instruments, internal, layouts, market, risk,
    signals, trades, users, watchlists, webhooks,
};
use crate::http::middleware::{InternalTokenMiddleware, TelegramSecretMiddleware};

pub fn routes(route: &mut Router) {
    route.prefix("/v1").group(|route| {
        route.get("/health/live", health::live);
        route.get("/health/ready", health::ready);
        route.post("/webhooks/telegram", webhooks::telegram).middleware((
            TelegramSecretMiddleware,
            Throttle::per_minute(60).bucket("telegram-webhook"),
        ));
        route
            .post("/internal/stream-events", internal::stream_events)
            .middleware((
                InternalTokenMiddleware,
                Throttle::per_minute(600).bucket("internal-stream-events"),
            ));

        route
            .middleware((
                EncryptCookies::default(),
                StartSession,
                PreventRequestForgery::default(),
                Authenticate,
            ))
            .group(|route| {
                route.get("/users/me", users::me);
                route.get("/users/audit-logs", users::audit_logs);
                route.put("/users/settings", users::update_settings);
                route.put("/users/profile", users::update_profile);
                route
                    .put("/users/password", users::update_password)
                    .middleware(Throttle::per_minute(5).bucket("api-password"));
                route
                    .post("/users/telegram/link-token", users::create_telegram_link_token)
                    .middleware(Throttle::per_minute(10).bucket("api-telegram-link-token"));
                route.delete("/users/telegram", users::unlink_telegram);

                route.get("/users/credentials", credentials::index);
                route
                    .post("/users/credentials", credentials::store)
                    .middleware(Throttle::per_minute(5).bucket("api-credentials"));
                route.post("/users/credentials/{id}/default", credentials::set_default);
                route.delete("/users/credentials/{id}", credentials::destroy);
                route
                    .get("/exchanges/balance", exchange_balance::show)
                    .middleware(Throttle::per_minute(30).bucket("api-exchange-balance"));

                route.get("/risk/status", risk::status);
                route.post("/risk/reset-circuit-breaker", risk::reset_circuit_breaker);

                route
                    .post("/signals/parse", signals::parse)
                    .middleware(Throttle::per_minute(20).bucket("api-signals-parse"));
                route.get("/signals", signals::index);
                route.get("/signals/{id}", signals::show);

                route.get("/trades", trades::index);
                route.get("/trades/{id}", trades::show);
                route
                    .post("/trades/{id}/approve", trades::approve)
                    .middleware(Throttle::per_minute(15).bucket("api-trades-approve"));
                route
                    .post("/trades/{id}/reject", trades::reject)
                    .middleware(Throttle::per_minute(20).bucket("api-trades-reject"));
                route
                    .post("/trades/{id}/emergency-close", trades::emergency_close)
                    .middleware(Throttle::per_minute(15).bucket("api-trades-emergency-close"));

                route
                    .get("/instruments", instruments::index)
                    .middleware(Throttle::per_minute(60).bucket("api-instruments"));
                route.get("/instruments/{id}/stats", instruments::stats);
                route.get("/market/funding-rates", market::funding_rates);
                route.get("/market/open-interest", market::open_interest);
                route.get("/market/issues", market::issues);
                route
                    .get("/candles", candles::index)
                    .middleware(Throttle::per_minute(120).bucket("api-candles"));
                route.get("/layouts", layouts::index);
                route.post("/layouts", layouts::store);
                route.get("/layouts/{id}", layouts::show);
                route.put("/layouts/{id}", layouts::update);
                route.delete("/layouts/{id}", layouts::destroy);

                route.get("/drawings", drawings::index);
                route.post("/drawings", drawings::store);
                route.put("/drawings/{id}", drawings::update);
                route.delete("/drawings/{id}", drawings::destroy);
                route.delete("/drawings", drawings::clear);

                route.get("/alerts", alerts::index);
                route.post("/alerts", alerts::store);
                route.put("/alerts/{id}", alerts::update);
                route.delete("/alerts/{id}", alerts::destroy);

                route.get("/watchlists", watchlists::index);
                route.post("/watchlists", watchlists::store);
                route.put("/watchlists/{id}", watchlists::update);
                route.delete("/watchlists/{id}", watchlists::destroy);
                route.post("/watchlists/{id}/items", watchlists::store_item);
                route.delete("/watchlists/{id}/items/{instrument_id}", watchlists::destroy_item);
            });
    });

    route.fallback(async || laravel::abort(404));
}
