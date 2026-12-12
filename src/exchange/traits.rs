use std::pin::Pin;

use async_trait::async_trait;
use futures_util::Stream;

use crate::exchange::errors::ExchangeError;
use crate::exchange::types::{
    AccountConfig, AccountSnapshot, CandleBar, CredentialVerification, ExchangeProvider, FundingRatePoint,
    FundingRateRequest, IncomeHistoryRequest, IncomeRecord, KlinesRequest, LeverageBracket, MarginType, MarkPriceQuote,
    NormalizedStreamEvent, OpenInterestPoint, OpenInterestRequest, OrderQuery, PlaceOrderRequest, PositionInfo,
    SymbolRules, UnifiedOrder,
};

pub type EventStream = Pin<Box<dyn Stream<Item = Result<NormalizedStreamEvent, ExchangeError>> + Send>>;

#[async_trait]
pub trait ExchangeConnector: Send + Sync {
    fn provider(&self) -> ExchangeProvider;
    fn is_testnet(&self) -> bool;

    async fn verify_credentials(&self) -> Result<CredentialVerification, ExchangeError>;
    async fn get_account_snapshot(&self) -> Result<AccountSnapshot, ExchangeError>;
    async fn get_account_config(&self) -> Result<AccountConfig, ExchangeError>;
    async fn get_positions(&self, symbol: Option<&str>) -> Result<Vec<PositionInfo>, ExchangeError>;

    async fn get_mark_price(&self, symbol: &str) -> Result<MarkPriceQuote, ExchangeError>;
    async fn get_all_mark_prices(&self) -> Result<Vec<MarkPriceQuote>, ExchangeError>;
    async fn get_symbol_rules(&self, symbol: &str) -> Result<SymbolRules, ExchangeError>;
    async fn get_leverage_brackets(&self, symbol: &str) -> Result<Vec<LeverageBracket>, ExchangeError>;

    async fn set_margin_type(&self, symbol: &str, margin_type: MarginType) -> Result<(), ExchangeError>;
    async fn set_leverage(&self, symbol: &str, leverage: u32) -> Result<u32, ExchangeError>;
    async fn place_order(&self, req: PlaceOrderRequest) -> Result<UnifiedOrder, ExchangeError>;
    async fn get_order(&self, query: OrderQuery) -> Result<UnifiedOrder, ExchangeError>;
    async fn get_open_orders(&self, symbol: Option<&str>) -> Result<Vec<UnifiedOrder>, ExchangeError>;
    async fn cancel_order(&self, query: OrderQuery) -> Result<UnifiedOrder, ExchangeError>;
    async fn cancel_all_open_orders(&self, symbol: &str) -> Result<u32, ExchangeError>;

    async fn get_klines(&self, req: KlinesRequest) -> Result<Vec<CandleBar>, ExchangeError>;
    async fn get_funding_rates(&self, req: FundingRateRequest) -> Result<Vec<FundingRatePoint>, ExchangeError>;
    async fn get_open_interest_hist(&self, req: OpenInterestRequest) -> Result<Vec<OpenInterestPoint>, ExchangeError>;
    async fn get_income_history(&self, req: IncomeHistoryRequest) -> Result<Vec<IncomeRecord>, ExchangeError>;

    async fn create_user_stream_key(&self) -> Result<String, ExchangeError>;
    async fn keepalive_user_stream_key(&self, key: &str) -> Result<(), ExchangeError>;
    async fn close_user_stream_key(&self, key: &str) -> Result<(), ExchangeError>;
}

#[async_trait]
pub trait StreamAdapter: Send + Sync {
    async fn connect_mark_price_stream(&self) -> Result<EventStream, ExchangeError>;
    async fn connect_user_data_stream(&self, stream_key: &str) -> Result<EventStream, ExchangeError>;
}
