use std::collections::HashMap;
use std::str::FromStr;
use std::sync::atomic::{AtomicUsize, Ordering};

use app::exchange::connectors::binance::client::{BinanceClientConfig, sign_hmac_sha256};
use app::exchange::connectors::binance::parser::BinanceResponseParser;
use app::exchange::connectors::binance::validator::BinanceValidator;
use app::exchange::{
    BinanceConnector, ExchangeConnector, ExchangeCredentials, ExchangeError, IncomeHistoryRequest, IncomeType,
    MockConnector, MockFault, MockStreamAdapter, NormalizedStreamEvent, OrderCategory, OrderSide, OrderStatus,
    OrderType, PlaceOrderRequest, PositionSide, StreamAdapter, TimeInForce, UnifiedOrder, WorkingType,
};
use futures_util::StreamExt;
use rust_decimal::Decimal;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

const API_KEY: &str = "test_api_key_contract";
const API_SECRET: &str = "test_api_secret_contract_hmac_key";

const FIXTURE_API_RESTRICTIONS_OK: &str = include_str!("fixtures/binance/api_restrictions_ok.json");
const FIXTURE_API_RESTRICTIONS_WITHDRAW: &str = include_str!("fixtures/binance/api_restrictions_withdraw.json");
const FIXTURE_ACCOUNT_V3: &str = include_str!("fixtures/binance/account_v3.json");
const FIXTURE_ACCOUNT_CONFIG_ONEWAY: &str = include_str!("fixtures/binance/account_config_oneway.json");
const FIXTURE_ACCOUNT_CONFIG_HEDGE: &str = include_str!("fixtures/binance/account_config_hedge.json");
const FIXTURE_POSITION_RISK_V3: &str = include_str!("fixtures/binance/position_risk_v3.json");
const FIXTURE_TICKER_PRICE_V2: &str = include_str!("fixtures/binance/ticker_price_v2.json");
const FIXTURE_EXCHANGE_INFO: &str = include_str!("fixtures/binance/exchange_info.json");
const FIXTURE_LEVERAGE_BRACKET: &str = include_str!("fixtures/binance/leverage_bracket.json");
const FIXTURE_ORDER_REGULAR_FILLED: &str = include_str!("fixtures/binance/order_regular_filled.json");
const FIXTURE_ALGO_ORDER_CREATED: &str = include_str!("fixtures/binance/algo_order_created.json");
const FIXTURE_OPEN_ORDERS_REGULAR: &str = include_str!("fixtures/binance/open_orders_regular.json");
const FIXTURE_OPEN_ALGO_ORDERS: &str = include_str!("fixtures/binance/open_algo_orders.json");
const FIXTURE_ERROR_1021: &str = include_str!("fixtures/binance/error_1021.json");
const FIXTURE_ERROR_2021: &str = include_str!("fixtures/binance/error_2021.json");
const FIXTURE_ERROR_4067: &str = include_str!("fixtures/binance/error_4067.json");
const FIXTURE_ERROR_4068: &str = include_str!("fixtures/binance/error_4068.json");
const FIXTURE_ERROR_5047: &str = include_str!("fixtures/binance/error_5047.json");

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).expect("valid decimal")
}

fn test_creds() -> ExchangeCredentials {
    ExchangeCredentials::new(API_KEY, API_SECRET, None)
}

fn test_connector(server: &MockServer, is_testnet: bool) -> BinanceConnector {
    let mut cfg = BinanceClientConfig::with_urls(server.uri(), server.uri(), server.uri());
    cfg.base_backoff_ms = 5;
    cfg.max_retries = 2;
    BinanceConnector::new_authenticated(is_testnet, cfg, test_creds()).expect("binance connector")
}

fn parse_form_urlencoded(bytes: &[u8]) -> HashMap<String, String> {
    serde_urlencoded::from_bytes(bytes).expect("form urlencoded body")
}

fn parse_query_map(req: &Request) -> HashMap<String, String> {
    req.url.query_pairs().into_owned().collect()
}

struct Timestamp1021OnceResponder {
    calls: AtomicUsize,
}

impl Respond for Timestamp1021OnceResponder {
    fn respond(&self, _request: &Request) -> ResponseTemplate {
        let idx = self.calls.fetch_add(1, Ordering::SeqCst);
        if idx == 0 {
            ResponseTemplate::new(400).set_body_raw(FIXTURE_ERROR_1021, "application/json")
        } else {
            ResponseTemplate::new(200).set_body_raw(FIXTURE_ACCOUNT_CONFIG_ONEWAY, "application/json")
        }
    }
}

#[tokio::test]
async fn regular_and_algo_orders_use_form_urlencoded_body_not_query_string() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/fapi/v1/accountConfig"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ACCOUNT_CONFIG_ONEWAY, "application/json"))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/fapi/v1/exchangeInfo"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_EXCHANGE_INFO, "application/json"))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/fapi/v1/order"))
        .and(header("x-mbx-apikey", API_KEY))
        .and(header("content-type", "application/x-www-form-urlencoded"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ORDER_REGULAR_FILLED, "application/json"))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/fapi/v1/algoOrder"))
        .and(header("x-mbx-apikey", API_KEY))
        .and(header("content-type", "application/x-www-form-urlencoded"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ALGO_ORDER_CREATED, "application/json"))
        .mount(&server)
        .await;

    let connector = test_connector(&server, false);

    // 1. Regular MARKET order
    let market_req = PlaceOrderRequest::market("BTCUSDT", OrderSide::Buy, dec("0.015"));
    let market_res = connector.place_order(market_req).await.expect("market order");
    assert_eq!(market_res.category, OrderCategory::Regular);
    assert_eq!(market_res.status, OrderStatus::Filled);

    // 2. Regular LIMIT order
    let limit_req = PlaceOrderRequest::limit("BTCUSDT", OrderSide::Buy, dec("0.015"), dec("64050.4"));
    let limit_res = connector.place_order(limit_req).await.expect("limit order");
    assert_eq!(limit_res.category, OrderCategory::Regular);

    // 3. Algo STOP_MARKET order
    let mut sl_req = PlaceOrderRequest::market("BTCUSDT", OrderSide::Sell, dec("0.015"));
    sl_req.order_type = OrderType::StopMarket;
    sl_req.trigger_price = Some(dec("62500.0"));
    sl_req.working_type = Some(WorkingType::MarkPrice);
    sl_req.reduce_only = true;
    sl_req.price_protect = true;
    sl_req.client_order_id = Some("CR_TRD1_SL".to_owned());
    let sl_res = connector.place_order(sl_req).await.expect("stop market algo order");
    assert_eq!(sl_res.category, OrderCategory::AlgoConditional);
    assert_eq!(sl_res.exchange_algo_id, Some(2146760));

    // 4. Algo TAKE_PROFIT_MARKET order
    let mut tp_req = PlaceOrderRequest::market("BTCUSDT", OrderSide::Sell, dec("0.015"));
    tp_req.order_type = OrderType::TakeProfitMarket;
    tp_req.trigger_price = Some(dec("68000.0"));
    tp_req.working_type = Some(WorkingType::ContractPrice);
    tp_req.reduce_only = true;
    connector.place_order(tp_req).await.expect("tp market algo order");

    // 5. Algo TRAILING_STOP_MARKET order
    let mut trail_req = PlaceOrderRequest::market("BTCUSDT", OrderSide::Sell, dec("0.015"));
    trail_req.order_type = OrderType::TrailingStopMarket;
    trail_req.activate_price = Some(dec("66000.0"));
    trail_req.callback_rate = Some(dec("1.5"));
    trail_req.working_type = Some(WorkingType::MarkPrice);
    trail_req.reduce_only = true;
    connector
        .place_order(trail_req)
        .await
        .expect("trailing stop algo order");

    let recorded = server.received_requests().await.expect("recorded requests");
    let regular_posts: Vec<_> = recorded
        .iter()
        .filter(|r| r.method == "POST" && r.url.path() == "/fapi/v1/order")
        .collect();
    let algo_posts: Vec<_> = recorded
        .iter()
        .filter(|r| r.method == "POST" && r.url.path() == "/fapi/v1/algoOrder")
        .collect();

    assert_eq!(regular_posts.len(), 2);
    assert_eq!(algo_posts.len(), 3);

    for req in regular_posts.iter().chain(algo_posts.iter()) {
        assert!(
            req.url.query().is_none(),
            "POST {} must not put params in query string",
            req.url.path()
        );
        let form = parse_form_urlencoded(&req.body);
        assert!(form.contains_key("timestamp"));
        assert!(form.contains_key("signature"));
    }

    let market_form = parse_form_urlencoded(&regular_posts[0].body);
    assert_eq!(market_form.get("type").map(String::as_str), Some("MARKET"));

    let limit_form = parse_form_urlencoded(&regular_posts[1].body);
    assert_eq!(limit_form.get("type").map(String::as_str), Some("LIMIT"));
    assert_eq!(limit_form.get("price").map(String::as_str), Some("64050.4"));

    let sl_form = parse_form_urlencoded(&algo_posts[0].body);
    assert_eq!(sl_form.get("algoType").map(String::as_str), Some("CONDITIONAL"));
    assert_eq!(sl_form.get("type").map(String::as_str), Some("STOP_MARKET"));
    assert_eq!(sl_form.get("triggerPrice").map(String::as_str), Some("62500"));
    assert_eq!(sl_form.get("workingType").map(String::as_str), Some("MARK_PRICE"));

    let tp_form = parse_form_urlencoded(&algo_posts[1].body);
    assert_eq!(tp_form.get("algoType").map(String::as_str), Some("CONDITIONAL"));
    assert_eq!(tp_form.get("type").map(String::as_str), Some("TAKE_PROFIT_MARKET"));
    assert_eq!(tp_form.get("triggerPrice").map(String::as_str), Some("68000"));
    assert_eq!(tp_form.get("workingType").map(String::as_str), Some("CONTRACT_PRICE"));

    let trail_form = parse_form_urlencoded(&algo_posts[2].body);
    assert_eq!(trail_form.get("algoType").map(String::as_str), Some("CONDITIONAL"));
    assert_eq!(trail_form.get("type").map(String::as_str), Some("TRAILING_STOP_MARKET"));
    assert_eq!(trail_form.get("activatePrice").map(String::as_str), Some("66000"));
    assert_eq!(trail_form.get("callbackRate").map(String::as_str), Some("1.5"));
    assert_eq!(trail_form.get("workingType").map(String::as_str), Some("MARK_PRICE"));
}

#[tokio::test]
async fn retries_1021_with_fresh_timestamp_and_recomputed_hmac_signature() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/fapi/v1/accountConfig"))
        .respond_with(Timestamp1021OnceResponder {
            calls: AtomicUsize::new(0),
        })
        .expect(2)
        .mount(&server)
        .await;

    let connector = test_connector(&server, false);
    let config = connector
        .get_account_config()
        .await
        .expect("second attempt succeeds after -1021");
    assert!(!config.dual_side_position);
    assert!(config.can_trade);

    let recorded = server.received_requests().await.expect("recorded requests");
    let config_requests: Vec<_> = recorded
        .iter()
        .filter(|r| r.url.path() == "/fapi/v1/accountConfig")
        .collect();
    assert_eq!(config_requests.len(), 2);

    let first_q = parse_query_map(config_requests[0]);
    let second_q = parse_query_map(config_requests[1]);

    let ts1: i64 = first_q["timestamp"].parse().expect("first timestamp");
    let ts2: i64 = second_q["timestamp"].parse().expect("second timestamp");
    assert!(ts2 > ts1, "retry timestamp {ts2} must advance beyond {ts1}");

    let sig1 = &first_q["signature"];
    let sig2 = &second_q["signature"];
    assert_ne!(sig1, sig2, "recomputed HMAC signature must differ for new timestamp");

    let raw_query_2 = config_requests[1].url.query().expect("retry query string");
    let unsigned_query_2 = raw_query_2
        .split('&')
        .filter(|part| !part.starts_with("signature="))
        .collect::<Vec<_>>()
        .join("&");
    let expected_sig2 = sign_hmac_sha256(API_SECRET, &unsigned_query_2).expect("hmac");
    assert_eq!(sig2, &expected_sig2);
}

#[tokio::test]
async fn listen_key_endpoints_use_api_key_only_without_timestamp_or_signature() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/fapi/v1/listenKey"))
        .and(header("x-mbx-apikey", API_KEY))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "listenKey": "pqia91ma19a5s61cv6a81va65sdf19v8a65a1a5s61cv6a81va65sdf19v8a65a1"
        })))
        .mount(&server)
        .await;

    Mock::given(method("PUT"))
        .and(path("/fapi/v1/listenKey"))
        .and(header("x-mbx-apikey", API_KEY))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
        .mount(&server)
        .await;

    Mock::given(method("DELETE"))
        .and(path("/fapi/v1/listenKey"))
        .and(header("x-mbx-apikey", API_KEY))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
        .mount(&server)
        .await;

    let connector = test_connector(&server, false);
    let key = connector.create_user_stream_key().await.expect("create listenKey");
    connector
        .keepalive_user_stream_key(&key)
        .await
        .expect("keepalive listenKey");
    connector.close_user_stream_key(&key).await.expect("close listenKey");

    let recorded = server.received_requests().await.expect("recorded requests");
    assert_eq!(recorded.len(), 3);
    for req in recorded {
        assert!(req.url.query().is_none(), "listenKey must not have query params");
        assert!(req.body.is_empty(), "listenKey must not have body params");
    }
}

#[tokio::test]
async fn get_open_orders_merges_regular_and_algo_with_distinct_categories() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/fapi/v1/openOrders"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_OPEN_ORDERS_REGULAR, "application/json"))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/fapi/v1/openAlgoOrders"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_OPEN_ALGO_ORDERS, "application/json"))
        .mount(&server)
        .await;

    let connector = test_connector(&server, false);
    let orders = connector
        .get_open_orders(Some("BTCUSDT"))
        .await
        .expect("merged open orders");

    assert_eq!(orders.len(), 2);
    assert!(orders.iter().any(|o| {
        o.category == OrderCategory::Regular
            && o.exchange_order_id == Some(22542180)
            && o.order_type == OrderType::Limit
    }));
    assert!(orders.iter().any(|o| {
        o.category == OrderCategory::AlgoConditional
            && o.exchange_algo_id == Some(2146760)
            && o.order_type == OrderType::StopMarket
    }));
}

#[tokio::test]
async fn cancel_all_open_orders_calls_both_endpoints_and_surfaces_errors() {
    let server = MockServer::start().await;

    Mock::given(method("DELETE"))
        .and(path("/fapi/v1/allOpenOrders"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "code": 200,
            "msg": "The operation of cancel all open order is done."
        })))
        .mount(&server)
        .await;

    Mock::given(method("DELETE"))
        .and(path("/fapi/v1/algoOpenOrders"))
        .respond_with(ResponseTemplate::new(400).set_body_raw(FIXTURE_ERROR_5047, "application/json"))
        .mount(&server)
        .await;

    let connector = test_connector(&server, false);
    let err = connector
        .cancel_all_open_orders("BTCUSDT")
        .await
        .expect_err("algoOpenOrders failure must not be swallowed");
    assert!(matches!(err, ExchangeError::AlgoOrderRejected { code: -5047, .. }));

    let server_ok = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path("/fapi/v1/allOpenOrders"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"code": 200, "msg": "done"})))
        .expect(1)
        .mount(&server_ok)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/fapi/v1/algoOpenOrders"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"code": 200, "msg": "done"})))
        .expect(1)
        .mount(&server_ok)
        .await;

    let connector_ok = test_connector(&server_ok, false);
    connector_ok
        .cancel_all_open_orders("BTCUSDT")
        .await
        .expect("both endpoints succeed");
}

#[tokio::test]
async fn get_leverage_brackets_uses_signed_user_data_and_parses_tiers() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/fapi/v1/leverageBracket"))
        .and(header("x-mbx-apikey", API_KEY))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_LEVERAGE_BRACKET, "application/json"))
        .mount(&server)
        .await;

    let connector = test_connector(&server, false);
    let brackets = connector
        .get_leverage_brackets("BTCUSDT")
        .await
        .expect("leverage brackets");
    assert_eq!(brackets.len(), 3);
    assert_eq!(brackets[0].bracket, 1);
    assert_eq!(brackets[0].initial_leverage, 125);
    assert_eq!(brackets[0].notional_cap, dec("50000"));

    let recorded = server.received_requests().await.expect("recorded requests");
    let query = parse_query_map(&recorded[0]);
    assert_eq!(query.get("symbol").map(String::as_str), Some("BTCUSDT"));
    assert!(query.contains_key("timestamp"));
    assert!(query.contains_key("signature"));
}

#[tokio::test]
async fn validator_rounding_and_dual_side_position_guard() {
    let rules = BinanceValidator::round_to_tick(dec("64050.44"), dec("0.10")).expect("tick round");
    assert_eq!(rules, dec("64050.4"));
    let floored = BinanceValidator::floor_to_step(dec("0.0159"), dec("0.001")).expect("step floor");
    assert_eq!(floored, dec("0.015"));

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/fapi/v1/exchangeInfo"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_EXCHANGE_INFO, "application/json"))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/fapi/v1/order"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ORDER_REGULAR_FILLED, "application/json"))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/fapi/v1/algoOrder"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ALGO_ORDER_CREATED, "application/json"))
        .mount(&server)
        .await;

    // One-Way mode: forces positionSide=BOTH even if LONG is passed, and rounds prices + floors qty
    Mock::given(method("GET"))
        .and(path("/fapi/v1/accountConfig"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ACCOUNT_CONFIG_ONEWAY, "application/json"))
        .mount(&server)
        .await;

    let oneway_connector = test_connector(&server, false);

    let mut limit_req = PlaceOrderRequest::limit("BTCUSDT", OrderSide::Buy, dec("0.0159"), dec("64050.44"));
    limit_req.position_side = Some(PositionSide::Long);
    oneway_connector
        .place_order(limit_req)
        .await
        .expect("one-way limit order");

    let mut sl_req = PlaceOrderRequest::market("BTCUSDT", OrderSide::Sell, dec("0.0159"));
    sl_req.order_type = OrderType::StopMarket;
    sl_req.trigger_price = Some(dec("62500.06"));
    sl_req.reduce_only = true;
    oneway_connector
        .place_order(sl_req)
        .await
        .expect("one-way stop market order");

    let mut trail_req = PlaceOrderRequest::market("BTCUSDT", OrderSide::Sell, dec("0.0159"));
    trail_req.order_type = OrderType::TrailingStopMarket;
    trail_req.activate_price = Some(dec("66000.14"));
    trail_req.callback_rate = Some(dec("1.2"));
    trail_req.reduce_only = true;
    oneway_connector
        .place_order(trail_req)
        .await
        .expect("one-way trailing stop order");

    let recorded = server.received_requests().await.expect("recorded");
    let regular_post = recorded
        .iter()
        .find(|r| r.method == "POST" && r.url.path() == "/fapi/v1/order")
        .expect("regular post");
    let regular_form = parse_form_urlencoded(&regular_post.body);
    assert_eq!(regular_form.get("positionSide").map(String::as_str), Some("BOTH"));
    assert_eq!(regular_form.get("price").map(String::as_str), Some("64050.4"));
    assert_eq!(regular_form.get("quantity").map(String::as_str), Some("0.015"));

    let algo_posts: Vec<_> = recorded
        .iter()
        .filter(|r| r.method == "POST" && r.url.path() == "/fapi/v1/algoOrder")
        .collect();
    let sl_form = parse_form_urlencoded(&algo_posts[0].body);
    assert_eq!(sl_form.get("triggerPrice").map(String::as_str), Some("62500.1"));
    assert_eq!(sl_form.get("quantity").map(String::as_str), Some("0.015"));

    let trail_form = parse_form_urlencoded(&algo_posts[1].body);
    assert_eq!(trail_form.get("activatePrice").map(String::as_str), Some("66000.1"));

    // Hedge mode: rejects BOTH / None and requires LONG or SHORT
    let hedge_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/fapi/v1/accountConfig"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ACCOUNT_CONFIG_HEDGE, "application/json"))
        .mount(&hedge_server)
        .await;
    Mock::given(method("GET"))
        .and(path("/fapi/v1/exchangeInfo"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_EXCHANGE_INFO, "application/json"))
        .mount(&hedge_server)
        .await;
    Mock::given(method("POST"))
        .and(path("/fapi/v1/order"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ORDER_REGULAR_FILLED, "application/json"))
        .mount(&hedge_server)
        .await;

    let hedge_connector = test_connector(&hedge_server, false);
    let mut bad_hedge = PlaceOrderRequest::market("BTCUSDT", OrderSide::Buy, dec("0.015"));
    bad_hedge.position_side = Some(PositionSide::Both);
    let err = hedge_connector
        .place_order(bad_hedge)
        .await
        .expect_err("hedge mode must reject BOTH");
    assert!(matches!(err, ExchangeError::PositionModeConflict { .. }));

    let mut good_hedge = PlaceOrderRequest::market("BTCUSDT", OrderSide::Buy, dec("0.015"));
    good_hedge.position_side = Some(PositionSide::Long);
    hedge_connector
        .place_order(good_hedge)
        .await
        .expect("hedge mode accepts LONG");
}

#[tokio::test]
async fn verify_credentials_mainnet_rejects_withdraw_accepts_valid_and_testnet_skips_sapi() {
    // 1. Mainnet rejects enableWithdrawals: true
    let server_withdraw = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/sapi/v1/account/apiRestrictions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_API_RESTRICTIONS_WITHDRAW, "application/json"))
        .mount(&server_withdraw)
        .await;
    Mock::given(method("GET"))
        .and(path("/fapi/v3/account"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ACCOUNT_V3, "application/json"))
        .mount(&server_withdraw)
        .await;
    Mock::given(method("GET"))
        .and(path("/fapi/v1/accountConfig"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ACCOUNT_CONFIG_ONEWAY, "application/json"))
        .mount(&server_withdraw)
        .await;

    let mainnet_withdraw = test_connector(&server_withdraw, false);
    let err = mainnet_withdraw
        .verify_credentials()
        .await
        .expect_err("withdrawals enabled must be rejected");
    assert_eq!(err, ExchangeError::WithdrawalPermissionForbidden);

    // 2. Mainnet accepts valid SAPI + v3/account + accountConfig
    let server_ok = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/sapi/v1/account/apiRestrictions"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_API_RESTRICTIONS_OK, "application/json"))
        .expect(1)
        .mount(&server_ok)
        .await;
    Mock::given(method("GET"))
        .and(path("/fapi/v3/account"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ACCOUNT_V3, "application/json"))
        .expect(1)
        .mount(&server_ok)
        .await;
    Mock::given(method("GET"))
        .and(path("/fapi/v1/accountConfig"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ACCOUNT_CONFIG_ONEWAY, "application/json"))
        .expect(1)
        .mount(&server_ok)
        .await;

    let mainnet_ok = test_connector(&server_ok, false);
    let verified = mainnet_ok
        .verify_credentials()
        .await
        .expect("mainnet valid credentials");
    assert!(verified.can_trade);
    assert!(verified.enable_futures);
    assert!(!verified.enable_withdrawals);
    assert_eq!(verified.position_mode, "ONE_WAY");

    // 3. Testnet skips SAPI completely
    let server_testnet = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/sapi/v1/account/apiRestrictions"))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server_testnet)
        .await;
    Mock::given(method("GET"))
        .and(path("/fapi/v3/account"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ACCOUNT_V3, "application/json"))
        .expect(1)
        .mount(&server_testnet)
        .await;
    Mock::given(method("GET"))
        .and(path("/fapi/v1/accountConfig"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ACCOUNT_CONFIG_HEDGE, "application/json"))
        .expect(1)
        .mount(&server_testnet)
        .await;

    let testnet_conn = test_connector(&server_testnet, true);
    let testnet_verified = testnet_conn.verify_credentials().await.expect("testnet skips sapi");
    assert!(testnet_verified.can_trade);
    assert_eq!(testnet_verified.position_mode, "HEDGE");
}

#[tokio::test]
async fn error_mapping_for_2021_4067_4068_5047_and_rate_limits_429_418() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/fapi/v1/accountConfig"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_ACCOUNT_CONFIG_ONEWAY, "application/json"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/fapi/v1/exchangeInfo"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_EXCHANGE_INFO, "application/json"))
        .mount(&server)
        .await;

    let connector = test_connector(&server, false);

    // -2021 ImmediateTriggerRejected
    {
        let _guard = Mock::given(method("POST"))
            .and(path("/fapi/v1/algoOrder"))
            .respond_with(ResponseTemplate::new(400).set_body_raw(FIXTURE_ERROR_2021, "application/json"))
            .mount_as_scoped(&server)
            .await;

        let mut req = PlaceOrderRequest::market("BTCUSDT", OrderSide::Sell, dec("0.015"));
        req.order_type = OrderType::StopMarket;
        req.trigger_price = Some(dec("65000"));
        req.reduce_only = true;
        let err = connector.place_order(req).await.expect_err("-2021 error");
        assert!(matches!(
            err,
            ExchangeError::ImmediateTriggerRejected { code: -2021, .. }
        ));
    }

    // -4067 PositionModeConflict
    {
        let _guard = Mock::given(method("POST"))
            .and(path("/fapi/v1/order"))
            .respond_with(ResponseTemplate::new(400).set_body_raw(FIXTURE_ERROR_4067, "application/json"))
            .mount_as_scoped(&server)
            .await;

        let req = PlaceOrderRequest::market("BTCUSDT", OrderSide::Buy, dec("0.015"));
        let err = connector.place_order(req).await.expect_err("-4067 error");
        assert!(matches!(err, ExchangeError::PositionModeConflict { code: -4067, .. }));
    }

    // -4068 PositionModeConflict
    {
        let _guard = Mock::given(method("POST"))
            .and(path("/fapi/v1/order"))
            .respond_with(ResponseTemplate::new(400).set_body_raw(FIXTURE_ERROR_4068, "application/json"))
            .mount_as_scoped(&server)
            .await;

        let req = PlaceOrderRequest::market("BTCUSDT", OrderSide::Buy, dec("0.015"));
        let err = connector.place_order(req).await.expect_err("-4068 error");
        assert!(matches!(err, ExchangeError::PositionModeConflict { code: -4068, .. }));
    }

    // -5047 AlgoOrderRejected
    {
        let _guard = Mock::given(method("POST"))
            .and(path("/fapi/v1/algoOrder"))
            .respond_with(ResponseTemplate::new(400).set_body_raw(FIXTURE_ERROR_5047, "application/json"))
            .mount_as_scoped(&server)
            .await;

        let mut req = PlaceOrderRequest::market("BTCUSDT", OrderSide::Sell, dec("0.015"));
        req.order_type = OrderType::StopMarket;
        req.trigger_price = Some(dec("62500"));
        req.reduce_only = true;
        let err = connector.place_order(req).await.expect_err("-5047 error");
        assert!(matches!(err, ExchangeError::AlgoOrderRejected { code: -5047, .. }));
    }

    // HTTP 429 RateLimited with Retry-After
    {
        let _guard = Mock::given(method("GET"))
            .and(path("/fapi/v3/positionRisk"))
            .respond_with(
                ResponseTemplate::new(429)
                    .insert_header("Retry-After", "3")
                    .set_body_json(serde_json::json!({"code": -1003, "msg": "Too many requests"})),
            )
            .mount_as_scoped(&server)
            .await;

        let err = connector
            .get_positions(Some("BTCUSDT"))
            .await
            .expect_err("429 rate limited");
        assert_eq!(err, ExchangeError::RateLimited { retry_after_ms: 3000 });
    }

    // HTTP 418 IP Ban RateLimited with Retry-After
    {
        let _guard = Mock::given(method("GET"))
            .and(path("/fapi/v1/premiumIndex"))
            .respond_with(
                ResponseTemplate::new(418)
                    .insert_header("Retry-After", "12")
                    .set_body_json(serde_json::json!({"code": -1003, "msg": "IP banned"})),
            )
            .mount_as_scoped(&server)
            .await;

        let _ticker_guard = Mock::given(method("GET"))
            .and(path("/fapi/v2/ticker/price"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_TICKER_PRICE_V2, "application/json"))
            .mount_as_scoped(&server)
            .await;

        let err = connector.get_mark_price("BTCUSDT").await.expect_err("418 rate limited");
        assert_eq!(err, ExchangeError::RateLimited { retry_after_ms: 12000 });
    }
}

#[tokio::test]
async fn smoke_parse_v3_position_risk_and_ticker_price_v2_fixtures() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/fapi/v3/positionRisk"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_POSITION_RISK_V3, "application/json"))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/fapi/v1/premiumIndex"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "symbol": "BTCUSDT",
            "markPrice": "64100.0",
            "indexPrice": "64095.0",
            "lastFundingRate": "0.0001",
            "nextFundingTime": 1767312000000_i64,
            "time": 1767300000000_i64
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/fapi/v2/ticker/price"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(FIXTURE_TICKER_PRICE_V2, "application/json"))
        .mount(&server)
        .await;

    let connector = test_connector(&server, false);
    let positions = connector.get_positions(Some("BTCUSDT")).await.expect("positions v3");
    assert_eq!(positions.len(), 1);
    assert_eq!(positions[0].position_amt, dec("0.050"));

    let quote = connector.get_mark_price("BTCUSDT").await.expect("mark price");
    assert_eq!(quote.mark_price, dec("64100.0"));
    assert_eq!(quote.ticker_price, Some(dec("64050.50")));
}

#[tokio::test]
async fn mock_connector_fault_injection_and_stream_adapter_algo_update() {
    let mock = MockConnector::with_credentials(false, test_creds());

    // 1. TimestampOutOfWindowOnce
    mock.inject_fault(MockFault::TimestampOutOfWindowOnce);
    let first = mock.get_account_config().await;
    assert_eq!(first, Err(ExchangeError::TimestampOutOfWindow));
    mock.get_account_config().await.expect("subsequent call succeeds");

    // 2. ImmediateTriggerOnOrderType
    mock.inject_fault(MockFault::ImmediateTriggerOnOrderType(OrderType::StopMarket));
    let mut sl_req = PlaceOrderRequest::market("BTCUSDT", OrderSide::Sell, dec("0.015"));
    sl_req.order_type = OrderType::StopMarket;
    sl_req.trigger_price = Some(dec("62500"));
    sl_req.reduce_only = true;
    let err = mock.place_order(sl_req.clone()).await.expect_err("immediate trigger");
    assert!(matches!(err, ExchangeError::ImmediateTriggerRejected { .. }));
    mock.clear_faults();

    // 3. PositionModeConflict
    mock.inject_fault(MockFault::PositionModeConflict);
    let err = mock
        .place_order(PlaceOrderRequest::market("BTCUSDT", OrderSide::Buy, dec("0.015")))
        .await
        .expect_err("position mode conflict");
    assert!(matches!(err, ExchangeError::PositionModeConflict { .. }));
    mock.clear_faults();

    // 4. AlgoOrderRejected
    mock.inject_fault(MockFault::AlgoOrderRejected);
    let err = mock.place_order(sl_req.clone()).await.expect_err("algo rejected");
    assert!(matches!(err, ExchangeError::AlgoOrderRejected { .. }));
    mock.clear_faults();

    // 5. FailSlPlacement
    mock.inject_fault(MockFault::FailSlPlacement);
    let err = mock.place_order(sl_req).await.expect_err("fail sl placement");
    assert!(matches!(err, ExchangeError::AlgoOrderRejected { .. }));
    mock.clear_faults();

    // 6. MockStreamAdapter emitting ALGO_UPDATE
    let stream_adapter = MockStreamAdapter::new();
    let algo_order = UnifiedOrder {
        exchange_order_id: Some(99001122),
        exchange_algo_id: Some(2146760),
        client_order_id: "CR_TRD1_SL".to_owned(),
        symbol: "BTCUSDT".to_owned(),
        category: OrderCategory::AlgoConditional,
        order_type: OrderType::StopMarket,
        side: OrderSide::Sell,
        position_side: PositionSide::Both,
        status: OrderStatus::Triggered,
        time_in_force: Some(TimeInForce::Gtc),
        price: None,
        trigger_price: Some(dec("62500")),
        activate_price: None,
        callback_rate: None,
        working_type: Some(WorkingType::MarkPrice),
        quantity: Some(dec("0.015")),
        executed_quantity: Decimal::ZERO,
        avg_price: None,
        reduce_only: true,
        close_position: false,
        price_protect: true,
        update_time_ms: Some(1_767_300_010_000),
        raw_payload: serde_json::json!({"e": "ALGO_UPDATE"}),
    };
    stream_adapter.push_algo_update(algo_order.clone(), 1_767_300_010_000);

    let mut stream = stream_adapter
        .connect_user_data_stream("mock_listen_key")
        .await
        .expect("user stream");
    let ev = stream.next().await.expect("event").expect("ok event");
    match ev {
        NormalizedStreamEvent::OrderUpdate {
            category,
            order,
            event_time_ms,
            ..
        } => {
            assert_eq!(category, OrderCategory::AlgoConditional);
            assert_eq!(order.exchange_algo_id, Some(2146760));
            assert_eq!(order.status, OrderStatus::Triggered);
            assert_eq!(event_time_ms, 1_767_300_010_000);
        }
        other => panic!("unexpected stream event: {other:?}"),
    }
}

#[test]
fn binance_parser_parses_income_history_types_and_tran_ids() {
    let payload = r#"[
        {
            "symbol": "btcusdt",
            "incomeType": "REALIZED_PNL",
            "income": "42.12500000",
            "asset": "usdt",
            "info": "123456",
            "time": 1767300000000,
            "tranId": 9689322392
        },
        {
            "symbol": "ETHUSDT",
            "incomeType": "COMMISSION",
            "income": "-1.25000000",
            "asset": "BNB",
            "info": "123457",
            "time": 1767300001000,
            "tranId": "9689322393"
        },
        {
            "symbol": "BTCUSDT",
            "incomeType": "FUNDING_FEE",
            "income": -0.75,
            "asset": "USDT",
            "info": "",
            "time": 1767300002000,
            "tranId": null
        },
        {
            "symbol": "",
            "incomeType": "TRANSFER",
            "income": "500.00",
            "asset": "USDT",
            "info": "TRANSFER",
            "time": 1767300003000,
            "tranId": ""
        },
        {
            "symbol": "",
            "incomeType": "WELCOME_BONUS",
            "income": "10.00",
            "asset": "USDT",
            "info": "promo",
            "time": 1767300004000
        },
        {
            "symbol": "SOLUSDT",
            "incomeType": "INSURANCE_CLEAR",
            "income": "-5.00",
            "asset": "USDT",
            "info": "liq",
            "time": 1767300005000,
            "tranId": 999
        },
        {
            "symbol": "",
            "incomeType": "INTERNAL_TRANSFER",
            "income": "1.00",
            "asset": "USDT",
            "info": "internal",
            "time": 1767300006000,
            "tranId": "abc-1"
        }
    ]"#;

    let records = BinanceResponseParser::parse_income_history(payload).expect("parse income history");
    assert_eq!(records.len(), 7);

    assert_eq!(records[0].symbol, "BTCUSDT");
    assert_eq!(records[0].income_type, IncomeType::RealizedPnl);
    assert_eq!(records[0].income, dec("42.125"));
    assert_eq!(records[0].asset, "USDT");
    assert_eq!(records[0].tran_id.as_deref(), Some("9689322392"));

    assert_eq!(records[1].income_type, IncomeType::Commission);
    assert_eq!(records[1].income, dec("-1.25"));
    assert_eq!(records[1].asset, "BNB");
    assert_eq!(records[1].tran_id.as_deref(), Some("9689322393"));

    assert_eq!(records[2].income_type, IncomeType::FundingFee);
    assert_eq!(records[2].income, dec("-0.75"));
    assert_eq!(records[2].tran_id, None);

    assert_eq!(records[3].symbol, "");
    assert_eq!(records[3].income_type, IncomeType::Transfer);
    assert_eq!(records[3].tran_id, None);

    assert_eq!(records[4].income_type, IncomeType::WelcomeBonus);
    assert_eq!(records[5].income_type, IncomeType::InsuranceClear);
    assert_eq!(
        records[6].income_type,
        IncomeType::Other("INTERNAL_TRANSFER".to_owned())
    );

    let invalid = BinanceResponseParser::parse_income_history("{not-json");
    assert!(matches!(invalid, Err(ExchangeError::UpstreamError(_))));

    let bad_decimal = BinanceResponseParser::parse_income_history(
        r#"[{"symbol":"BTCUSDT","incomeType":"REALIZED_PNL","income":"NaN","asset":"USDT","time":1767300000000}]"#,
    );
    assert!(matches!(bad_decimal, Err(ExchangeError::UpstreamError(_))));
}

#[tokio::test]
async fn binance_connector_get_income_history_signs_request_and_clamps_limit() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/fapi/v1/income"))
        .and(header("x-mbx-apikey", API_KEY))
        .respond_with(|req: &Request| {
            let query = parse_query_map(req);
            assert_eq!(query.get("symbol").map(String::as_str), Some("BTCUSDT"));
            assert_eq!(query.get("incomeType").map(String::as_str), Some("REALIZED_PNL"));
            assert_eq!(query.get("startTime").map(String::as_str), Some("1767300000000"));
            assert_eq!(query.get("endTime").map(String::as_str), Some("1767386400000"));
            assert_eq!(query.get("limit").map(String::as_str), Some("1000"));
            assert!(query.contains_key("timestamp"));
            assert!(query.contains_key("signature"));

            ResponseTemplate::new(200).set_body_json(serde_json::json!([{
                "symbol": "BTCUSDT",
                "incomeType": "REALIZED_PNL",
                "income": "18.50",
                "asset": "USDT",
                "info": "101",
                "time": 1767300500000_i64,
                "tranId": 777111
            }]))
        })
        .mount(&server)
        .await;

    let connector = test_connector(&server, false);
    let records = connector
        .get_income_history(IncomeHistoryRequest {
            symbol: Some("btcusdt".to_owned()),
            income_type: Some(IncomeType::RealizedPnl),
            start_time_ms: Some(1_767_300_000_000),
            end_time_ms: Some(1_767_386_400_000),
            limit: Some(5000),
        })
        .await
        .expect("get_income_history");

    assert_eq!(records.len(), 1);
    assert_eq!(records[0].income, dec("18.50"));
    assert_eq!(records[0].tran_id.as_deref(), Some("777111"));

    let public_conn = BinanceConnector::new_public(
        false,
        BinanceClientConfig::with_urls(server.uri(), server.uri(), server.uri()),
    )
    .unwrap();
    assert_eq!(
        public_conn.get_income_history(IncomeHistoryRequest::default()).await,
        Err(ExchangeError::AuthenticationFailed)
    );
}
