use laravel::axum::http::HeaderValue;
use laravel::config::cors::{Allowed, Cors};
use laravel::config::{self, Env};
use laravel::time::ToSpan;

#[config::section]
fn cors(env: &Env) -> Cors {
    let allowed_origins = parse_allowed_origins(env);
    let has_allowed_origins = !allowed_origins.is_empty();

    Cors {
        paths: vec!["api/*".to_owned()],
        methods: Allowed::Any,
        origins: Allowed::Only(allowed_origins),
        origin_patterns: Vec::new(),
        headers: Allowed::Any,
        exposed_headers: Vec::new(),
        max_age: Some(0.seconds().into()),
        credentials: has_allowed_origins,
    }
}

fn parse_allowed_origins(env: &Env) -> Vec<HeaderValue> {
    env.get::<String>("CORS_ALLOWED_ORIGINS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty() && is_safe_origin(origin))
        .filter_map(|origin| HeaderValue::from_str(origin).ok())
        .collect()
}

fn is_safe_origin(origin: &str) -> bool {
    if origin == "*" || origin.ends_with("://*") {
        return false;
    }

    origin.starts_with("https://") || origin.starts_with("http://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_cors_denies_all_cross_origin_requests_without_wildcard() {
        let cfg = cors(&Env::default());

        assert_eq!(cfg.origins, Allowed::Only(Vec::new()));
        assert!(!cfg.credentials);
    }

    #[test]
    fn explicit_cors_origins_ignore_wildcards() {
        let env = Env::from_iter([(
            "CORS_ALLOWED_ORIGINS",
            "*, https://*, https://app.example.com, invalid origin, http://localhost:5173",
        )]);
        let cfg = cors(&env);

        assert_eq!(
            cfg.origins,
            Allowed::only(["https://app.example.com", "http://localhost:5173"])
        );
        assert!(cfg.credentials);
    }
}
