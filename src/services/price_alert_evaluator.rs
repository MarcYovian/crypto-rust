use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use laravel::console::Shutdown;
use laravel::db;
use laravel::redis;
use laravel::str::Uuid;
use laravel::stream::StreamExt;
use laravel::task;
use laravel::time::Timestamp;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::actions::alerts::ALERTS_RELOAD_CHANNEL;
use crate::models::UserTelegramIdentity;
use crate::services::binance_market_stream::TickerSnapshot;
use crate::services::redis_ns;

#[derive(Clone, Debug)]
struct CachedPriceAlert {
    id: Uuid,
    user_id: u64,
    instrument_id: i32,
    ticker: String,
    condition: String,
    target_price: Decimal,
    message: String,
    is_repeating: bool,
    notify_telegram: bool,
}

#[derive(Debug, db::FromRow)]
struct PriceAlertRow {
    id: Uuid,
    user_id: u64,
    instrument_id: i32,
    ticker: String,
    condition: String,
    target_price: laravel::numeric::Decimal,
    message: String,
    is_repeating: bool,
    notify_telegram: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriggeredAlertEvent {
    #[serde(rename = "type")]
    pub event_type: String,
    pub id: Uuid,
    pub user_id: u64,
    pub instrument_id: i32,
    pub ticker: String,
    pub condition: String,
    pub target_price: String,
    pub triggered_price: String,
    pub message: String,
    pub triggered_at: Timestamp,
}

pub struct PriceAlertEvaluator {
    alerts_by_ticker: HashMap<String, Vec<CachedPriceAlert>>,
    prev_prices: HashMap<String, Decimal>,
}

impl PriceAlertEvaluator {
    pub fn empty() -> Self {
        Self {
            alerts_by_ticker: HashMap::new(),
            prev_prices: HashMap::new(),
        }
    }

    pub async fn new() -> laravel::Result<Self> {
        let mut evaluator = Self::empty();
        evaluator.reload().await?;

        Ok(evaluator)
    }

    pub async fn reload(&mut self) -> laravel::Result<()> {
        let rows = db::query!(
            "SELECT pa.id, pa.user_id, pa.instrument_id, i.ticker, pa.condition, pa.target_price,
                    pa.message, pa.is_repeating, pa.notify_telegram
             FROM price_alerts pa
             JOIN instruments i ON i.id = pa.instrument_id
             WHERE pa.is_active = TRUE AND i.is_active = TRUE
             ORDER BY pa.created_at ASC, pa.id ASC"
        )
        .select_as::<PriceAlertRow>()
        .await?;

        let mut alerts_by_ticker: HashMap<String, Vec<CachedPriceAlert>> = HashMap::new();
        for row in rows {
            let ticker = row.ticker.to_ascii_uppercase();
            let alert = CachedPriceAlert {
                id: row.id,
                user_id: row.user_id,
                instrument_id: row.instrument_id,
                ticker,
                condition: row.condition,
                target_price: to_rust_decimal(&row.target_price)?,
                message: row.message,
                is_repeating: row.is_repeating,
                notify_telegram: row.notify_telegram,
            };
            alerts_by_ticker.entry(alert.ticker.clone()).or_default().push(alert);
        }

        self.alerts_by_ticker = alerts_by_ticker;

        Ok(())
    }

    pub fn spawn_reload_listener(notify: Arc<Notify>, shutdown: Shutdown) {
        task::spawn(async move {
            let mut backoff_secs = 1_u64;

            while !shutdown.is_requested() {
                let subscription = match redis::default_connection() {
                    Ok(connection) => match connection.subscribe(redis_ns::channel(ALERTS_RELOAD_CHANNEL)).await {
                        Ok(subscription) => {
                            backoff_secs = 1;
                            Some(subscription)
                        }
                        Err(err) => {
                            tracing::warn!(error = %err, "Failed subscribing to price alert reload channel");
                            None
                        }
                    },
                    Err(err) => {
                        tracing::warn!(error = %err, "Failed opening Redis connection for price alert reloads");
                        None
                    }
                };

                let Some(mut subscription) = subscription else {
                    task::select! {
                        _ = shutdown.wait() => return,
                        _ = task::sleep(Duration::from_secs(backoff_secs)) => {}
                    }
                    backoff_secs = (backoff_secs * 2).min(60);
                    continue;
                };

                loop {
                    task::select! {
                        _ = shutdown.wait() => return,
                        message = subscription.next() => match message {
                            Some(_) => notify.notify_one(),
                            None => break,
                        },
                    }
                }

                if shutdown.is_requested() {
                    return;
                }

                tracing::warn!("Price alert reload subscription ended; reconnecting");
                task::select! {
                    _ = shutdown.wait() => return,
                    _ = task::sleep(Duration::from_secs(backoff_secs)) => {}
                }
                backoff_secs = (backoff_secs * 2).min(60);
            }
        });
    }

    pub async fn evaluate_snapshots(
        &mut self,
        snapshots: &[TickerSnapshot],
    ) -> laravel::Result<Vec<TriggeredAlertEvent>> {
        let mut triggered = Vec::new();

        for snapshot in snapshots {
            let symbol = snapshot.symbol.to_ascii_uppercase();
            let curr_price = snapshot.last_price.normalize();
            let Some(prev_price) = self.prev_prices.insert(symbol.clone(), curr_price) else {
                continue;
            };

            let mut fired = Vec::new();
            let mut remove_ticker = false;

            if let Some(alerts) = self.alerts_by_ticker.get_mut(&symbol) {
                let mut index = 0;
                while index < alerts.len() {
                    let alert = &alerts[index];
                    if evaluate_crossing(prev_price, curr_price, &alert.condition, alert.target_price) {
                        if alert.is_repeating {
                            fired.push(alert.clone());
                            index += 1;
                        } else {
                            fired.push(alerts.remove(index));
                        }
                    } else {
                        index += 1;
                    }
                }

                remove_ticker = alerts.is_empty();
            }

            if remove_ticker {
                self.alerts_by_ticker.remove(&symbol);
            }

            for alert in fired {
                match trigger_alert(&alert, curr_price).await? {
                    Some(event) => triggered.push(event),
                    None => self.remove_alert(alert.id),
                }
            }
        }

        Ok(triggered)
    }

    fn remove_alert(&mut self, id: Uuid) {
        for alerts in self.alerts_by_ticker.values_mut() {
            alerts.retain(|alert| alert.id != id);
        }
        self.alerts_by_ticker.retain(|_, alerts| !alerts.is_empty());
    }

    pub fn active_alert_count(&self) -> usize {
        self.alerts_by_ticker.values().map(Vec::len).sum()
    }

    pub fn prev_price(&self, symbol: &str) -> Option<Decimal> {
        self.prev_prices.get(&symbol.to_ascii_uppercase()).copied()
    }
}

pub fn evaluate_crossing(prev_price: Decimal, curr_price: Decimal, condition: &str, target_price: Decimal) -> bool {
    match condition {
        "crossing_up" => prev_price < target_price && curr_price >= target_price,
        "crossing_down" => prev_price > target_price && curr_price <= target_price,
        "crossing" => {
            (prev_price < target_price && curr_price >= target_price)
                || (prev_price > target_price && curr_price <= target_price)
        }
        _ => false,
    }
}

async fn trigger_alert(alert: &CachedPriceAlert, curr_price: Decimal) -> laravel::Result<Option<TriggeredAlertEvent>> {
    let now = laravel::now().timestamp();
    let alert_id = alert.id;

    let rows_affected = if alert.is_repeating {
        db::query!(
            "UPDATE price_alerts
             SET triggered_at = {now}, updated_at = {now}
             WHERE id = {alert_id} AND is_active = TRUE"
        )
        .update()
        .await?
    } else {
        db::query!(
            "UPDATE price_alerts
             SET triggered_at = {now}, is_active = FALSE, updated_at = {now}
             WHERE id = {alert_id} AND is_active = TRUE"
        )
        .update()
        .await?
    };

    if rows_affected == 0 {
        return Ok(None);
    }

    let triggered_price = curr_price.normalize().to_string();
    let target_price = alert.target_price.normalize().to_string();
    let event = TriggeredAlertEvent {
        event_type: "alert".to_owned(),
        id: alert.id,
        user_id: alert.user_id,
        instrument_id: alert.instrument_id,
        ticker: alert.ticker.clone(),
        condition: alert.condition.clone(),
        target_price: target_price.clone(),
        triggered_price: triggered_price.clone(),
        message: alert.message.clone(),
        triggered_at: now,
    };

    let channel = redis_ns::channel(&format!("alert:user:{}", alert.user_id));
    if let Err(err) = publish_alert(&channel, &event).await {
        tracing::warn!(error = %err, channel, "Failed to publish triggered price alert");
    }

    if alert.notify_telegram {
        send_telegram_alert(alert, &target_price, &triggered_price).await?;
    }

    Ok(Some(event))
}

async fn publish_alert(channel: &str, event: &TriggeredAlertEvent) -> laravel::Result<()> {
    redis::default_connection()?.publish(channel, event).await?;

    Ok(())
}

async fn send_telegram_alert(
    alert: &CachedPriceAlert,
    target_price: &str,
    triggered_price: &str,
) -> laravel::Result<()> {
    let Some(identity) = UserTelegramIdentity::find(alert.user_id).await? else {
        return Ok(());
    };

    if !identity.is_active {
        return Ok(());
    }

    let mut text = format!(
        "Price Alert: {} crossed {} {} (current: {})",
        alert.ticker, alert.condition, target_price, triggered_price
    );
    if !alert.message.is_empty() {
        text.push('\n');
        text.push_str(&alert.message);
    }

    if let Err(err) = crate::services::telegram::send_message(identity.telegram_chat_id, &text).await {
        tracing::warn!(error = %err, user_id = alert.user_id, "Failed to send price alert Telegram message");
    }

    Ok(())
}

fn to_rust_decimal(value: &laravel::numeric::Decimal) -> laravel::Result<Decimal> {
    Decimal::from_str(&value.to_string())
        .map(|value| value.normalize())
        .map_err(|err| laravel::Error::msg(format!("invalid price alert target_price: {err}")))
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::evaluate_crossing;
    use rust_decimal::Decimal;

    fn dec(value: &str) -> Decimal {
        Decimal::from_str(value).expect("valid decimal")
    }

    #[test]
    fn crossing_up_fires_only_when_price_reaches_or_passes_target() {
        let target = dec("100");

        assert!(evaluate_crossing(dec("99"), dec("100"), "crossing_up", target));
        assert!(evaluate_crossing(dec("99"), dec("101"), "crossing_up", target));
        assert!(!evaluate_crossing(dec("100"), dec("101"), "crossing_up", target));
        assert!(!evaluate_crossing(dec("101"), dec("99"), "crossing_up", target));
        assert!(!evaluate_crossing(dec("99"), dec("99.99"), "crossing_up", target));
    }

    #[test]
    fn crossing_down_fires_only_when_price_reaches_or_drops_below_target() {
        let target = dec("100");

        assert!(evaluate_crossing(dec("101"), dec("100"), "crossing_down", target));
        assert!(evaluate_crossing(dec("101"), dec("99"), "crossing_down", target));
        assert!(!evaluate_crossing(dec("100"), dec("99"), "crossing_down", target));
        assert!(!evaluate_crossing(dec("99"), dec("101"), "crossing_down", target));
        assert!(!evaluate_crossing(dec("101"), dec("100.01"), "crossing_down", target));
    }

    #[test]
    fn crossing_fires_in_either_direction_but_not_when_price_stays_put() {
        let target = dec("100");

        assert!(evaluate_crossing(dec("99"), dec("100"), "crossing", target));
        assert!(evaluate_crossing(dec("101"), dec("100"), "crossing", target));
        assert!(evaluate_crossing(dec("99"), dec("105"), "crossing", target));
        assert!(evaluate_crossing(dec("105"), dec("95"), "crossing", target));
        assert!(!evaluate_crossing(dec("100"), dec("101"), "crossing", target));
        assert!(!evaluate_crossing(dec("99"), dec("99.5"), "crossing", target));
        assert!(!evaluate_crossing(dec("101"), dec("100.5"), "crossing", target));
    }

    #[test]
    fn unknown_condition_never_fires() {
        assert!(!evaluate_crossing(dec("99"), dec("101"), "unsupported", dec("100")));
    }
}
