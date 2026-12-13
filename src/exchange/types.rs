use std::fmt;
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::exchange::errors::ExchangeError;
use crate::services::crypto_vault::SecretString;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExchangeProvider {
    BinanceFutures,
    BybitLinear,
    OkxSwap,
    Mock,
}

impl ExchangeProvider {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::BinanceFutures => "BINANCE_FUTURES",
            Self::BybitLinear => "BYBIT_LINEAR",
            Self::OkxSwap => "OKX_SWAP",
            Self::Mock => "MOCK",
        }
    }
}

impl fmt::Display for ExchangeProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ExchangeProvider {
    type Err = ExchangeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_uppercase().as_str() {
            "BINANCE_FUTURES" => Ok(Self::BinanceFutures),
            "BYBIT_LINEAR" => Ok(Self::BybitLinear),
            "OKX_SWAP" => Ok(Self::OkxSwap),
            "MOCK" => Ok(Self::Mock),
            _ => Err(ExchangeError::UnsupportedProvider(value.trim().to_owned())),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Zeroize)]
pub struct ExchangeCredentials {
    pub api_key: SecretString,
    pub api_secret: SecretString,
    pub passphrase: Option<SecretString>,
}

impl ExchangeCredentials {
    #[must_use]
    pub fn new(
        api_key: impl Into<SecretString>,
        api_secret: impl Into<SecretString>,
        passphrase: Option<SecretString>,
    ) -> Self {
        Self {
            api_key: api_key.into(),
            api_secret: api_secret.into(),
            passphrase,
        }
    }
}

impl fmt::Debug for ExchangeCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExchangeCredentials")
            .field("api_key", &self.api_key)
            .field("api_secret", &self.api_secret)
            .field("passphrase", &self.passphrase.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CredentialVerification {
    pub can_trade: bool,
    pub enable_futures: bool,
    pub enable_withdrawals: bool,
    pub position_mode: String,
    pub multi_assets_margin: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrderCategory {
    Regular,
    AlgoConditional,
}

impl OrderCategory {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Regular => "REGULAR",
            Self::AlgoConditional => "ALGO_CONDITIONAL",
        }
    }
}

impl fmt::Display for OrderCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for OrderCategory {
    type Err = ExchangeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_uppercase().as_str() {
            "REGULAR" => Ok(Self::Regular),
            "ALGO_CONDITIONAL" => Ok(Self::AlgoConditional),
            other => Err(ExchangeError::UpstreamError(format!(
                "Unsupported order category `{other}`"
            ))),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrderSide {
    Buy,
    Sell,
}

impl OrderSide {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Buy => "BUY",
            Self::Sell => "SELL",
        }
    }
}

impl fmt::Display for OrderSide {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for OrderSide {
    type Err = ExchangeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_uppercase().as_str() {
            "BUY" => Ok(Self::Buy),
            "SELL" => Ok(Self::Sell),
            other => Err(ExchangeError::UpstreamError(format!(
                "Unsupported order side `{other}`"
            ))),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PositionSide {
    Both,
    Long,
    Short,
}

impl PositionSide {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Both => "BOTH",
            Self::Long => "LONG",
            Self::Short => "SHORT",
        }
    }
}

impl fmt::Display for PositionSide {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PositionSide {
    type Err = ExchangeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_uppercase().as_str() {
            "BOTH" => Ok(Self::Both),
            "LONG" => Ok(Self::Long),
            "SHORT" => Ok(Self::Short),
            other => Err(ExchangeError::UpstreamError(format!(
                "Unsupported position side `{other}`"
            ))),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MarginType {
    Crossed,
    Isolated,
}

impl MarginType {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Crossed => "CROSSED",
            Self::Isolated => "ISOLATED",
        }
    }
}

impl fmt::Display for MarginType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for MarginType {
    type Err = ExchangeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_uppercase().as_str() {
            "CROSSED" | "CROSS" => Ok(Self::Crossed),
            "ISOLATED" => Ok(Self::Isolated),
            other => Err(ExchangeError::UpstreamError(format!(
                "Unsupported margin type `{other}`"
            ))),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WorkingType {
    MarkPrice,
    ContractPrice,
}

impl WorkingType {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::MarkPrice => "MARK_PRICE",
            Self::ContractPrice => "CONTRACT_PRICE",
        }
    }
}

impl fmt::Display for WorkingType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for WorkingType {
    type Err = ExchangeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_uppercase().as_str() {
            "MARK_PRICE" => Ok(Self::MarkPrice),
            "CONTRACT_PRICE" => Ok(Self::ContractPrice),
            other => Err(ExchangeError::UpstreamError(format!(
                "Unsupported working type `{other}`"
            ))),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TimeInForce {
    Gtc,
    Ioc,
    Fok,
    Gtx,
    Gtd,
    Rpi,
}

impl TimeInForce {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Gtc => "GTC",
            Self::Ioc => "IOC",
            Self::Fok => "FOK",
            Self::Gtx => "GTX",
            Self::Gtd => "GTD",
            Self::Rpi => "RPI",
        }
    }
}

impl fmt::Display for TimeInForce {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for TimeInForce {
    type Err = ExchangeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_uppercase().as_str() {
            "GTC" => Ok(Self::Gtc),
            "IOC" => Ok(Self::Ioc),
            "FOK" => Ok(Self::Fok),
            "GTX" => Ok(Self::Gtx),
            "GTD" => Ok(Self::Gtd),
            "RPI" => Ok(Self::Rpi),
            other => Err(ExchangeError::UpstreamError(format!(
                "Unsupported time in force `{other}`"
            ))),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrderType {
    Market,
    Limit,
    Stop,
    StopMarket,
    TakeProfit,
    TakeProfitMarket,
    TrailingStopMarket,
}

impl OrderType {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Market => "MARKET",
            Self::Limit => "LIMIT",
            Self::Stop => "STOP",
            Self::StopMarket => "STOP_MARKET",
            Self::TakeProfit => "TAKE_PROFIT",
            Self::TakeProfitMarket => "TAKE_PROFIT_MARKET",
            Self::TrailingStopMarket => "TRAILING_STOP_MARKET",
        }
    }

    #[must_use]
    pub const fn category(&self) -> OrderCategory {
        match self {
            Self::Market | Self::Limit => OrderCategory::Regular,
            Self::Stop | Self::StopMarket | Self::TakeProfit | Self::TakeProfitMarket | Self::TrailingStopMarket => {
                OrderCategory::AlgoConditional
            }
        }
    }
}

impl fmt::Display for OrderType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for OrderType {
    type Err = ExchangeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_uppercase().as_str() {
            "MARKET" => Ok(Self::Market),
            "LIMIT" => Ok(Self::Limit),
            "STOP" => Ok(Self::Stop),
            "STOP_MARKET" => Ok(Self::StopMarket),
            "TAKE_PROFIT" => Ok(Self::TakeProfit),
            "TAKE_PROFIT_MARKET" => Ok(Self::TakeProfitMarket),
            "TRAILING_STOP_MARKET" => Ok(Self::TrailingStopMarket),
            other => Err(ExchangeError::UpstreamError(format!(
                "Unsupported order type `{other}`"
            ))),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrderStatus {
    New,
    PartiallyFilled,
    Filled,
    Canceled,
    Expired,
    Rejected,
    Triggering,
    Triggered,
    Finished,
}

impl OrderStatus {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::New => "NEW",
            Self::PartiallyFilled => "PARTIALLY_FILLED",
            Self::Filled => "FILLED",
            Self::Canceled => "CANCELED",
            Self::Expired => "EXPIRED",
            Self::Rejected => "REJECTED",
            Self::Triggering => "TRIGGERING",
            Self::Triggered => "TRIGGERED",
            Self::Finished => "FINISHED",
        }
    }

    #[must_use]
    pub const fn is_open(&self) -> bool {
        matches!(self, Self::New | Self::PartiallyFilled | Self::Triggering)
    }

    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Filled | Self::Canceled | Self::Expired | Self::Rejected | Self::Finished
        )
    }
}

impl fmt::Display for OrderStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for OrderStatus {
    type Err = ExchangeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_uppercase().as_str() {
            "NEW" => Ok(Self::New),
            "PARTIALLY_FILLED" => Ok(Self::PartiallyFilled),
            "FILLED" => Ok(Self::Filled),
            "CANCELED" | "CANCELLED" => Ok(Self::Canceled),
            "EXPIRED" | "EXPIRED_IN_MATCH" => Ok(Self::Expired),
            "REJECTED" => Ok(Self::Rejected),
            "TRIGGERING" => Ok(Self::Triggering),
            "TRIGGERED" => Ok(Self::Triggered),
            "FINISHED" => Ok(Self::Finished),
            other => Err(ExchangeError::UpstreamError(format!(
                "Unsupported order status `{other}`"
            ))),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnifiedOrder {
    pub exchange_order_id: Option<u64>,
    pub exchange_algo_id: Option<u64>,
    pub client_order_id: String,
    pub symbol: String,
    pub category: OrderCategory,
    pub order_type: OrderType,
    pub side: OrderSide,
    pub position_side: PositionSide,
    pub status: OrderStatus,
    pub time_in_force: Option<TimeInForce>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub price: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub trigger_price: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub activate_price: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub callback_rate: Option<Decimal>,
    pub working_type: Option<WorkingType>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub quantity: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str")]
    pub executed_quantity: Decimal,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub avg_price: Option<Decimal>,
    pub reduce_only: bool,
    pub close_position: bool,
    pub price_protect: bool,
    pub update_time_ms: Option<i64>,
    pub raw_payload: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceOrderRequest {
    pub symbol: String,
    pub side: OrderSide,
    pub position_side: Option<PositionSide>,
    pub order_type: OrderType,
    pub time_in_force: Option<TimeInForce>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub quantity: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub price: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub trigger_price: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub activate_price: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub callback_rate: Option<Decimal>,
    pub working_type: Option<WorkingType>,
    pub reduce_only: bool,
    pub close_position: bool,
    pub price_protect: bool,
    pub client_order_id: Option<String>,
    #[serde(default, with = "rust_decimal::serde::str_option")]
    pub reference_price: Option<Decimal>,
}

impl PlaceOrderRequest {
    #[must_use]
    pub fn market(symbol: impl Into<String>, side: OrderSide, quantity: Decimal) -> Self {
        Self {
            symbol: symbol.into(),
            side,
            position_side: None,
            order_type: OrderType::Market,
            time_in_force: None,
            quantity: Some(quantity),
            price: None,
            trigger_price: None,
            activate_price: None,
            callback_rate: None,
            working_type: None,
            reduce_only: false,
            close_position: false,
            price_protect: false,
            client_order_id: None,
            reference_price: None,
        }
    }

    #[must_use]
    pub fn limit(symbol: impl Into<String>, side: OrderSide, quantity: Decimal, price: Decimal) -> Self {
        Self {
            symbol: symbol.into(),
            side,
            position_side: None,
            order_type: OrderType::Limit,
            time_in_force: Some(TimeInForce::Gtc),
            quantity: Some(quantity),
            price: Some(price),
            trigger_price: None,
            activate_price: None,
            callback_rate: None,
            working_type: None,
            reduce_only: false,
            close_position: false,
            price_protect: false,
            client_order_id: None,
            reference_price: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderQuery {
    pub symbol: String,
    pub category: Option<OrderCategory>,
    pub exchange_order_id: Option<u64>,
    pub exchange_algo_id: Option<u64>,
    pub client_order_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSnapshot {
    #[serde(with = "rust_decimal::serde::str")]
    pub total_margin_balance: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub available_balance: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub wallet_balance: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub unrealized_pnl: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub total_initial_margin: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub total_maint_margin: Decimal,
    pub can_trade: bool,
    pub multi_assets_margin: bool,
    pub update_time_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountConfig {
    pub dual_side_position: bool,
    pub multi_assets_margin: bool,
    pub fee_tier: i32,
    pub can_trade: bool,
    pub can_withdraw: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionInfo {
    pub symbol: String,
    pub position_side: PositionSide,
    #[serde(with = "rust_decimal::serde::str")]
    pub position_amt: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub entry_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub break_even_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub mark_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub unrealized_pnl: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub liquidation_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub isolated_margin: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub notional: Decimal,
    pub margin_asset: String,
    #[serde(with = "rust_decimal::serde::str")]
    pub initial_margin: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub maint_margin: Decimal,
    pub update_time_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkPriceQuote {
    pub symbol: String,
    #[serde(with = "rust_decimal::serde::str")]
    pub mark_price: Decimal,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub index_price: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub last_funding_rate: Option<Decimal>,
    pub next_funding_time_ms: Option<i64>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub ticker_price: Option<Decimal>,
    pub timestamp_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeverageBracket {
    pub bracket: u32,
    pub initial_leverage: u32,
    #[serde(with = "rust_decimal::serde::str")]
    pub notional_cap: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub notional_floor: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub maint_margin_ratio: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub cum: Decimal,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolRules {
    pub symbol: String,
    pub base_asset: String,
    pub quote_asset: String,
    pub margin_asset: String,
    pub status: String,
    pub contract_type: String,
    #[serde(with = "rust_decimal::serde::str")]
    pub tick_size: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub step_size: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub min_qty: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub max_qty: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub min_notional: Decimal,
    pub price_precision: u32,
    pub quantity_precision: u32,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub trigger_protect: Option<Decimal>,
    pub max_leverage: u32,
    pub leverage_brackets: Vec<LeverageBracket>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KlinesRequest {
    pub symbol: String,
    pub interval: String,
    pub start_time_ms: Option<i64>,
    pub end_time_ms: Option<i64>,
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandleBar {
    pub open_time_ms: i64,
    pub close_time_ms: i64,
    #[serde(with = "rust_decimal::serde::str")]
    pub open: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub high: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub low: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub close: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub volume: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub quote_volume: Decimal,
    pub trades_count: u64,
    #[serde(with = "rust_decimal::serde::str")]
    pub taker_buy_volume: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub taker_buy_quote_volume: Decimal,
    pub is_closed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FundingRateRequest {
    pub symbol: Option<String>,
    pub start_time_ms: Option<i64>,
    pub end_time_ms: Option<i64>,
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FundingRatePoint {
    pub symbol: String,
    #[serde(with = "rust_decimal::serde::str")]
    pub funding_rate: Decimal,
    pub funding_time_ms: i64,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub mark_price: Option<Decimal>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenInterestRequest {
    pub symbol: String,
    pub period: String,
    pub start_time_ms: Option<i64>,
    pub end_time_ms: Option<i64>,
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenInterestPoint {
    pub symbol: String,
    #[serde(with = "rust_decimal::serde::str")]
    pub sum_open_interest: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub sum_open_interest_value: Decimal,
    pub timestamp_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountBalanceDelta {
    pub asset: String,
    #[serde(with = "rust_decimal::serde::str")]
    pub wallet_balance: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub cross_wallet_balance: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub balance_change: Decimal,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountPositionDelta {
    pub symbol: String,
    pub position_side: PositionSide,
    #[serde(with = "rust_decimal::serde::str")]
    pub position_amt: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub entry_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub unrealized_pnl: Decimal,
    pub margin_type: Option<MarginType>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)]
pub enum NormalizedStreamEvent {
    MarkPriceTick {
        symbol: String,
        #[serde(with = "rust_decimal::serde::str")]
        mark_price: Decimal,
        #[serde(with = "rust_decimal::serde::str_option")]
        index_price: Option<Decimal>,
        #[serde(with = "rust_decimal::serde::str_option")]
        funding_rate: Option<Decimal>,
        next_funding_time_ms: Option<i64>,
        event_time_ms: i64,
    },
    OrderUpdate {
        category: OrderCategory,
        order: UnifiedOrder,
        #[serde(with = "rust_decimal::serde::str_option")]
        realized_pnl: Option<Decimal>,
        #[serde(with = "rust_decimal::serde::str_option")]
        commission: Option<Decimal>,
        commission_asset: Option<String>,
        trade_id: Option<String>,
        event_time_ms: i64,
    },
    AccountUpdate {
        reason: String,
        balances: Vec<AccountBalanceDelta>,
        positions: Vec<AccountPositionDelta>,
        event_time_ms: i64,
    },
    StreamExpired,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IncomeType {
    RealizedPnl,
    Commission,
    FundingFee,
    Transfer,
    WelcomeBonus,
    InsuranceClear,
    Other(String),
}

impl IncomeType {
    #[must_use]
    pub fn as_binance_str(&self) -> &str {
        match self {
            Self::RealizedPnl => "REALIZED_PNL",
            Self::Commission => "COMMISSION",
            Self::FundingFee => "FUNDING_FEE",
            Self::Transfer => "TRANSFER",
            Self::WelcomeBonus => "WELCOME_BONUS",
            Self::InsuranceClear => "INSURANCE_CLEAR",
            Self::Other(raw) => raw.as_str(),
        }
    }
}

impl fmt::Display for IncomeType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_binance_str())
    }
}

impl FromStr for IncomeType {
    type Err = ExchangeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let normalized = value.trim().to_ascii_uppercase();
        if normalized.is_empty() {
            return Err(ExchangeError::UpstreamError("Empty incomeType".to_owned()));
        }
        Ok(match normalized.as_str() {
            "REALIZED_PNL" => Self::RealizedPnl,
            "COMMISSION" => Self::Commission,
            "FUNDING_FEE" => Self::FundingFee,
            "TRANSFER" => Self::Transfer,
            "WELCOME_BONUS" => Self::WelcomeBonus,
            "INSURANCE_CLEAR" => Self::InsuranceClear,
            _ => Self::Other(normalized),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncomeHistoryRequest {
    pub symbol: Option<String>,
    pub income_type: Option<IncomeType>,
    pub start_time_ms: Option<i64>,
    pub end_time_ms: Option<i64>,
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncomeRecord {
    pub symbol: String,
    pub income_type: IncomeType,
    #[serde(with = "rust_decimal::serde::str")]
    pub income: Decimal,
    pub asset: String,
    pub info: String,
    pub time_ms: i64,
    pub tran_id: Option<String>,
}
