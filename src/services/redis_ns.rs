use laravel::context::Context;

#[derive(Debug, Clone, Default)]
pub struct RedisNamespace {
    prefix: String,
}

impl RedisNamespace {
    #[must_use]
    pub fn from_env(app_env: &str, explicit_prefix: Option<&str>) -> Self {
        let prefix = if let Some(explicit) = explicit_prefix.map(str::trim).filter(|s| !s.is_empty()) {
            if explicit.ends_with(':') {
                explicit.to_owned()
            } else {
                format!("{explicit}:")
            }
        } else if app_env.trim().eq_ignore_ascii_case("testing") {
            let short = &uuid::Uuid::new_v4().simple().to_string()[..8];
            format!("t:{short}:")
        } else {
            String::new()
        };

        Self { prefix }
    }

    #[must_use]
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    #[must_use]
    pub fn apply(&self, raw: &str) -> String {
        apply_prefix(&self.prefix, raw)
    }
}

#[must_use]
pub fn current_prefix() -> String {
    if Context::current().is_none() {
        return String::new();
    }

    laravel::config()
        .get::<RedisNamespace>()
        .map(|ns| ns.prefix.clone())
        .unwrap_or_default()
}

#[must_use]
pub fn key(raw: &str) -> String {
    apply_prefix(&current_prefix(), raw)
}

#[must_use]
pub fn channel(raw: &str) -> String {
    key(raw)
}

fn apply_prefix(prefix: &str, raw: &str) -> String {
    if prefix.is_empty() || raw.starts_with(prefix) {
        raw.to_owned()
    } else {
        format!("{prefix}{raw}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prod_local_and_staging_have_empty_prefix_by_default() {
        assert_eq!(RedisNamespace::from_env("production", None).prefix(), "");
        assert_eq!(RedisNamespace::from_env("local", None).prefix(), "");
        assert_eq!(RedisNamespace::from_env("staging", Some("   ")).prefix(), "");
    }

    #[test]
    fn explicit_prefix_is_normalized_with_trailing_colon() {
        assert_eq!(RedisNamespace::from_env("production", Some("myapp")).prefix(), "myapp:");
        assert_eq!(RedisNamespace::from_env("local", Some(" myapp: ")).prefix(), "myapp:");
        assert_eq!(
            RedisNamespace::from_env("testing", Some("custom-ns")).prefix(),
            "custom-ns:"
        );
    }

    #[test]
    fn testing_env_generates_unique_eight_hex_prefixes() {
        let first = RedisNamespace::from_env("testing", None);
        let second = RedisNamespace::from_env("TESTING", None);

        for ns in [&first, &second] {
            let prefix = ns.prefix();
            assert!(prefix.starts_with("t:"), "expected t: prefix, got {prefix}");
            assert!(prefix.ends_with(':'), "expected trailing colon, got {prefix}");
            let hex = &prefix[2..prefix.len() - 1];
            assert_eq!(hex.len(), 8);
            assert!(hex.bytes().all(|b| b.is_ascii_hexdigit()));
        }

        assert_ne!(first.prefix(), second.prefix());
    }

    #[test]
    fn apply_is_idempotent_and_preserves_bare_keys_when_empty() {
        let bare = RedisNamespace::from_env("production", None);
        assert_eq!(bare.apply("trade:user:1"), "trade:user:1");

        let test_ns = RedisNamespace::from_env("testing", None);
        let once = test_ns.apply("trade:user:1");
        assert_eq!(once, format!("{}trade:user:1", test_ns.prefix()));
        assert_eq!(test_ns.apply(&once), once);
    }

    #[tokio::test]
    async fn context_helpers_return_bare_outside_scope_and_namespaced_inside_testing_app() {
        assert_eq!(current_prefix(), "");
        assert_eq!(key("worker:heartbeat"), "worker:heartbeat");
        assert_eq!(channel("trade:user:1"), "trade:user:1");

        let app = laravel::Application::configure()
            .with_env("APP_ENV", "testing")
            .with_config(|config, env| {
                let explicit = env.get::<String>("REDIS_KEY_PREFIX");
                config.set(RedisNamespace::from_env(config.app.env.as_str(), explicit.as_deref()));
            })
            .create();

        app.scope(async || {
            let prefix = current_prefix();
            assert!(prefix.starts_with("t:"));
            assert!(prefix.ends_with(':'));

            let k1 = key("worker:heartbeat");
            assert_eq!(k1, format!("{prefix}worker:heartbeat"));
            assert_eq!(key(&k1), k1);
            assert_eq!(channel("trade:user:7"), format!("{prefix}trade:user:7"));
        })
        .await;
    }
}
