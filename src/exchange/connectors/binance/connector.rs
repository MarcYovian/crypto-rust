use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use reqwest::Method;
use tokio::sync::RwLock;

use crate::exchange::connectors::binance::client::{BinanceClient, BinanceClientConfig, SecurityMode};
use crate::exchange::connectors::binance::parser::{BinanceRequestParser, BinanceResponseParser};
use crate::exchange::connectors::binance::validator::BinanceValidator;
use crate::exchange::errors::ExchangeError;
use crate::exchange::traits::ExchangeConnector;
use crate::exchange::types::{
    AccountConfig, AccountSnapshot, CandleBar, CredentialVerification, ExchangeCredentials, ExchangeProvider,
    FundingRatePoint, FundingRateRequest, IncomeHistoryRequest, IncomeRecord, KlinesRequest, LeverageBracket,
    MarginType, MarkPriceQuote, OpenInterestPoint, OpenInterestRequest, OrderCategory, OrderQuery, PlaceOrderRequest,
    PositionInfo, SymbolRules, UnifiedOrder,
};

#[derive(Clone)]
pub struct BinanceConnector {
    client: BinanceClient,
    symbol_rules_cache: Arc<RwLock<HashMap<String, SymbolRules>>>,
    account_config_cache: Arc<RwLock<Option<AccountConfig>>>,
}

impl BinanceConnector {
    pub fn new_public(is_testnet: bool, config: BinanceClientConfig) -> Result<Self, ExchangeError> {
        Ok(Self {
            client: BinanceClient::new(is_testnet, config, None)?,
            symbol_rules_cache: Arc::new(RwLock::new(HashMap::new())),
            account_config_cache: Arc::new(RwLock::new(None)),
        })
    }

    pub fn new_authenticated(
        is_testnet: bool,
        config: BinanceClientConfig,
        credentials: ExchangeCredentials,
    ) -> Result<Self, ExchangeError> {
        Ok(Self {
            client: BinanceClient::new(is_testnet, config, Some(credentials))?,
            symbol_rules_cache: Arc::new(RwLock::new(HashMap::new())),
            account_config_cache: Arc::new(RwLock::new(None)),
        })
    }

    #[must_use]
    pub fn client(&self) -> &BinanceClient {
        &self.client
    }

    pub async fn cache_symbol_rules(&self, rules: SymbolRules) {
        let symbol = rules.symbol.trim().to_ascii_uppercase();
        self.symbol_rules_cache.write().await.insert(symbol, rules);
    }

    pub async fn cache_account_config(&self, config: AccountConfig) {
        *self.account_config_cache.write().await = Some(config);
    }

    async fn ensure_account_config(&self) -> Result<AccountConfig, ExchangeError> {
        if let Some(cached) = self.account_config_cache.read().await.clone() {
            return Ok(cached);
        }
        self.get_account_config().await
    }

    async fn ensure_symbol_rules(&self, symbol: &str) -> Result<SymbolRules, ExchangeError> {
        let normalized = symbol.trim().to_ascii_uppercase();
        if let Some(cached) = self.symbol_rules_cache.read().await.get(&normalized).cloned() {
            return Ok(cached);
        }
        self.get_symbol_rules(&normalized).await
    }

    async fn get_regular_order(&self, query: &OrderQuery) -> Result<UnifiedOrder, ExchangeError> {
        let params = BinanceRequestParser::build_regular_order_query(query)?;
        let body = self
            .client
            .send_fapi(Method::GET, "/fapi/v1/order", SecurityMode::Signed, params, true)
            .await?;
        BinanceResponseParser::parse_regular_order(&body)
    }

    async fn get_algo_order(&self, query: &OrderQuery) -> Result<UnifiedOrder, ExchangeError> {
        let params = BinanceRequestParser::build_algo_order_query(query)?;
        let body = self
            .client
            .send_fapi(Method::GET, "/fapi/v1/algoOrder", SecurityMode::Signed, params, true)
            .await?;
        BinanceResponseParser::parse_algo_order(&body)
    }

    async fn cancel_regular_order(&self, query: &OrderQuery) -> Result<UnifiedOrder, ExchangeError> {
        let params = BinanceRequestParser::build_regular_order_query(query)?;
        let body = self
            .client
            .send_fapi(Method::DELETE, "/fapi/v1/order", SecurityMode::Signed, params, true)
            .await?;
        BinanceResponseParser::parse_regular_order(&body)
    }

    async fn cancel_algo_order(&self, query: &OrderQuery) -> Result<UnifiedOrder, ExchangeError> {
        let params = BinanceRequestParser::build_algo_order_query(query)?;
        let body = self
            .client
            .send_fapi(Method::DELETE, "/fapi/v1/algoOrder", SecurityMode::Signed, params, true)
            .await?;
        BinanceResponseParser::parse_cancel_algo_order(&body, query)
    }
}

#[async_trait]
impl ExchangeConnector for BinanceConnector {
    fn provider(&self) -> ExchangeProvider {
        ExchangeProvider::BinanceFutures
    }

    fn is_testnet(&self) -> bool {
        self.client.is_testnet()
    }

    async fn verify_credentials(&self) -> Result<CredentialVerification, ExchangeError> {
        if !self.client.has_credentials() {
            return Err(ExchangeError::AuthenticationFailed);
        }

        if self.is_testnet() {
            let (account_body, config_body) = tokio::try_join!(
                self.client
                    .send_fapi(Method::GET, "/fapi/v3/account", SecurityMode::Signed, vec![], true),
                self.client.send_fapi(
                    Method::GET,
                    "/fapi/v1/accountConfig",
                    SecurityMode::Signed,
                    vec![],
                    true
                ),
            )?;
            let config = BinanceResponseParser::parse_account_config(&config_body)?;
            let snapshot = BinanceResponseParser::parse_account_snapshot(&account_body, Some(&config))?;
            self.cache_account_config(config.clone()).await;

            let can_trade = config.can_trade && snapshot.can_trade;
            return Ok(CredentialVerification {
                can_trade,
                enable_futures: can_trade,
                enable_withdrawals: false,
                position_mode: position_mode_label(config.dual_side_position),
                multi_assets_margin: config.multi_assets_margin,
            });
        }

        let (restrictions_body, account_body, config_body) = tokio::try_join!(
            self.client.send_sapi(
                Method::GET,
                "/sapi/v1/account/apiRestrictions",
                SecurityMode::Signed,
                vec![],
                true,
            ),
            self.client
                .send_fapi(Method::GET, "/fapi/v3/account", SecurityMode::Signed, vec![], true),
            self.client.send_fapi(
                Method::GET,
                "/fapi/v1/accountConfig",
                SecurityMode::Signed,
                vec![],
                true
            ),
        )?;

        let restrictions = BinanceResponseParser::parse_api_restrictions(&restrictions_body)?;
        if restrictions.enable_withdrawals {
            return Err(ExchangeError::WithdrawalPermissionForbidden);
        }

        let config = BinanceResponseParser::parse_account_config(&config_body)?;
        let snapshot = BinanceResponseParser::parse_account_snapshot(&account_body, Some(&config))?;
        self.cache_account_config(config.clone()).await;

        Ok(CredentialVerification {
            can_trade: config.can_trade && snapshot.can_trade,
            enable_futures: restrictions.enable_futures,
            enable_withdrawals: false,
            position_mode: position_mode_label(config.dual_side_position),
            multi_assets_margin: config.multi_assets_margin,
        })
    }

    async fn get_account_snapshot(&self) -> Result<AccountSnapshot, ExchangeError> {
        let (account_body, config_body) = tokio::try_join!(
            self.client
                .send_fapi(Method::GET, "/fapi/v3/account", SecurityMode::Signed, vec![], true),
            self.client.send_fapi(
                Method::GET,
                "/fapi/v1/accountConfig",
                SecurityMode::Signed,
                vec![],
                true
            ),
        )?;

        let config = BinanceResponseParser::parse_account_config(&config_body)?;
        self.cache_account_config(config.clone()).await;
        BinanceResponseParser::parse_account_snapshot(&account_body, Some(&config))
    }

    async fn get_account_config(&self) -> Result<AccountConfig, ExchangeError> {
        let body = self
            .client
            .send_fapi(
                Method::GET,
                "/fapi/v1/accountConfig",
                SecurityMode::Signed,
                vec![],
                true,
            )
            .await?;
        let config = BinanceResponseParser::parse_account_config(&body)?;
        self.cache_account_config(config.clone()).await;
        Ok(config)
    }

    async fn get_positions(&self, symbol: Option<&str>) -> Result<Vec<PositionInfo>, ExchangeError> {
        let mut params = Vec::new();
        if let Some(sym) = symbol.map(str::trim).filter(|s| !s.is_empty()) {
            params.push(("symbol".to_owned(), sym.to_ascii_uppercase()));
        }
        let body = self
            .client
            .send_fapi(Method::GET, "/fapi/v3/positionRisk", SecurityMode::Signed, params, true)
            .await?;
        BinanceResponseParser::parse_positions(&body)
    }

    async fn get_mark_price(&self, symbol: &str) -> Result<MarkPriceQuote, ExchangeError> {
        let sym = symbol.trim().to_ascii_uppercase();
        let (premium_res, ticker_res) = tokio::join!(
            self.client.send_fapi(
                Method::GET,
                "/fapi/v1/premiumIndex",
                SecurityMode::None,
                vec![("symbol".to_owned(), sym.clone())],
                true,
            ),
            self.client.send_fapi(
                Method::GET,
                "/fapi/v2/ticker/price",
                SecurityMode::None,
                vec![("symbol".to_owned(), sym)],
                true,
            ),
        );

        let premium_body = premium_res?;
        let ticker_body = ticker_res.ok();
        BinanceResponseParser::parse_mark_price(&premium_body, ticker_body.as_deref())
    }

    async fn get_all_mark_prices(&self) -> Result<Vec<MarkPriceQuote>, ExchangeError> {
        let (premium_res, ticker_res) = tokio::join!(
            self.client
                .send_fapi(Method::GET, "/fapi/v1/premiumIndex", SecurityMode::None, vec![], true),
            self.client
                .send_fapi(Method::GET, "/fapi/v2/ticker/price", SecurityMode::None, vec![], true),
        );

        let premium_body = premium_res?;
        let ticker_body = ticker_res.ok();
        BinanceResponseParser::parse_all_mark_prices(&premium_body, ticker_body.as_deref())
    }

    async fn get_symbol_rules(&self, symbol: &str) -> Result<SymbolRules, ExchangeError> {
        let normalized = symbol.trim().to_ascii_uppercase();
        if let Some(cached) = self.symbol_rules_cache.read().await.get(&normalized).cloned() {
            return Ok(cached);
        }

        let body = self
            .client
            .send_fapi(Method::GET, "/fapi/v1/exchangeInfo", SecurityMode::None, vec![], true)
            .await?;
        let rules = BinanceResponseParser::parse_symbol_rules(&body, &normalized)?;
        self.cache_symbol_rules(rules.clone()).await;
        Ok(rules)
    }

    async fn get_leverage_brackets(&self, symbol: &str) -> Result<Vec<LeverageBracket>, ExchangeError> {
        if !self.client.has_credentials() {
            return Err(ExchangeError::AuthenticationFailed);
        }
        let normalized = symbol.trim().to_ascii_uppercase();
        let body = self
            .client
            .send_fapi(
                Method::GET,
                "/fapi/v1/leverageBracket",
                SecurityMode::Signed,
                vec![("symbol".to_owned(), normalized.clone())],
                true,
            )
            .await?;
        BinanceResponseParser::parse_leverage_brackets(&body, &normalized)
    }

    async fn set_margin_type(&self, symbol: &str, margin_type: MarginType) -> Result<(), ExchangeError> {
        let params = vec![
            ("symbol".to_owned(), symbol.trim().to_ascii_uppercase()),
            ("marginType".to_owned(), margin_type.as_str().to_owned()),
        ];

        match self
            .client
            .send_fapi(Method::POST, "/fapi/v1/marginType", SecurityMode::Signed, params, true)
            .await
        {
            Ok(_) => Ok(()),
            Err(ExchangeError::UpstreamError(msg)) if msg.contains("[code -4046]") => Ok(()),
            Err(err) => Err(err),
        }
    }

    async fn set_leverage(&self, symbol: &str, leverage: u32) -> Result<u32, ExchangeError> {
        let params = vec![
            ("symbol".to_owned(), symbol.trim().to_ascii_uppercase()),
            ("leverage".to_owned(), leverage.to_string()),
        ];
        let body = self
            .client
            .send_fapi(Method::POST, "/fapi/v1/leverage", SecurityMode::Signed, params, true)
            .await?;
        BinanceResponseParser::parse_leverage_response(&body)
    }

    async fn place_order(&self, req: PlaceOrderRequest) -> Result<UnifiedOrder, ExchangeError> {
        let config = self.ensure_account_config().await?;
        let rules = self.ensure_symbol_rules(&req.symbol).await?;
        let validated = BinanceValidator::validate_order(&req, &rules, config.dual_side_position, None)?;
        let (endpoint, params) = BinanceRequestParser::build_place_order(&validated, config.dual_side_position);
        let idempotent = validated
            .client_order_id
            .as_deref()
            .is_some_and(|cid| !cid.trim().is_empty());

        let body = self
            .client
            .send_fapi(Method::POST, endpoint, SecurityMode::Signed, params, idempotent)
            .await?;

        match validated.order_type.category() {
            OrderCategory::Regular => BinanceResponseParser::parse_regular_order(&body),
            OrderCategory::AlgoConditional => BinanceResponseParser::parse_algo_order(&body),
        }
    }

    async fn get_order(&self, query: OrderQuery) -> Result<UnifiedOrder, ExchangeError> {
        match query.category {
            Some(OrderCategory::Regular) => self.get_regular_order(&query).await,
            Some(OrderCategory::AlgoConditional) => self.get_algo_order(&query).await,
            None => {
                if query.exchange_algo_id.is_some() {
                    return self.get_algo_order(&query).await;
                }
                match self.get_regular_order(&query).await {
                    Ok(order) => Ok(order),
                    Err(ExchangeError::OrderNotFound) => self.get_algo_order(&query).await,
                    Err(err) => Err(err),
                }
            }
        }
    }

    async fn get_open_orders(&self, symbol: Option<&str>) -> Result<Vec<UnifiedOrder>, ExchangeError> {
        let mut regular_params = Vec::new();
        let mut algo_params = vec![("algoType".to_owned(), "CONDITIONAL".to_owned())];

        if let Some(sym) = symbol.map(str::trim).filter(|s| !s.is_empty()) {
            let normalized = sym.to_ascii_uppercase();
            regular_params.push(("symbol".to_owned(), normalized.clone()));
            algo_params.push(("symbol".to_owned(), normalized));
        }

        let (regular_body, algo_body) = tokio::try_join!(
            self.client.send_fapi(
                Method::GET,
                "/fapi/v1/openOrders",
                SecurityMode::Signed,
                regular_params,
                true,
            ),
            self.client.send_fapi(
                Method::GET,
                "/fapi/v1/openAlgoOrders",
                SecurityMode::Signed,
                algo_params,
                true,
            ),
        )?;

        let regular = BinanceResponseParser::parse_open_regular_orders(&regular_body)?;
        let algo = BinanceResponseParser::parse_open_algo_orders(&algo_body)?;

        let mut merged = Vec::with_capacity(regular.len() + algo.len());
        let mut seen = HashSet::with_capacity(regular.len() + algo.len());

        for order in regular.into_iter().chain(algo) {
            let key = (
                order.category,
                order.exchange_order_id,
                order.exchange_algo_id,
                order.client_order_id.clone(),
            );
            if seen.insert(key) {
                merged.push(order);
            }
        }

        Ok(merged)
    }

    async fn cancel_order(&self, query: OrderQuery) -> Result<UnifiedOrder, ExchangeError> {
        match query.category {
            Some(OrderCategory::Regular) => self.cancel_regular_order(&query).await,
            Some(OrderCategory::AlgoConditional) => self.cancel_algo_order(&query).await,
            None => {
                if query.exchange_algo_id.is_some() {
                    return self.cancel_algo_order(&query).await;
                }
                match self.cancel_regular_order(&query).await {
                    Ok(order) => Ok(order),
                    Err(ExchangeError::OrderNotFound) => self.cancel_algo_order(&query).await,
                    Err(err) => Err(err),
                }
            }
        }
    }

    async fn cancel_all_open_orders(&self, symbol: &str) -> Result<u32, ExchangeError> {
        let normalized = symbol.trim().to_ascii_uppercase();
        let params = vec![("symbol".to_owned(), normalized)];

        let (_regular_body, _algo_body) = tokio::try_join!(
            self.client.send_fapi(
                Method::DELETE,
                "/fapi/v1/allOpenOrders",
                SecurityMode::Signed,
                params.clone(),
                true,
            ),
            self.client.send_fapi(
                Method::DELETE,
                "/fapi/v1/algoOpenOrders",
                SecurityMode::Signed,
                params,
                true,
            ),
        )?;

        Ok(0)
    }

    async fn get_klines(&self, req: KlinesRequest) -> Result<Vec<CandleBar>, ExchangeError> {
        let mut params = vec![
            ("symbol".to_owned(), req.symbol.trim().to_ascii_uppercase()),
            ("interval".to_owned(), req.interval.trim().to_owned()),
        ];
        if let Some(start) = req.start_time_ms {
            params.push(("startTime".to_owned(), start.to_string()));
        }
        if let Some(end) = req.end_time_ms {
            params.push(("endTime".to_owned(), end.to_string()));
        }
        if let Some(limit) = req.limit {
            params.push(("limit".to_owned(), limit.to_string()));
        }

        let body = self
            .client
            .send_fapi(Method::GET, "/fapi/v1/klines", SecurityMode::None, params, true)
            .await?;
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
            .unwrap_or(0);
        BinanceResponseParser::parse_klines(&body, now_ms)
    }

    async fn get_funding_rates(&self, req: FundingRateRequest) -> Result<Vec<FundingRatePoint>, ExchangeError> {
        let mut params = Vec::new();
        if let Some(sym) = req.symbol.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            params.push(("symbol".to_owned(), sym.to_ascii_uppercase()));
        }
        if let Some(start) = req.start_time_ms {
            params.push(("startTime".to_owned(), start.to_string()));
        }
        if let Some(end) = req.end_time_ms {
            params.push(("endTime".to_owned(), end.to_string()));
        }
        if let Some(limit) = req.limit {
            params.push(("limit".to_owned(), limit.to_string()));
        }

        let body = self
            .client
            .send_fapi(Method::GET, "/fapi/v1/fundingRate", SecurityMode::None, params, true)
            .await?;
        BinanceResponseParser::parse_funding_rates(&body)
    }

    async fn get_open_interest_hist(&self, req: OpenInterestRequest) -> Result<Vec<OpenInterestPoint>, ExchangeError> {
        let mut params = vec![
            ("symbol".to_owned(), req.symbol.trim().to_ascii_uppercase()),
            ("period".to_owned(), req.period.trim().to_owned()),
        ];
        if let Some(limit) = req.limit {
            params.push(("limit".to_owned(), limit.to_string()));
        }
        if let Some(start) = req.start_time_ms {
            params.push(("startTime".to_owned(), start.to_string()));
        }
        if let Some(end) = req.end_time_ms {
            params.push(("endTime".to_owned(), end.to_string()));
        }

        let body = self
            .client
            .send_fapi(
                Method::GET,
                "/futures/data/openInterestHist",
                SecurityMode::None,
                params,
                true,
            )
            .await?;
        BinanceResponseParser::parse_open_interest_hist(&body)
    }

    async fn get_income_history(&self, req: IncomeHistoryRequest) -> Result<Vec<IncomeRecord>, ExchangeError> {
        if !self.client.has_credentials() {
            return Err(ExchangeError::AuthenticationFailed);
        }

        let mut params = Vec::new();
        if let Some(sym) = req.symbol.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            params.push(("symbol".to_owned(), sym.to_ascii_uppercase()));
        }
        if let Some(ref income_type) = req.income_type {
            params.push(("incomeType".to_owned(), income_type.as_binance_str().to_owned()));
        }
        if let Some(start) = req.start_time_ms {
            params.push(("startTime".to_owned(), start.to_string()));
        }
        if let Some(end) = req.end_time_ms {
            params.push(("endTime".to_owned(), end.to_string()));
        }
        let limit = req.limit.unwrap_or(1000).clamp(1, 1000);
        params.push(("limit".to_owned(), limit.to_string()));

        let body = self
            .client
            .send_fapi(Method::GET, "/fapi/v1/income", SecurityMode::Signed, params, true)
            .await?;
        BinanceResponseParser::parse_income_history(&body)
    }

    async fn create_user_stream_key(&self) -> Result<String, ExchangeError> {
        let body = self
            .client
            .send_fapi(
                Method::POST,
                "/fapi/v1/listenKey",
                SecurityMode::ApiKeyOnly,
                vec![],
                true,
            )
            .await?;
        BinanceResponseParser::parse_listen_key(&body)
    }

    async fn keepalive_user_stream_key(&self, _key: &str) -> Result<(), ExchangeError> {
        let _ = self
            .client
            .send_fapi(
                Method::PUT,
                "/fapi/v1/listenKey",
                SecurityMode::ApiKeyOnly,
                vec![],
                true,
            )
            .await?;
        Ok(())
    }

    async fn close_user_stream_key(&self, _key: &str) -> Result<(), ExchangeError> {
        let _ = self
            .client
            .send_fapi(
                Method::DELETE,
                "/fapi/v1/listenKey",
                SecurityMode::ApiKeyOnly,
                vec![],
                true,
            )
            .await?;
        Ok(())
    }
}

fn position_mode_label(dual_side_position: bool) -> String {
    if dual_side_position {
        "HEDGE".to_owned()
    } else {
        "ONE_WAY".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::str::FromStr;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use rust_decimal::Decimal;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

    use super::*;
    use crate::exchange::connectors::binance::client::sign_hmac_sha256;
    use crate::exchange::types::{OrderSide, OrderStatus, OrderType, PositionSide};

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).expect("decimal")
    }

    fn test_creds() -> ExchangeCredentials {
        ExchangeCredentials::new("test_api_key_1234", "test_api_secret_5678", None)
    }

    fn test_connector(server: &MockServer, is_testnet: bool) -> BinanceConnector {
        let cfg = BinanceClientConfig::with_urls(server.uri(), server.uri(), server.uri());
        BinanceConnector::new_authenticated(is_testnet, cfg, test_creds()).expect("connector")
    }

    fn exchange_info_json() -> serde_json::Value {
        serde_json::json!({
            "symbols": [{
                "symbol": "BTCUSDT",
                "status": "TRADING",
                "contractType": "PERPETUAL",
                "baseAsset": "BTC",
                "quoteAsset": "USDT",
                "marginAsset": "USDT",
                "pricePrecision": 2,
                "quantityPrecision": 3,
                "triggerProtect": "0.15",
                "filters": [
                    {"filterType": "PRICE_FILTER", "tickSize": "0.10"},
                    {"filterType": "LOT_SIZE", "stepSize": "0.001", "minQty": "0.001", "maxQty": "1000"},
                    {"filterType": "MIN_NOTIONAL", "notional": "5.0"}
                ]
            }]
        })
    }

    struct SequenceResponder {
        calls: AtomicUsize,
    }

    impl Respond for SequenceResponder {
        fn respond(&self, _request: &Request) -> ResponseTemplate {
            let idx = self.calls.fetch_add(1, Ordering::SeqCst);
            if idx == 0 {
                ResponseTemplate::new(400).set_body_json(serde_json::json!({
                    "code": -1021,
                    "msg": "Timestamp for this request is outside of the recvWindow."
                }))
            } else {
                ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "feeTier": 0,
                    "canTrade": true,
                    "canDeposit": true,
                    "canWithdraw": true,
                    "dualSidePosition": false,
                    "multiAssetsMargin": false
                }))
            }
        }
    }

    #[tokio::test]
    async fn post_orders_use_form_urlencoded_body_and_route_regular_vs_algo() {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/fapi/v1/accountConfig"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "feeTier": 0,
                "canTrade": true,
                "dualSidePosition": false,
                "multiAssetsMargin": false
            })))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/fapi/v1/exchangeInfo"))
            .respond_with(ResponseTemplate::new(200).set_body_json(exchange_info_json()))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/fapi/v1/order"))
            .and(header("x-mbx-apikey", "test_api_key_1234"))
            .and(header("content-type", "application/x-www-form-urlencoded"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "orderId": 22542179,
                "clientOrderId": "CR_TRD1_ENTRY",
                "symbol": "BTCUSDT",
                "side": "BUY",
                "positionSide": "BOTH",
                "type": "LIMIT",
                "origType": "LIMIT",
                "status": "NEW",
                "timeInForce": "GTC",
                "price": "64050.4",
                "avgPrice": "0.00000",
                "origQty": "0.015",
                "executedQty": "0",
                "reduceOnly": false,
                "closePosition": false,
                "workingType": "CONTRACT_PRICE",
                "priceProtect": false,
                "updateTime": 1750485492076_i64
            })))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/fapi/v1/algoOrder"))
            .and(header("x-mbx-apikey", "test_api_key_1234"))
            .and(header("content-type", "application/x-www-form-urlencoded"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "algoId": 2146760,
                "clientAlgoId": "CR_TRD1_SL",
                "algoType": "CONDITIONAL",
                "orderType": "STOP_MARKET",
                "symbol": "BTCUSDT",
                "side": "SELL",
                "positionSide": "BOTH",
                "quantity": "0.015",
                "algoStatus": "NEW",
                "triggerPrice": "63000.2",
                "workingType": "MARK_PRICE",
                "closePosition": false,
                "priceProtect": false,
                "reduceOnly": true,
                "updateTime": 1750485492076_i64
            })))
            .mount(&server)
            .await;

        let connector = test_connector(&server, false);

        let mut limit_req = PlaceOrderRequest::limit("BTCUSDT", OrderSide::Buy, dec("0.0159"), dec("64050.37"));
        limit_req.client_order_id = Some("CR_TRD1_ENTRY".to_owned());
        let regular_order = connector.place_order(limit_req).await.expect("place LIMIT");
        assert_eq!(regular_order.category, OrderCategory::Regular);
        assert_eq!(regular_order.exchange_order_id, Some(22542179));
        assert_eq!(regular_order.status, OrderStatus::New);
        assert_eq!(regular_order.position_side, PositionSide::Both);

        let sl_req = PlaceOrderRequest {
            symbol: "BTCUSDT".to_owned(),
            side: OrderSide::Sell,
            position_side: None,
            order_type: OrderType::StopMarket,
            time_in_force: None,
            quantity: Some(dec("0.0159")),
            price: None,
            trigger_price: Some(dec("63000.16")),
            activate_price: None,
            callback_rate: None,
            working_type: None,
            reduce_only: true,
            close_position: false,
            price_protect: false,
            client_order_id: Some("CR_TRD1_SL".to_owned()),
            reference_price: None,
        };
        let algo_order = connector.place_order(sl_req).await.expect("place STOP_MARKET");
        assert_eq!(algo_order.category, OrderCategory::AlgoConditional);
        assert_eq!(algo_order.exchange_algo_id, Some(2146760));

        let recorded = server.received_requests().await.expect("recorded");
        let post_regular = recorded
            .iter()
            .find(|r| r.url.path() == "/fapi/v1/order")
            .expect("post regular");
        assert!(post_regular.url.query().is_none(), "POST must not use query string");
        let reg_body = String::from_utf8_lossy(&post_regular.body);
        let reg_map: HashMap<String, String> = serde_urlencoded::from_str(&reg_body).expect("form body");
        assert_eq!(reg_map.get("price").map(String::as_str), Some("64050.4"));
        assert_eq!(reg_map.get("quantity").map(String::as_str), Some("0.015"));
        assert!(reg_map.contains_key("signature"));

        let post_algo = recorded
            .iter()
            .find(|r| r.url.path() == "/fapi/v1/algoOrder")
            .expect("post algo");
        assert!(post_algo.url.query().is_none(), "POST must not use query string");
        let algo_body = String::from_utf8_lossy(&post_algo.body);
        let algo_map: HashMap<String, String> = serde_urlencoded::from_str(&algo_body).expect("form body");
        assert_eq!(algo_map.get("algoType").map(String::as_str), Some("CONDITIONAL"));
        assert_eq!(algo_map.get("triggerPrice").map(String::as_str), Some("63000.2"));
        assert_eq!(algo_map.get("workingType").map(String::as_str), Some("MARK_PRICE"));
        assert_eq!(algo_map.get("clientAlgoId").map(String::as_str), Some("CR_TRD1_SL"));

        // Verify exact HMAC signature against payload excluding `&signature=`
        let (unsigned_part, sig_part) = algo_body.rsplit_once("&signature=").expect("signature suffix");
        assert_eq!(
            sign_hmac_sha256("test_api_secret_5678", unsigned_part).unwrap(),
            sig_part
        );
    }

    #[tokio::test]
    async fn retries_1021_with_new_timestamp_and_fresh_hmac_inside_loop() {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/fapi/v1/accountConfig"))
            .respond_with(SequenceResponder {
                calls: AtomicUsize::new(0),
            })
            .mount(&server)
            .await;

        let connector = test_connector(&server, false);
        let cfg = connector.get_account_config().await.expect("retry succeeds");
        assert!(cfg.can_trade);

        let recorded = server.received_requests().await.expect("recorded");
        let config_reqs: Vec<_> = recorded
            .iter()
            .filter(|r| r.url.path() == "/fapi/v1/accountConfig")
            .collect();
        assert_eq!(config_reqs.len(), 2);

        let q1: HashMap<String, String> = serde_urlencoded::from_str(config_reqs[0].url.query().unwrap()).unwrap();
        let q2: HashMap<String, String> = serde_urlencoded::from_str(config_reqs[1].url.query().unwrap()).unwrap();
        let ts1: i64 = q1["timestamp"].parse().unwrap();
        let ts2: i64 = q2["timestamp"].parse().unwrap();
        assert!(ts2 > ts1, "retry must generate strictly newer timestamp");
        assert_ne!(q1["signature"], q2["signature"], "retry must recompute HMAC");
    }

    #[tokio::test]
    async fn listen_key_is_unsigned_api_key_only_and_rate_limits_are_tracked() {
        let server = MockServer::start().await;

        Mock::given(method("POST"))
            .and(path("/fapi/v1/listenKey"))
            .and(header("x-mbx-apikey", "test_api_key_1234"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("X-MBX-USED-WEIGHT-1M", "42")
                    .insert_header("X-MBX-ORDER-COUNT-10S", "3")
                    .insert_header("X-MBX-ORDER-COUNT-1M", "9")
                    .set_body_json(serde_json::json!({ "listenKey": "abcListenKey123" })),
            )
            .mount(&server)
            .await;

        let connector = test_connector(&server, false);
        let key = connector.create_user_stream_key().await.expect("listen key");
        assert_eq!(key, "abcListenKey123");

        let limits = connector.client().rate_limit_snapshot();
        assert_eq!(limits.used_weight_1m, 42);
        assert_eq!(limits.order_count_10s, 3);
        assert_eq!(limits.order_count_1m, 9);

        let recorded = server.received_requests().await.expect("recorded");
        let req = &recorded[0];
        assert!(req.url.query().is_none(), "listenKey must not send query params");
        assert!(req.body.is_empty(), "listenKey must not send timestamp/signature body");
    }

    #[tokio::test]
    async fn verify_credentials_checks_sapi_on_mainnet_and_skips_sapi_on_testnet() {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/sapi/v1/account/apiRestrictions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "enableWithdrawals": true,
                "enableFutures": true
            })))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/fapi/v3/account"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "totalInitialMargin": "0",
                "totalMaintMargin": "0",
                "totalWalletBalance": "100",
                "totalUnrealizedProfit": "0",
                "totalMarginBalance": "100",
                "availableBalance": "100"
            })))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/fapi/v1/accountConfig"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "feeTier": 0,
                "canTrade": true,
                "dualSidePosition": true,
                "multiAssetsMargin": true
            })))
            .mount(&server)
            .await;

        let mainnet = test_connector(&server, false);
        assert_eq!(
            mainnet.verify_credentials().await,
            Err(ExchangeError::WithdrawalPermissionForbidden)
        );

        let testnet = test_connector(&server, true);
        let verification = testnet
            .verify_credentials()
            .await
            .expect("testnet verifies without SAPI");
        assert!(verification.can_trade);
        assert!(verification.enable_futures);
        assert!(!verification.enable_withdrawals);
        assert_eq!(verification.position_mode, "HEDGE");
        assert!(verification.multi_assets_margin);
    }

    #[tokio::test]
    async fn open_orders_merges_regular_and_algo_and_cancel_all_propagates_errors() {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/fapi/v1/openOrders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([{
                "orderId": 101,
                "clientOrderId": "CR_ENTRY",
                "symbol": "BTCUSDT",
                "side": "BUY",
                "positionSide": "BOTH",
                "type": "LIMIT",
                "status": "NEW",
                "timeInForce": "GTC",
                "price": "64000",
                "origQty": "0.1",
                "executedQty": "0",
                "avgPrice": "0",
                "reduceOnly": false,
                "closePosition": false
            }])))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/fapi/v1/openAlgoOrders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([{
                "algoId": 202,
                "clientAlgoId": "CR_SL",
                "algoType": "CONDITIONAL",
                "orderType": "STOP_MARKET",
                "symbol": "BTCUSDT",
                "side": "SELL",
                "positionSide": "BOTH",
                "quantity": "0.1",
                "algoStatus": "NEW",
                "triggerPrice": "63000",
                "workingType": "MARK_PRICE",
                "closePosition": false,
                "reduceOnly": true
            }])))
            .mount(&server)
            .await;

        Mock::given(method("DELETE"))
            .and(path("/fapi/v1/allOpenOrders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"code": 200, "msg": "done"})))
            .mount(&server)
            .await;

        Mock::given(method("DELETE"))
            .and(path("/fapi/v1/algoOpenOrders"))
            .respond_with(
                ResponseTemplate::new(400)
                    .set_body_json(serde_json::json!({"code": -5047, "msg": "algo cancel error"})),
            )
            .mount(&server)
            .await;

        let connector = test_connector(&server, false);
        let orders = connector
            .get_open_orders(Some("BTCUSDT"))
            .await
            .expect("merged open orders");
        assert_eq!(orders.len(), 2);
        assert!(
            orders
                .iter()
                .any(|o| o.category == OrderCategory::Regular && o.exchange_order_id == Some(101))
        );
        assert!(
            orders
                .iter()
                .any(|o| o.category == OrderCategory::AlgoConditional && o.exchange_algo_id == Some(202))
        );

        let cancel_res = connector.cancel_all_open_orders("BTCUSDT").await;
        assert!(matches!(
            cancel_res,
            Err(ExchangeError::AlgoOrderRejected { code: -5047, .. })
        ));
    }

    #[tokio::test]
    async fn signed_leverage_brackets_v3_snapshot_positions_mark_price_and_rate_limit() {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/fapi/v1/leverageBracket"))
            .and(header("x-mbx-apikey", "test_api_key_1234"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([{
                "symbol": "BTCUSDT",
                "brackets": [{
                    "bracket": 1,
                    "initialLeverage": 125,
                    "notionalCap": 50000,
                    "notionalFloor": 0,
                    "maintMarginRatio": 0.004,
                    "cum": 0
                }]
            }])))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/fapi/v3/account"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "totalInitialMargin": "10.00",
                "totalMaintMargin": "2.50",
                "totalWalletBalance": "1000.00",
                "totalUnrealizedProfit": "25.50",
                "totalMarginBalance": "1025.50",
                "availableBalance": "990.00"
            })))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/fapi/v1/accountConfig"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "feeTier": 0,
                "canTrade": true,
                "dualSidePosition": false,
                "multiAssetsMargin": false
            })))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/fapi/v3/positionRisk"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([{
                "symbol": "BTCUSDT",
                "positionSide": "BOTH",
                "positionAmt": "0.100",
                "entryPrice": "64000.0",
                "breakEvenPrice": "64050.0",
                "markPrice": "64255.0",
                "unRealizedProfit": "25.50",
                "liquidationPrice": "58000.0",
                "isolatedMargin": "0",
                "notional": "6425.5",
                "marginAsset": "USDT",
                "initialMargin": "642.55",
                "maintMargin": "25.70",
                "updateTime": 1750485492076_i64
            }])))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/fapi/v1/premiumIndex"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "symbol": "BTCUSDT",
                "markPrice": "64255.0",
                "indexPrice": "64250.0",
                "lastFundingRate": "0.0001",
                "nextFundingTime": 1750502400000_i64,
                "time": 1750485492076_i64
            })))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/fapi/v2/ticker/price"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "symbol": "BTCUSDT",
                "price": "64260.0",
                "time": 1750485492076_i64
            })))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/fapi/v1/klines"))
            .respond_with(
                ResponseTemplate::new(418)
                    .insert_header("Retry-After", "120")
                    .set_body_json(serde_json::json!({
                        "code": -1003,
                        "msg": "Way too many requests; IP banned."
                    })),
            )
            .mount(&server)
            .await;

        let connector = test_connector(&server, false);

        let brackets = connector.get_leverage_brackets("BTCUSDT").await.expect("brackets");
        assert_eq!(brackets.len(), 1);
        assert_eq!(brackets[0].initial_leverage, 125);

        let snap = connector.get_account_snapshot().await.expect("snapshot");
        assert_eq!(snap.total_margin_balance, dec("1025.50"));
        assert_eq!(snap.available_balance, dec("990.00"));

        let positions = connector.get_positions(Some("BTCUSDT")).await.expect("positions");
        assert_eq!(positions.len(), 1);
        assert_eq!(positions[0].unrealized_pnl, dec("25.50"));

        let quote = connector.get_mark_price("BTCUSDT").await.expect("mark price");
        assert_eq!(quote.mark_price, dec("64255.0"));
        assert_eq!(quote.ticker_price, Some(dec("64260.0")));

        let banned = connector
            .get_klines(KlinesRequest {
                symbol: "BTCUSDT".to_owned(),
                interval: "1m".to_owned(),
                start_time_ms: None,
                end_time_ms: None,
                limit: Some(10),
            })
            .await;
        assert_eq!(
            banned,
            Err(ExchangeError::RateLimited {
                retry_after_ms: 120_000
            })
        );

        // Public connector refuses signed get_leverage_brackets without credentials
        let public_conn = BinanceConnector::new_public(
            false,
            BinanceClientConfig::with_urls(server.uri(), server.uri(), server.uri()),
        )
        .unwrap();
        assert_eq!(
            public_conn.get_leverage_brackets("BTCUSDT").await,
            Err(ExchangeError::AuthenticationFailed)
        );
    }
}
