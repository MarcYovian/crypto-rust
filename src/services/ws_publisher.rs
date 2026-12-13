use std::time::Duration;

use laravel::context::Context;
use laravel::redis;
use laravel::task;
use serde_json::{Map, Value};

use crate::services::redis_ns;

const PUBLISH_TIMEOUT: Duration = Duration::from_secs(2);

pub fn publish_trade_update(user_id: u64, payload: Value) {
    publish_user_event(
        &redis_ns::channel(&format!("trade:user:{user_id}")),
        "trade_update",
        payload,
    );
}

pub fn publish_risk_update(user_id: u64, payload: Value) {
    publish_user_event(
        &redis_ns::channel(&format!("risk:user:{user_id}")),
        "risk_update",
        payload,
    );
}

fn publish_user_event(channel: &str, event_type: &str, payload: Value) {
    if Context::current().is_none() || tokio::runtime::Handle::try_current().is_err() {
        return;
    }

    let message = build_frame(event_type, payload).to_string();
    let channel = redis_ns::channel(channel);

    if let Err(err) = task::background(async move {
        let result = tokio::time::timeout(PUBLISH_TIMEOUT, async {
            let conn = redis::default_connection()?;
            conn.publish(&channel, &message).await
        })
        .await;

        match result {
            Ok(Ok(_)) => {}
            Ok(Err(err)) => {
                tracing::warn!(channel = %channel, error = %err, "Failed to publish WS user event");
            }
            Err(_) => {
                tracing::warn!(channel = %channel, "Timed out publishing WS user event");
            }
        }

        Ok(())
    }) {
        tracing::warn!(error = %err, "Failed to enqueue WS user event task");
    }
}

fn build_frame(event_type: &str, payload: Value) -> Value {
    let mut map = match payload {
        Value::Object(obj) => obj,
        other => {
            let mut m = Map::new();
            m.insert("payload".to_owned(), other);
            m
        }
    };
    map.insert("type".to_owned(), Value::String(event_type.to_owned()));
    Value::Object(map)
}
