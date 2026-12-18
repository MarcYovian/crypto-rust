use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia, model};

use crate::config::services::{Proxy, parse_trusted_proxies, validate_runtime_config};
use crate::exchange::ConnectorRegistry;
use crate::http::middleware::{HandleInertiaRequests, SecurityHeadersMiddleware, TraceIdMiddleware};
use crate::models::User;
use crate::routes;
use crate::services::redis_ns::RedisNamespace;

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(laravel::db::migrations!("database/migrations"))
        .with_schema(laravel::db::schema!("database/schema"))
        .with_config(|config, env| {
            let explicit = env.get::<String>("REDIS_KEY_PREFIX");
            config.set(RedisNamespace::from_env(config.app.env.as_str(), explicit.as_deref()));
        })
        .with_services(|app| {
            app.instance(ConnectorRegistry::new());
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_middleware(|middleware, config| {
            let proxies = parse_trusted_proxies(config.section::<Proxy>().trusted_proxies.as_deref());
            if let Err(err) = middleware.try_trust_proxies(proxies.iter().map(String::as_str)) {
                tracing::warn!(
                    error = %err,
                    "Invalid TRUSTED_PROXIES entry; falling back to loopback-only proxy trust"
                );
                middleware.trust_proxies(["127.0.0.0/8", "::1/128"]);
            }
            middleware
                .remove::<laravel::http::middleware::SecurityHeaders>()
                .prepend(SecurityHeadersMiddleware)
                .append(TraceIdMiddleware);
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
            });
        })
        .booted(|_app| async move {
            validate_runtime_config(&laravel::config())?;
            Ok(())
        })
        .with_errors(|errors, _| {
            errors.dont_flash(["api_key", "api_secret", "passphrase"]);
        })
}

pub fn create() -> Application {
    configure().create()
}
