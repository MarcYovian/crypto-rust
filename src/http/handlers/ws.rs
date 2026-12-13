use std::collections::HashMap;
use std::str::FromStr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use laravel::auth::Authenticated;
use laravel::axum::extract::ws::rejection::WebSocketUpgradeRejection;
use laravel::axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use laravel::axum::http::{HeaderMap, Uri, header};
use laravel::axum::response::IntoResponse;
use laravel::prelude::*;
use laravel::redis::{self, Subscription};
use laravel::task;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::{Mutex, RwLock, broadcast, mpsc};

use crate::models::User;
use crate::services::kline_aggregator::ChartTimeframe;
use crate::services::redis_ns;

const MAX_SUBSCRIPTIONS: usize = 64;
const BROADCAST_CAPACITY: usize = 256;
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(30);
const BASE_REDIS_PATTERNS: [&str; 5] = ["candle:*", "ticker:*", "alert:user:*", "trade:user:*", "risk:user:*"];
const TEST_REDIS_PATTERNS: [&str; 5] = [
    "t:*:candle:*",
    "t:*:ticker:*",
    "t:*:alert:user:*",
    "t:*:trade:user:*",
    "t:*:risk:user:*",
];

fn redis_patterns() -> Vec<String> {
    let mut patterns: Vec<String> = BASE_REDIS_PATTERNS
        .iter()
        .chain(TEST_REDIS_PATTERNS.iter())
        .map(|p| (*p).to_owned())
        .collect();

    let prefix = redis_ns::current_prefix();
    if !prefix.is_empty() && !prefix.starts_with("t:") {
        for base in BASE_REDIS_PATTERNS {
            patterns.push(format!("{prefix}{base}"));
        }
    }

    patterns
}

static HUB: OnceLock<Arc<CandlePubSubHub>> = OnceLock::new();

pub struct CandlePubSubHub {
    senders: RwLock<HashMap<String, broadcast::Sender<String>>>,
    listener: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl CandlePubSubHub {
    pub fn global() -> Arc<Self> {
        HUB.get_or_init(|| {
            Arc::new(Self {
                senders: RwLock::new(HashMap::new()),
                listener: Mutex::new(None),
            })
        })
        .clone()
    }

    pub async fn ensure_redis_listener(&self) -> laravel::Result<()> {
        let mut listener = self.listener.lock().await;

        if listener.as_ref().is_some_and(|handle| !handle.is_finished()) {
            return Ok(());
        }

        let patterns = redis_patterns();
        let subscription = redis::default_connection()?.psubscribe(&patterns).await?;
        let hub = Self::global();

        *listener = Some(task::spawn(async move {
            hub.forward_redis(subscription, patterns).await;
        }));

        Ok(())
    }

    pub async fn subscribe(&self, channel: &str) -> broadcast::Receiver<String> {
        let namespaced = redis_ns::channel(channel);
        let mut senders = self.senders.write().await;

        senders
            .entry(namespaced)
            .or_insert_with(|| broadcast::channel(BROADCAST_CAPACITY).0)
            .subscribe()
    }

    pub async fn unsubscribe(&self, channel: &str) {
        let namespaced = redis_ns::channel(channel);
        let mut senders = self.senders.write().await;

        if senders
            .get(&namespaced)
            .is_some_and(|sender| sender.receiver_count() == 0)
        {
            senders.remove(&namespaced);
        }
    }

    async fn forward_redis(self: &Arc<Self>, mut subscription: Subscription, patterns: Vec<String>) {
        loop {
            while let Some(message) = subscription.next().await {
                let channel = message.channel().to_owned();
                let payload = message.text().to_string();

                if let Some(sender) = self.senders.read().await.get(&channel).cloned() {
                    let _ = sender.send(payload);
                }
            }

            loop {
                task::sleep(Duration::from_secs(1)).await;

                let connection = match redis::default_connection() {
                    Ok(connection) => connection,
                    Err(err) => {
                        tracing::warn!(error = %err, "Redis pub/sub reconnect failed");
                        continue;
                    }
                };

                match connection.psubscribe(&patterns).await {
                    Ok(next) => {
                        subscription = next;
                        break;
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "Redis pub/sub resubscribe failed");
                    }
                }
            }
        }
    }
}

fn is_allowed_ws_origin(headers: &HeaderMap) -> bool {
    is_allowed_ws_origin_against(headers, laravel::config().app.url.as_str())
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]" || host == "::1"
}

fn is_allowed_ws_origin_against(headers: &HeaderMap, app_url: &str) -> bool {
    let Some(origin) = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Uri::try_from(v).ok())
    else {
        return false;
    };

    let Ok(app_uri) = Uri::try_from(app_url) else {
        return false;
    };

    match (
        origin.scheme(),
        origin.authority(),
        app_uri.scheme(),
        app_uri.authority(),
    ) {
        (Some(orig_scheme), Some(orig_auth), Some(app_scheme), Some(app_auth)) => {
            if orig_scheme != app_scheme {
                return false;
            }
            if orig_auth.as_str().eq_ignore_ascii_case(app_auth.as_str()) {
                return true;
            }
            is_loopback_host(orig_auth.host())
                && is_loopback_host(app_auth.host())
                && orig_auth.port_u16() == app_auth.port_u16()
        }
        _ => false,
    }
}

pub async fn connect(
    Authenticated(user): Authenticated<User>,
    headers: HeaderMap,
    ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> laravel::Result<Response> {
    if headers.contains_key(header::ORIGIN) && !is_allowed_ws_origin(&headers) {
        laravel::abort!(403, "Forbidden WebSocket origin.");
    }

    let ws = match ws {
        Ok(ws) => ws,
        Err(rejection @ WebSocketUpgradeRejection::ConnectionNotUpgradable(_)) => {
            if !is_allowed_ws_origin(&headers) {
                laravel::abort!(403, "Forbidden WebSocket origin.");
            }
            return Ok(Response::from_http(rejection.into_response()));
        }
        Err(rejection) => return Ok(Response::from_http(rejection.into_response())),
    };

    if !is_allowed_ws_origin(&headers) {
        laravel::abort!(403, "Forbidden WebSocket origin.");
    }

    let hub = CandlePubSubHub::global();
    hub.ensure_redis_listener().await?;

    let context = laravel::context::Context::current();
    Ok(Response::from_http(ws.on_upgrade(move |socket| async move {
        match context {
            Some(ctx) => ctx.scope(handle_socket(socket, hub, user.id)).await,
            None => handle_socket(socket, hub, user.id).await,
        }
    })))
}

async fn spawn_channel_forwarder(
    hub: &Arc<CandlePubSubHub>,
    channel: &str,
    fan_in: &mpsc::Sender<String>,
) -> tokio::task::JoinHandle<()> {
    let mut receiver = hub.subscribe(channel).await;
    let fan_in = fan_in.clone();

    tokio::spawn(async move {
        loop {
            match receiver.recv().await {
                Ok(message) => {
                    if fan_in.send(message).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    })
}

async fn handle_socket(socket: WebSocket, hub: Arc<CandlePubSubHub>, user_id: u64) {
    let (mut sink, mut stream) = socket.split();
    let (fan_in, mut fan_out) = mpsc::channel::<String>(BROADCAST_CAPACITY);
    let mut forwarders: HashMap<String, tokio::task::JoinHandle<()>> = HashMap::new();
    let auto_channels = [
        format!("alert:user:{user_id}"),
        format!("trade:user:{user_id}"),
        format!("risk:user:{user_id}"),
    ];
    let mut auto_forwarders = Vec::with_capacity(auto_channels.len());
    for channel in auto_channels {
        let handle = spawn_channel_forwarder(&hub, &channel, &fan_in).await;
        auto_forwarders.push((channel, handle));
    }
    let mut heartbeat = tokio::time::interval(HEARTBEAT_INTERVAL);
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        match parse_command(&text) {
                            Ok(ClientCommand::Subscribe { channel }) => {
                                if !forwarders.contains_key(&channel) {
                                    if forwarders.len() >= MAX_SUBSCRIPTIONS {
                                        if send_json(&mut sink, json!({
                                            "action": "error",
                                            "error": "Subscription limit reached.",
                                        })).await.is_err() {
                                            break;
                                        }
                                    } else {
                                        let handle = spawn_channel_forwarder(&hub, &channel, &fan_in).await;
                                        forwarders.insert(channel, handle);
                                    }
                                }
                            }
                            Ok(ClientCommand::Unsubscribe { channel }) => {
                                if let Some(handle) = forwarders.remove(&channel) {
                                    handle.abort();
                                    hub.unsubscribe(&channel).await;
                                }
                            }
                            Err(message) => {
                                if send_json(&mut sink, json!({
                                    "action": "error",
                                    "error": message,
                                })).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if sink.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) => break,
                    Some(Ok(_)) => {}
                    Some(Err(_)) | None => break,
                }
            }
            Some(message) = fan_out.recv() => {
                if sink.send(Message::Text(message.into())).await.is_err() {
                    break;
                }
            }
            _ = heartbeat.tick() => {
                if sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
        }
    }

    for (channel, handle) in forwarders.drain() {
        handle.abort();
        let _ = handle.await;
        hub.unsubscribe(&channel).await;
    }

    for (channel, handle) in auto_forwarders {
        handle.abort();
        let _ = handle.await;
        hub.unsubscribe(&channel).await;
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ClientCommand {
    Subscribe { channel: String },
    Unsubscribe { channel: String },
}

#[derive(Deserialize)]
struct RawClientCommand {
    action: String,
    channel: Option<String>,
    symbol: String,
    tf: Option<String>,
}

fn parse_command(text: &str) -> Result<ClientCommand, String> {
    let command: RawClientCommand =
        serde_json::from_str(text).map_err(|_| "Invalid WebSocket command payload.".to_owned())?;

    let symbol = command.symbol.trim().to_ascii_uppercase();

    if symbol.is_empty() || symbol.len() > 32 || !symbol.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err("Symbol must be 1 to 32 alphanumeric characters.".to_owned());
    }

    let channel_kind = command
        .channel
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("candle");

    let channel = match channel_kind {
        "candle" => {
            let tf_raw = command
                .tf
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Unsupported timeframe.".to_owned())?;
            let tf = ChartTimeframe::from_str(tf_raw).map_err(|_| "Unsupported timeframe.".to_owned())?;
            format!("candle:{symbol}:{}", tf.as_str())
        }
        "ticker" => format!("ticker:{symbol}"),
        _ => return Err("Channel must be `candle` or `ticker`.".to_owned()),
    };

    match command.action.as_str() {
        "subscribe" => Ok(ClientCommand::Subscribe { channel }),
        "unsubscribe" => Ok(ClientCommand::Unsubscribe { channel }),
        _ => Err("Action must be `subscribe` or `unsubscribe`.".to_owned()),
    }
}

async fn send_json(
    sink: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    value: serde_json::Value,
) -> Result<(), ()> {
    sink.send(Message::Text(value.to_string().into())).await.map_err(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_command_supports_backward_compatible_candle_and_ticker_channels() {
        assert_eq!(
            parse_command(r#"{"action":"subscribe","symbol":"btcusdt","tf":"15m"}"#),
            Ok(ClientCommand::Subscribe {
                channel: "candle:BTCUSDT:15m".to_owned(),
            })
        );

        assert_eq!(
            parse_command(r#"{"action":"unsubscribe","channel":"candle","symbol":"ETHUSDT","tf":"4h"}"#),
            Ok(ClientCommand::Unsubscribe {
                channel: "candle:ETHUSDT:4h".to_owned(),
            })
        );

        assert_eq!(
            parse_command(r#"{"action":"subscribe","channel":"ticker","symbol":"btcusdt"}"#),
            Ok(ClientCommand::Subscribe {
                channel: "ticker:BTCUSDT".to_owned(),
            })
        );

        assert_eq!(
            parse_command(r#"{"action":"unsubscribe","channel":"ticker","symbol":"SOLUSDT","tf":"1m"}"#),
            Ok(ClientCommand::Unsubscribe {
                channel: "ticker:SOLUSDT".to_owned(),
            })
        );

        assert_eq!(
            parse_command(r#"{"action":"subscribe","channel":"candle","symbol":"BTCUSDT"}"#),
            Err("Unsupported timeframe.".to_owned())
        );

        assert_eq!(
            parse_command(r#"{"action":"subscribe","channel":"depth","symbol":"BTCUSDT"}"#),
            Err("Channel must be `candle` or `ticker`.".to_owned())
        );

        assert_eq!(
            parse_command(r#"{"action":"subscribe","channel":"ticker","symbol":"BTC-USDT"}"#),
            Err("Symbol must be 1 to 32 alphanumeric characters.".to_owned())
        );
    }

    #[test]
    fn ws_origin_validation_accepts_matching_app_url_and_rejects_missing_or_mismatched() {
        let mut headers = HeaderMap::new();
        assert!(!is_allowed_ws_origin_against(&headers, "https://app.example.com"));

        headers.insert(header::ORIGIN, "https://app.example.com".parse().unwrap());
        assert!(is_allowed_ws_origin_against(&headers, "https://app.example.com"));
        assert!(is_allowed_ws_origin_against(&headers, "https://APP.EXAMPLE.COM/chart"));

        headers.insert(header::ORIGIN, "http://app.example.com".parse().unwrap());
        assert!(!is_allowed_ws_origin_against(&headers, "https://app.example.com"));

        headers.insert(header::ORIGIN, "https://evil.example.com".parse().unwrap());
        assert!(!is_allowed_ws_origin_against(&headers, "https://app.example.com"));

        headers.insert(header::ORIGIN, "null".parse().unwrap());
        assert!(!is_allowed_ws_origin_against(&headers, "https://app.example.com"));
    }
}
