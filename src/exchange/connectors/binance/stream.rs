use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures_util::SinkExt;
use futures_util::stream::{self, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::config::services::Binance as BinanceServiceConfig;
use crate::exchange::connectors::binance::parser::BinanceResponseParser;
use crate::exchange::errors::ExchangeError;
use crate::exchange::traits::{EventStream, StreamAdapter};
use crate::exchange::types::NormalizedStreamEvent;
use crate::services::crypto_vault::{mask_secret, redact_secret_in_text};

pub const DEFAULT_BINANCE_WS_URL: &str = "wss://fstream.binance.com";
pub const DEFAULT_BINANCE_TESTNET_WS_URL: &str = "wss://stream.binancefuture.com";

const MARK_PRICE_STREAM_PATH: &str = "/ws/!markPrice@arr@1s";
const MAX_RECONNECT_DELAY_MS: u64 = 3_000;
const INITIAL_RECONNECT_DELAY_MS: u64 = 100;
const WS_READ_IDLE_TIMEOUT: Duration = Duration::from_secs(240);

/// Reconnect backoff capped at 3 seconds so a dropped stream recovers quickly.
#[must_use]
pub fn reconnect_delay(attempt: u32) -> Duration {
    let factor = 1_u64.checked_shl(attempt.min(16)).unwrap_or(u64::MAX);
    let millis = INITIAL_RECONNECT_DELAY_MS
        .saturating_mul(factor)
        .min(MAX_RECONNECT_DELAY_MS);
    Duration::from_millis(millis)
}

#[derive(Clone, Debug)]
pub struct BinanceStreamConfig {
    pub ws_url: String,
    pub testnet_ws_url: String,
}

impl Default for BinanceStreamConfig {
    fn default() -> Self {
        Self {
            ws_url: DEFAULT_BINANCE_WS_URL.to_owned(),
            testnet_ws_url: DEFAULT_BINANCE_TESTNET_WS_URL.to_owned(),
        }
    }
}

impl BinanceStreamConfig {
    #[must_use]
    pub fn from_env() -> Self {
        let mut config = Self::default();

        if laravel::context::Context::current().is_some() {
            let config_handle = laravel::config();
            let section = config_handle.section::<BinanceServiceConfig>();
            if let Some(url) = clean(section.ws_url.as_deref()) {
                config.ws_url = url;
            }
            if let Some(url) = clean(section.testnet_ws_url.as_deref()) {
                config.testnet_ws_url = url;
            }
            return config;
        }

        if let Some(url) = env_non_empty("BINANCE_WS_URL") {
            config.ws_url = url;
        }
        if let Some(url) = env_non_empty("BINANCE_TESTNET_WS_URL") {
            config.testnet_ws_url = url;
        }

        config
    }

    #[must_use]
    pub fn base_url(&self, is_testnet: bool) -> &str {
        let url = if is_testnet { &self.testnet_ws_url } else { &self.ws_url };
        url.trim_end_matches('/')
    }
}

#[derive(Clone, Debug)]
pub struct BinanceStreamAdapter {
    config: Arc<BinanceStreamConfig>,
    is_testnet: bool,
}

impl BinanceStreamAdapter {
    #[must_use]
    pub fn new(is_testnet: bool) -> Self {
        Self::with_config(BinanceStreamConfig::from_env(), is_testnet)
    }

    #[must_use]
    pub fn with_config(config: BinanceStreamConfig, is_testnet: bool) -> Self {
        Self {
            config: Arc::new(config),
            is_testnet,
        }
    }

    #[must_use]
    pub fn mark_price_url(&self) -> String {
        format!("{}{MARK_PRICE_STREAM_PATH}", self.config.base_url(self.is_testnet))
    }

    #[must_use]
    pub fn user_data_url(&self, stream_key: &str) -> String {
        format!("{}/ws/{}", self.config.base_url(self.is_testnet), stream_key.trim())
    }
}

#[derive(Clone, Debug)]
enum StreamKind {
    MarkPrice,
    UserData(String),
}

struct StreamState {
    adapter: BinanceStreamAdapter,
    kind: StreamKind,
    conn: Option<WebSocketStream<MaybeTlsStream<TcpStream>>>,
    pending: VecDeque<NormalizedStreamEvent>,
    attempt: u32,
    exhausted: bool,
}

impl StreamState {
    fn url(&self) -> String {
        match &self.kind {
            StreamKind::MarkPrice => self.adapter.mark_price_url(),
            StreamKind::UserData(key) => self.adapter.user_data_url(key),
        }
    }

    fn redacted_url(&self) -> String {
        match &self.kind {
            StreamKind::MarkPrice => self.adapter.mark_price_url(),
            StreamKind::UserData(key) => self.adapter.user_data_url(&mask_secret(key)),
        }
    }

    fn sanitize_error(&self, err: &dyn std::fmt::Display) -> String {
        let raw = err.to_string();
        match &self.kind {
            StreamKind::MarkPrice => raw,
            StreamKind::UserData(key) => redact_secret_in_text(&raw, key),
        }
    }

    /// Reads and parses one frame, appending any normalized events to `pending`.
    /// Returns `false` when the connection should be dropped and re-established.
    async fn read_frame(&mut self) -> bool {
        let frame_res = {
            let Some(conn) = self.conn.as_mut() else {
                return false;
            };
            tokio::time::timeout(WS_READ_IDLE_TIMEOUT, conn.next()).await
        };

        let frame = match frame_res {
            Ok(Some(Ok(frame))) => frame,
            Ok(Some(Err(err))) => {
                let safe_err = self.sanitize_error(&err);
                tracing::warn!(error = %safe_err, "Binance stream read error");
                return false;
            }
            Ok(None) => {
                tracing::warn!("Binance stream ended");
                return false;
            }
            Err(_) => {
                tracing::warn!("Binance stream read watchdog timed out; reconnecting");
                return false;
            }
        };

        match frame {
            Message::Ping(payload) => {
                let pong_res = {
                    let Some(conn) = self.conn.as_mut() else {
                        return false;
                    };
                    conn.send(Message::Pong(payload)).await
                };
                if let Err(err) = pong_res {
                    let safe_err = self.sanitize_error(&err);
                    tracing::warn!(error = %safe_err, "Failed to send pong on Binance stream");
                    return false;
                }
                true
            }
            Message::Text(text) => {
                self.handle_text(text.as_str());
                true
            }
            Message::Binary(bytes) => {
                match std::str::from_utf8(&bytes) {
                    Ok(text) => self.handle_text(text),
                    Err(err) => tracing::warn!(error = %err, "Ignoring non-UTF8 Binance stream frame"),
                }
                true
            }
            Message::Close(_) => {
                tracing::info!("Binance stream closed by remote");
                false
            }
            Message::Pong(_) | Message::Frame(_) => true,
        }
    }

    fn handle_text(&mut self, text: &str) {
        match &self.kind {
            StreamKind::MarkPrice => match BinanceResponseParser::parse_mark_price_stream_frame(text) {
                Ok(events) => self.pending.extend(events),
                Err(err) => tracing::warn!(error = %err, "Failed parsing mark-price stream frame"),
            },
            StreamKind::UserData(_) => match BinanceResponseParser::parse_user_stream_frame(text) {
                Ok(Some(NormalizedStreamEvent::StreamExpired)) => {
                    self.pending.push_back(NormalizedStreamEvent::StreamExpired);
                    self.exhausted = true;
                }
                Ok(Some(event)) => self.pending.push_back(event),
                Ok(None) => {}
                Err(err) => tracing::warn!(error = %err, "Failed parsing user stream frame"),
            },
        }
    }

    async fn connect(&mut self) {
        let url = self.url();
        let safe_url = self.redacted_url();
        match connect_async(url.as_str()).await {
            Ok((conn, _)) => {
                tracing::info!(url = %safe_url, "Connected to Binance stream");
                self.conn = Some(conn);
                self.attempt = 0;
            }
            Err(err) => {
                let safe_err = self.sanitize_error(&err);
                tracing::warn!(url = %safe_url, error = %safe_err, "Binance stream connect failed");
                self.conn = None;
                let delay = reconnect_delay(self.attempt);
                self.attempt = self.attempt.saturating_add(1);
                tokio::time::sleep(delay).await;
            }
        }
    }
}

fn build_event_stream(adapter: BinanceStreamAdapter, kind: StreamKind) -> EventStream {
    let state = StreamState {
        adapter,
        kind,
        conn: None,
        pending: VecDeque::new(),
        attempt: 0,
        exhausted: false,
    };

    Box::pin(stream::unfold(state, |mut state| async move {
        loop {
            if let Some(event) = state.pending.pop_front() {
                return Some((Ok(event), state));
            }
            if state.exhausted {
                return None;
            }
            if state.conn.is_none() {
                state.connect().await;
                continue;
            }
            if !state.read_frame().await {
                state.conn = None;
                if state.exhausted {
                    // Remaining pending events (e.g. StreamExpired) are emitted
                    // before the stream terminates on the next iteration.
                    continue;
                }
                let delay = reconnect_delay(state.attempt);
                state.attempt = state.attempt.saturating_add(1);
                tokio::time::sleep(delay).await;
            }
        }
    }))
}

#[async_trait]
impl StreamAdapter for BinanceStreamAdapter {
    async fn connect_mark_price_stream(&self) -> Result<EventStream, ExchangeError> {
        Ok(build_event_stream(self.clone(), StreamKind::MarkPrice))
    }

    async fn connect_user_data_stream(&self, stream_key: &str) -> Result<EventStream, ExchangeError> {
        if stream_key.trim().is_empty() {
            return Err(ExchangeError::UpstreamError("listen key must not be empty".to_owned()));
        }
        Ok(build_event_stream(
            self.clone(),
            StreamKind::UserData(stream_key.trim().to_owned()),
        ))
    }
}

fn clean(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned)
}

fn env_non_empty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|val| val.trim().to_owned())
        .filter(|val| !val.is_empty())
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::{BinanceStreamAdapter, StreamKind, StreamState, reconnect_delay};

    #[test]
    fn reconnect_delay_is_capped_below_three_seconds() {
        assert_eq!(reconnect_delay(0).as_millis(), 100);
        assert_eq!(reconnect_delay(1).as_millis(), 200);
        assert_eq!(reconnect_delay(2).as_millis(), 400);
        assert!(reconnect_delay(10) <= std::time::Duration::from_millis(3_000));
        assert!(reconnect_delay(u32::MAX) <= std::time::Duration::from_millis(3_000));
    }

    #[test]
    fn user_stream_redacts_listen_key_in_url_and_errors() {
        let listen_key = "pqia91ma19a5s61cv6a81va65sdf19v8a65a1";
        let state = StreamState {
            adapter: BinanceStreamAdapter::new(false),
            kind: StreamKind::UserData(listen_key.to_owned()),
            conn: None,
            pending: VecDeque::new(),
            attempt: 0,
            exhausted: false,
        };

        let safe_url = state.redacted_url();
        assert_eq!(safe_url, "wss://fstream.binance.com/ws/pqia...65a1");
        assert!(!safe_url.contains(listen_key));

        let raw_err = format!("WebSocket handshake failed at wss://fstream.binance.com/ws/{listen_key}");
        let safe_err = state.sanitize_error(&raw_err);
        assert!(!safe_err.contains(listen_key));
        assert!(safe_err.contains("pqia...65a1"));
    }
}
