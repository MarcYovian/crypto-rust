use laravel::redis;

use crate::services::redis_ns;

pub async fn acquire_lock(key: &str, ttl_secs: u64) -> laravel::Result<Option<String>> {
    let key = redis_ns::key(key);
    let token = laravel::str::uuid().to_string();
    let conn = redis::default_connection()?;
    let reply: Option<String> = conn
        .command("SET")
        .arg(&key)
        .arg(&token)
        .arg("NX")
        .arg("EX")
        .arg(ttl_secs.max(1))
        .await?;

    if reply.is_some() { Ok(Some(token)) } else { Ok(None) }
}

pub async fn release_lock(key: &str, token: &str) -> laravel::Result<bool> {
    let key = redis_ns::key(key);
    let deleted: i64 = redis::default_connection()?
        .eval(
            r#"
            if redis.call("get", KEYS[1]) == ARGV[1] then
                return redis.call("del", KEYS[1])
            else
                return 0
            end
            "#,
        )
        .key(&key)
        .arg(token)
        .await?;

    Ok(deleted > 0)
}

pub(crate) async fn release_lock_quietly(key: &str, token: &str) {
    if let Err(err) = release_lock(key, token).await {
        tracing::warn!(lock_key = key, error = %err, "Failed releasing Redis lock");
    }
}

pub(crate) async fn key_exists(key: &str) -> bool {
    redis::exists(redis_ns::key(key)).await.unwrap_or(false)
}

pub(crate) async fn set_flag(key: &str, ttl_secs: u64) {
    let key = redis_ns::key(key);
    let Ok(conn) = redis::default_connection() else {
        return;
    };
    let result: laravel::Result<()> = conn
        .command("SET")
        .arg(&key)
        .arg("1")
        .arg("EX")
        .arg(ttl_secs.max(1))
        .await;
    if let Err(err) = result {
        tracing::warn!(key = %key, error = %err, "Failed setting Redis flag");
    }
}
