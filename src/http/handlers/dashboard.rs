use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::redis::{self, Commands};
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use crate::actions::{credentials, risk, telegram, trades};
use crate::models::{User, UserTradingProfile};
use crate::services::redis_ns;

const HEARTBEAT_ONLINE_WINDOW_SECS: i64 = 60;

#[derive(Clone, Debug, Serialize)]
pub struct HeartbeatStatusDto {
    pub online: bool,
    pub last_seen_at: Option<i64>,
    pub age_seconds: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkerHealthDto {
    pub autopilot: HeartbeatStatusDto,
    pub market_ingest: HeartbeatStatusDto,
}

#[laravel::auth::page(home)]
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let trading_profile = UserTradingProfile::find(user.id).await?;
    let telegram_identity = telegram::get_identity_summary_for_user(user.id).await?;
    let exchange_accounts = credentials::list_for_user(user.id).await?;
    let (active_trades, _) = trades::list_for_user(user.id, Some("ACTIVE"), None, false, 1, 10).await?;
    let risk_statuses = risk::get_risk_status_for_user(user.id, None).await?;
    let worker_health = read_worker_health().await;

    Ok(inertia::render(
        "Dashboard/Index",
        props! {
            trading_profile => trading_profile,
            telegram_identity => telegram_identity,
            exchange_accounts => exchange_accounts,
            active_trades => active_trades,
            risk_statuses => risk_statuses,
            worker_health => worker_health,
        },
    ))
}

async fn read_worker_health() -> WorkerHealthDto {
    let now_secs = laravel::now().timestamp().as_second();
    let values = match fetch_heartbeat_keys().await {
        Ok(values) => values,
        Err(err) => {
            tracing::warn!(error = %err, "Failed reading worker heartbeats from Redis");
            return WorkerHealthDto {
                autopilot: HeartbeatStatusDto {
                    online: false,
                    last_seen_at: None,
                    age_seconds: None,
                },
                market_ingest: HeartbeatStatusDto {
                    online: false,
                    last_seen_at: None,
                    age_seconds: None,
                },
            };
        }
    };

    let primary_autopilot = values.first().and_then(|v| v.as_deref());
    let secondary_autopilot = values.get(1).and_then(|v| v.as_deref());
    let market_raw = values.get(2).and_then(|v| v.as_deref());

    WorkerHealthDto {
        autopilot: evaluate_autopilot_heartbeat(primary_autopilot, secondary_autopilot, now_secs),
        market_ingest: evaluate_heartbeat(market_raw, now_secs),
    }
}

async fn fetch_heartbeat_keys() -> laravel::Result<Vec<Option<String>>> {
    let keys = [
        redis_ns::key("worker:heartbeat"),
        redis_ns::key("worker:heartbeat:autopilot"),
        redis_ns::key("stream:mark_price:last"),
    ];
    let values = redis::default_connection()?.mget(&keys).await?;
    Ok(values)
}

fn evaluate_autopilot_heartbeat(primary: Option<&str>, secondary: Option<&str>, now_secs: i64) -> HeartbeatStatusDto {
    match (
        primary.and_then(parse_heartbeat_timestamp),
        secondary.and_then(parse_heartbeat_timestamp),
    ) {
        (Some(a), Some(b)) => evaluate_timestamp(a.max(b), now_secs),
        (Some(ts), None) | (None, Some(ts)) => evaluate_timestamp(ts, now_secs),
        (None, None) => offline_heartbeat(),
    }
}

fn evaluate_heartbeat(raw: Option<&str>, now_secs: i64) -> HeartbeatStatusDto {
    let Some(last_seen_at) = raw.and_then(parse_heartbeat_timestamp) else {
        return offline_heartbeat();
    };

    evaluate_timestamp(last_seen_at, now_secs)
}

fn evaluate_timestamp(last_seen_at: i64, now_secs: i64) -> HeartbeatStatusDto {
    let age_seconds = (now_secs - last_seen_at).max(0);
    HeartbeatStatusDto {
        online: age_seconds <= HEARTBEAT_ONLINE_WINDOW_SECS,
        last_seen_at: Some(last_seen_at),
        age_seconds: Some(age_seconds),
    }
}

const fn offline_heartbeat() -> HeartbeatStatusDto {
    HeartbeatStatusDto {
        online: false,
        last_seen_at: None,
        age_seconds: None,
    }
}

fn parse_heartbeat_timestamp(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        return parse_json_timestamp(&value);
    }

    parse_scalar_timestamp(trimmed)
}

fn parse_json_timestamp(value: &Value) -> Option<i64> {
    match value {
        Value::Object(map) => ["timestamp", "last_seen_at", "updated_at"]
            .iter()
            .find_map(|key| map.get(*key).and_then(parse_json_timestamp)),
        Value::Number(num) => num.as_i64().map(normalize_epoch_seconds),
        Value::String(s) => parse_scalar_timestamp(s),
        _ => None,
    }
}

fn parse_scalar_timestamp(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if let Ok(epoch) = trimmed.parse::<i64>() {
        return Some(normalize_epoch_seconds(epoch));
    }

    trimmed.parse::<Timestamp>().ok().map(|ts| ts.as_second())
}

fn normalize_epoch_seconds(value: i64) -> i64 {
    if value > 1_000_000_000_000 { value / 1000 } else { value }
}

#[cfg(test)]
mod tests {
    use super::{evaluate_autopilot_heartbeat, evaluate_heartbeat};

    #[test]
    fn heartbeat_downgrades_when_stale_beyond_sixty_seconds() {
        let now = 1_767_571_260;

        let fresh = evaluate_heartbeat(Some("1767571200"), now);
        assert!(fresh.online);
        assert_eq!(fresh.age_seconds, Some(60));

        let stale = evaluate_heartbeat(Some("1767571199"), now);
        assert!(!stale.online);
        assert_eq!(stale.last_seen_at, Some(1_767_571_199));
        assert_eq!(stale.age_seconds, Some(61));

        let missing = evaluate_heartbeat(None, now);
        assert!(!missing.online);
        assert_eq!(missing.last_seen_at, None);
        assert_eq!(missing.age_seconds, None);
    }

    #[test]
    fn autopilot_heartbeat_prefers_freshest_key_and_downgrades_stale_json() {
        let now = 1_767_571_260;
        let stale_json = r#"{"worker":"autopilot","timestamp":1767571190}"#;
        let fresh_json = r#"{"worker":"autopilot","timestamp":1767571250}"#;

        let recovered = evaluate_autopilot_heartbeat(Some(stale_json), Some(fresh_json), now);
        assert!(recovered.online);
        assert_eq!(recovered.age_seconds, Some(10));

        let both_stale = evaluate_autopilot_heartbeat(Some(stale_json), Some(stale_json), now);
        assert!(!both_stale.online);
        assert_eq!(both_stale.age_seconds, Some(70));
    }
}
