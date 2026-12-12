use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hmac::{Hmac, Mac};
use rand::Rng;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue};
use reqwest::{Client, Method, StatusCode};
use serde::Deserialize;
use sha2::Sha256;

use crate::config::services::Binance as BinanceServiceConfig;
use crate::exchange::connectors::binance::parser::BinanceErrorMapper;
use crate::exchange::errors::ExchangeError;
use crate::exchange::types::ExchangeCredentials;

pub const DEFAULT_BINANCE_FAPI_URL: &str = "https://fapi.binance.com";
pub const DEFAULT_BINANCE_SAPI_URL: &str = "https://api.binance.com";
pub const DEFAULT_BINANCE_TESTNET_FAPI_URL: &str = "https://testnet.binancefuture.com";
const DEFAULT_RECV_WINDOW_MS: u64 = 5_000;
const WEIGHT_WARNING_THRESHOLD: u32 = 1_800;

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecurityMode {
    None,
    ApiKeyOnly,
    Signed,
}

#[derive(Clone, Debug)]
pub struct BinanceClientConfig {
    pub fapi_url: String,
    pub sapi_url: String,
    pub testnet_fapi_url: String,
    pub recv_window_ms: u64,
    pub connect_timeout: Duration,
    pub request_timeout: Duration,
    pub max_retries: u32,
    pub base_backoff_ms: u64,
}

impl Default for BinanceClientConfig {
    fn default() -> Self {
        Self {
            fapi_url: DEFAULT_BINANCE_FAPI_URL.to_owned(),
            sapi_url: DEFAULT_BINANCE_SAPI_URL.to_owned(),
            testnet_fapi_url: DEFAULT_BINANCE_TESTNET_FAPI_URL.to_owned(),
            recv_window_ms: DEFAULT_RECV_WINDOW_MS,
            connect_timeout: Duration::from_secs(10),
            request_timeout: Duration::from_secs(15),
            max_retries: 3,
            base_backoff_ms: 100,
        }
    }
}

impl BinanceClientConfig {
    #[must_use]
    pub fn from_env() -> Self {
        let mut config = Self::default();

        if laravel::context::Context::current().is_some() {
            let laravel_cfg = laravel::config();
            let section = laravel_cfg.section::<BinanceServiceConfig>();
            if let Some(url) = clean_opt(section.fapi_url.as_deref()) {
                config.fapi_url = url;
            }
            if let Some(url) = clean_opt(section.sapi_url.as_deref()) {
                config.sapi_url = url;
            }
            if let Some(url) = clean_opt(section.testnet_fapi_url.as_deref()) {
                config.testnet_fapi_url = url;
            }
            return config;
        }

        if let Some(url) = read_env_non_empty("BINANCE_FAPI_URL") {
            config.fapi_url = url;
        }
        if let Some(url) = read_env_non_empty("BINANCE_SAPI_URL") {
            config.sapi_url = url;
        }
        if let Some(url) = read_env_non_empty("BINANCE_TESTNET_FAPI_URL") {
            config.testnet_fapi_url = url;
        }

        config
    }

    #[must_use]
    pub fn with_urls(
        fapi_url: impl Into<String>,
        sapi_url: impl Into<String>,
        testnet_fapi_url: impl Into<String>,
    ) -> Self {
        Self {
            fapi_url: trim_url(fapi_url.into()),
            sapi_url: trim_url(sapi_url.into()),
            testnet_fapi_url: trim_url(testnet_fapi_url.into()),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn fapi_base_url(&self, is_testnet: bool) -> &str {
        if is_testnet {
            self.testnet_fapi_url.trim_end_matches('/')
        } else {
            self.fapi_url.trim_end_matches('/')
        }
    }

    #[must_use]
    pub fn sapi_base_url(&self) -> &str {
        self.sapi_url.trim_end_matches('/')
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RateLimitSnapshot {
    pub used_weight_1m: u32,
    pub order_count_10s: u32,
    pub order_count_1m: u32,
}

#[derive(Debug, Default)]
struct RateLimitTracker {
    used_weight_1m: AtomicU32,
    order_count_10s: AtomicU32,
    order_count_1m: AtomicU32,
}

impl RateLimitTracker {
    fn record_headers(&self, headers: &HeaderMap) {
        if let Some(weight) = parse_header_u32(headers, "x-mbx-used-weight-1m") {
            self.used_weight_1m.store(weight, Ordering::Relaxed);
            if weight >= WEIGHT_WARNING_THRESHOLD {
                tracing::warn!(used_weight_1m = weight, "Binance API 1m weight usage above 75%");
            }
        }
        if let Some(count) = parse_header_u32(headers, "x-mbx-order-count-10s") {
            self.order_count_10s.store(count, Ordering::Relaxed);
        }
        if let Some(count) = parse_header_u32(headers, "x-mbx-order-count-1m") {
            self.order_count_1m.store(count, Ordering::Relaxed);
        }
    }

    fn snapshot(&self) -> RateLimitSnapshot {
        RateLimitSnapshot {
            used_weight_1m: self.used_weight_1m.load(Ordering::Relaxed),
            order_count_10s: self.order_count_10s.load(Ordering::Relaxed),
            order_count_1m: self.order_count_1m.load(Ordering::Relaxed),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ServerTimeResponse {
    server_time: i64,
}

#[derive(Clone)]
pub struct BinanceClient {
    http: Client,
    config: BinanceClientConfig,
    is_testnet: bool,
    credentials: Option<ExchangeCredentials>,
    server_time_offset_ms: Arc<AtomicI64>,
    rate_limits: Arc<RateLimitTracker>,
}

impl BinanceClient {
    pub fn new(
        is_testnet: bool,
        config: BinanceClientConfig,
        credentials: Option<ExchangeCredentials>,
    ) -> Result<Self, ExchangeError> {
        let http = Client::builder()
            .connect_timeout(config.connect_timeout)
            .timeout(config.request_timeout)
            .build()
            .map_err(|_| ExchangeError::NetworkTimeoutOrTransport("HTTP client initialization failed".to_owned()))?;

        Ok(Self {
            http,
            config,
            is_testnet,
            credentials,
            server_time_offset_ms: Arc::new(AtomicI64::new(0)),
            rate_limits: Arc::new(RateLimitTracker::default()),
        })
    }

    #[must_use]
    pub fn is_testnet(&self) -> bool {
        self.is_testnet
    }

    #[must_use]
    pub fn has_credentials(&self) -> bool {
        self.credentials.is_some()
    }

    #[must_use]
    pub fn rate_limit_snapshot(&self) -> RateLimitSnapshot {
        self.rate_limits.snapshot()
    }

    pub async fn send_fapi(
        &self,
        method: Method,
        path: &str,
        security: SecurityMode,
        params: Vec<(String, String)>,
        idempotent: bool,
    ) -> Result<String, ExchangeError> {
        let base_url = self.config.fapi_base_url(self.is_testnet);
        self.send_to_base(base_url, method, path, security, params, idempotent)
            .await
    }

    pub async fn send_sapi(
        &self,
        method: Method,
        path: &str,
        security: SecurityMode,
        params: Vec<(String, String)>,
        idempotent: bool,
    ) -> Result<String, ExchangeError> {
        let base_url = self.config.sapi_base_url();
        self.send_to_base(base_url, method, path, security, params, idempotent)
            .await
    }

    pub async fn sync_server_time(&self) -> Result<i64, ExchangeError> {
        let url = format!("{}/fapi/v1/time", self.config.fapi_base_url(self.is_testnet));
        let response = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|err| ExchangeError::NetworkTimeoutOrTransport(err.without_url().to_string()))?;

        let status = response.status();
        let headers = response.headers().clone();
        self.rate_limits.record_headers(&headers);
        let body = response
            .text()
            .await
            .map_err(|err| ExchangeError::NetworkTimeoutOrTransport(err.without_url().to_string()))?;

        if !status.is_success() {
            return Err(BinanceErrorMapper::map(status, &headers, &body));
        }

        let parsed: ServerTimeResponse = serde_json::from_str(&body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing server time: {err}")))?;
        let local_ms = current_unix_ms();
        let offset = parsed.server_time.saturating_sub(local_ms);
        self.server_time_offset_ms.store(offset, Ordering::Relaxed);
        Ok(offset)
    }

    async fn send_to_base(
        &self,
        base_url: &str,
        method: Method,
        path: &str,
        security: SecurityMode,
        params: Vec<(String, String)>,
        idempotent: bool,
    ) -> Result<String, ExchangeError> {
        let max_attempts = if idempotent { self.config.max_retries + 1 } else { 1 };
        let mut last_timestamp_ms: Option<i64> = None;

        for attempt in 0..max_attempts {
            let mut request_url = format!("{}{}", base_url.trim_end_matches('/'), path);
            let encoded_payload = match security {
                SecurityMode::None => encode_params(&params)?,
                SecurityMode::ApiKeyOnly => {
                    self.require_credentials()?;
                    encode_params(&params)?
                }
                SecurityMode::Signed => {
                    let creds = self.require_credentials()?;
                    // Compute a fresh wall-clock timestamp and HMAC signature inside every retry attempt
                    // so backoff delays never trigger stale -1021 timestamps.
                    let raw_ts = current_unix_ms() + self.server_time_offset_ms.load(Ordering::Relaxed);
                    let timestamp_ms = match last_timestamp_ms {
                        Some(prev) if raw_ts <= prev => prev + 1,
                        _ => raw_ts,
                    };
                    last_timestamp_ms = Some(timestamp_ms);

                    build_signed_payload(
                        &params,
                        creds.api_secret.expose_secret(),
                        timestamp_ms,
                        self.config.recv_window_ms,
                    )?
                }
            };

            let sends_body = method == Method::POST || method == Method::PUT;
            if !sends_body && !encoded_payload.is_empty() {
                request_url.push('?');
                request_url.push_str(&encoded_payload);
            }

            let mut req_builder = self.http.request(method.clone(), &request_url);
            if matches!(security, SecurityMode::ApiKeyOnly | SecurityMode::Signed) {
                let creds = self.require_credentials()?;
                let header_val = HeaderValue::from_str(creds.api_key.expose_secret())
                    .map_err(|_| ExchangeError::AuthenticationFailed)?;
                req_builder = req_builder.header("X-MBX-APIKEY", header_val);
            }

            if sends_body && !encoded_payload.is_empty() {
                req_builder = req_builder
                    .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(encoded_payload);
            } else if sends_body {
                req_builder = req_builder.header(CONTENT_TYPE, "application/x-www-form-urlencoded");
            }

            let response = match req_builder.send().await {
                Ok(resp) => resp,
                Err(err) => {
                    let mapped = ExchangeError::NetworkTimeoutOrTransport(err.without_url().to_string());
                    if idempotent && attempt + 1 < max_attempts {
                        sleep_backoff(self.config.base_backoff_ms, attempt).await;
                        continue;
                    }
                    return Err(mapped);
                }
            };

            let status = response.status();
            let headers = response.headers().clone();
            self.rate_limits.record_headers(&headers);

            let body = match response.text().await {
                Ok(text) => text,
                Err(err) => {
                    let mapped = ExchangeError::NetworkTimeoutOrTransport(err.without_url().to_string());
                    if idempotent && attempt + 1 < max_attempts {
                        sleep_backoff(self.config.base_backoff_ms, attempt).await;
                        continue;
                    }
                    return Err(mapped);
                }
            };

            if status.is_success() {
                return Ok(body);
            }

            let mapped_err = BinanceErrorMapper::map(status, &headers, &body);
            let can_retry = attempt + 1 < max_attempts;

            if status == StatusCode::from_u16(418).unwrap_or(StatusCode::TOO_MANY_REQUESTS) {
                return Err(mapped_err);
            }

            match &mapped_err {
                ExchangeError::TimestampOutOfWindow if can_retry && idempotent => {
                    if let Err(sync_err) = self.sync_server_time().await {
                        tracing::debug!(error = %sync_err, "Server time resync skipped after -1021");
                    }
                    sleep_backoff(self.config.base_backoff_ms.max(5), attempt).await;
                    continue;
                }
                ExchangeError::RateLimited { retry_after_ms }
                    if can_retry && idempotent && *retry_after_ms <= 5_000 =>
                {
                    let wait_ms = (*retry_after_ms).max(2);
                    tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                    continue;
                }
                ExchangeError::UpstreamUnavailable(_, _) if can_retry && idempotent => {
                    sleep_backoff(self.config.base_backoff_ms, attempt).await;
                    continue;
                }
                _ => return Err(mapped_err),
            }
        }

        Err(ExchangeError::UpstreamError(
            "Binance request exhausted retry attempts".to_owned(),
        ))
    }

    fn require_credentials(&self) -> Result<&ExchangeCredentials, ExchangeError> {
        self.credentials
            .as_ref()
            .filter(|creds| !creds.api_key.is_empty() && !creds.api_secret.is_empty())
            .ok_or(ExchangeError::AuthenticationFailed)
    }
}

pub fn build_signed_payload(
    base_params: &[(String, String)],
    api_secret: &str,
    timestamp_ms: i64,
    recv_window_ms: u64,
) -> Result<String, ExchangeError> {
    let mut signed_params = base_params.to_vec();
    if !signed_params.iter().any(|(k, _)| k == "recvWindow") && recv_window_ms > 0 {
        signed_params.push(("recvWindow".to_owned(), recv_window_ms.to_string()));
    }
    signed_params.retain(|(k, _)| k != "timestamp" && k != "signature");
    signed_params.push(("timestamp".to_owned(), timestamp_ms.to_string()));

    let query = encode_params(&signed_params)?;
    let signature = sign_hmac_sha256(api_secret, &query)?;

    if query.is_empty() {
        Ok(format!("signature={signature}"))
    } else {
        Ok(format!("{query}&signature={signature}"))
    }
}

pub fn sign_hmac_sha256(secret: &str, payload: &str) -> Result<String, ExchangeError> {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).map_err(|_| ExchangeError::AuthenticationFailed)?;
    mac.update(payload.as_bytes());
    let bytes = mac.finalize().into_bytes();
    Ok(hex_encode_lower(&bytes))
}

fn encode_params(params: &[(String, String)]) -> Result<String, ExchangeError> {
    if params.is_empty() {
        return Ok(String::new());
    }
    serde_urlencoded::to_string(params).map_err(|err| ExchangeError::FilterViolation {
        field: "params".to_owned(),
        message: format!("Failed URL-encoding request parameters: {err}"),
    })
}

fn hex_encode_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn current_unix_ms() -> i64 {
    // Wall-clock UTC epoch is required by Binance HMAC recvWindow replay protection.
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

async fn sleep_backoff(base_ms: u64, attempt: u32) {
    let exp = base_ms.saturating_mul(1_u64 << attempt.min(6));
    let jitter = rand::thread_rng().gen_range(0..=25_u64);
    let total_ms = exp.saturating_add(jitter).max(2);
    tokio::time::sleep(Duration::from_millis(total_ms)).await;
}

fn parse_header_u32(headers: &HeaderMap, name: &str) -> Option<u32> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u32>().ok())
}

fn read_env_non_empty(name: &str) -> Option<String> {
    std::env::var(name).ok().and_then(|val| clean_opt(Some(&val)))
}

fn clean_opt(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|val| !val.is_empty())
        .map(|val| val.trim_end_matches('/').to_owned())
}

fn trim_url(url: String) -> String {
    url.trim().trim_end_matches('/').to_owned()
}
