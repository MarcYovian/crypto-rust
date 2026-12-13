use laravel::numeric::Decimal;
use laravel::redis;
use laravel::str::Uuid;

use crate::services::redis_ns;

const ROLLING_WINDOW_SECS: i64 = 86_400;

pub fn user_losses_key(id: Uuid) -> String {
    redis_ns::key(&format!("user_losses:{id}"))
}

pub fn cb_lock_key(id: Uuid) -> String {
    redis_ns::key(&format!("cb_lock:{id}"))
}

pub fn reset_lock_key(id: Uuid) -> String {
    redis_ns::key(&format!("lock:risk:reset:{id}"))
}

pub fn trade_approval_lock_key(user_id: u64, trade_id: Uuid) -> String {
    redis_ns::key(&format!("lock:trade:approval:{user_id}:{trade_id}"))
}

pub fn trade_lifecycle_lock_key(trade_id: Uuid) -> String {
    redis_ns::key(&format!("lock:trade:lifecycle:{trade_id}"))
}

pub fn autopilot_trigger_key(trade_id: Uuid, trigger_key: &str) -> String {
    redis_ns::key(&format!("autopilot:trigger:{trade_id}:{trigger_key}"))
}

pub async fn claim_autopilot_trigger(trade_id: Uuid, trigger_key: &str, ttl_secs: u64) -> laravel::Result<bool> {
    let key = autopilot_trigger_key(trade_id, trigger_key);
    let conn = redis::default_connection()?;
    let reply: Option<String> = conn
        .command("SET")
        .arg(&key)
        .arg("1")
        .arg("NX")
        .arg("EX")
        .arg(ttl_secs.max(1))
        .await?;

    Ok(reply.is_some())
}

pub use crate::services::redis_lock::{acquire_lock, release_lock};

pub async fn record_loss(exchange_account_id: Uuid, loss_usdt: &Decimal) -> laravel::Result<Decimal> {
    if *loss_usdt <= Decimal::from(0) {
        return rolling_loss(exchange_account_id).await;
    }

    let now_secs = laravel::now().timestamp().as_second();
    let cutoff = format!("({}", now_secs - ROLLING_WINDOW_SECS);
    let member = format!("{}:{}", laravel::str::uuid(), loss_usdt);
    let key = user_losses_key(exchange_account_id);

    let members: Vec<String> = redis::default_connection()?
        .eval(
            r#"
            redis.call("ZREMRANGEBYSCORE", KEYS[1], "-inf", ARGV[1])
            redis.call("ZADD", KEYS[1], ARGV[2], ARGV[3])
            redis.call("EXPIRE", KEYS[1], ARGV[4])
            return redis.call("ZRANGE", KEYS[1], 0, -1)
            "#,
        )
        .key(key)
        .arg(cutoff)
        .arg(now_secs)
        .arg(member)
        .arg(ROLLING_WINDOW_SECS)
        .await?;

    Ok(sum_loss_members(&members))
}

pub async fn rolling_loss(exchange_account_id: Uuid) -> laravel::Result<Decimal> {
    let now_secs = laravel::now().timestamp().as_second();
    let cutoff = format!("({}", now_secs - ROLLING_WINDOW_SECS);
    let key = user_losses_key(exchange_account_id);

    let members: Vec<String> = redis::default_connection()?
        .eval(
            r#"
            redis.call("ZREMRANGEBYSCORE", KEYS[1], "-inf", ARGV[1])
            return redis.call("ZRANGE", KEYS[1], 0, -1)
            "#,
        )
        .key(key)
        .arg(cutoff)
        .await?;

    Ok(sum_loss_members(&members))
}

pub async fn set_circuit_breaker_lock(exchange_account_id: Uuid, ttl_secs: u64) -> laravel::Result<()> {
    let key = cb_lock_key(exchange_account_id);
    let () = redis::default_connection()?
        .command("SET")
        .arg(key)
        .arg("1")
        .arg("EX")
        .arg(ttl_secs.max(1))
        .await?;

    Ok(())
}

pub async fn is_circuit_breaker_locked(exchange_account_id: Uuid) -> laravel::Result<bool> {
    redis::exists(cb_lock_key(exchange_account_id)).await
}

pub async fn clear_circuit_breaker_data(exchange_account_id: Uuid) -> laravel::Result<()> {
    let () = redis::default_connection()?
        .command("DEL")
        .arg(cb_lock_key(exchange_account_id))
        .arg(user_losses_key(exchange_account_id))
        .await?;

    Ok(())
}

fn sum_loss_members(members: &[String]) -> Decimal {
    let mut total = Decimal::from(0);
    for member in members {
        if let Some((_, amount_str)) = member.rsplit_once(':')
            && let Ok(amount) = amount_str.parse::<Decimal>()
        {
            total += amount;
        }
    }
    total
}
