use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures_util::stream;
use rust_decimal::Decimal;

use crate::exchange::connectors::binance::parser::BinanceResponseParser;
use crate::exchange::connectors::binance::validator::BinanceValidator;
use crate::exchange::errors::ExchangeError;
use crate::exchange::traits::{EventStream, ExchangeConnector, StreamAdapter};
use crate::exchange::types::{
    AccountConfig, AccountSnapshot, CandleBar, CredentialVerification, ExchangeCredentials, ExchangeProvider,
    FundingRatePoint, FundingRateRequest, IncomeHistoryRequest, IncomeRecord, KlinesRequest, LeverageBracket,
    MarginType, MarkPriceQuote, NormalizedStreamEvent, OpenInterestPoint, OpenInterestRequest, OrderCategory,
    OrderQuery, OrderStatus, OrderType, PlaceOrderRequest, PositionInfo, PositionSide, SymbolRules, UnifiedOrder,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MockFault {
    TimestampOutOfWindowOnce,
    ImmediateTriggerOnOrderType(OrderType),
    PositionModeConflict,
    AlgoOrderRejected,
    FailSlPlacement,
    WithdrawalEnabled,
    AuthenticationFailed,
    UpstreamUnavailable,
}

#[derive(Clone, Debug)]
pub struct MockState {
    pub is_testnet: bool,
    pub credentials: Option<ExchangeCredentials>,
    pub account_snapshot: AccountSnapshot,
    pub account_config: AccountConfig,
    pub positions: Vec<PositionInfo>,
    pub mark_prices: HashMap<String, MarkPriceQuote>,
    pub symbol_rules: HashMap<String, SymbolRules>,
    pub margin_types: HashMap<String, MarginType>,
    pub leverages: HashMap<String, u32>,
    pub orders: Vec<UnifiedOrder>,
    pub next_order_id: u64,
    pub next_algo_id: u64,
    pub klines: HashMap<String, Vec<CandleBar>>,
    pub funding_rates: HashMap<String, Vec<FundingRatePoint>>,
    pub open_interests: HashMap<String, Vec<OpenInterestPoint>>,
    pub income_history: Vec<IncomeRecord>,
    pub active_listen_keys: Vec<String>,
    pub next_listen_key_seq: u64,
    pub faults: Vec<MockFault>,
}

impl Default for MockState {
    fn default() -> Self {
        let mut mark_prices = HashMap::new();
        mark_prices.insert(
            "BTCUSDT".to_owned(),
            MarkPriceQuote {
                symbol: "BTCUSDT".to_owned(),
                mark_price: Decimal::new(64_000, 0),
                index_price: Some(Decimal::new(63_995, 0)),
                last_funding_rate: Some(Decimal::new(1, 4)),
                next_funding_time_ms: Some(1_767_312_000_000),
                ticker_price: Some(Decimal::new(64_002, 0)),
                timestamp_ms: 1_767_300_000_000,
            },
        );
        mark_prices.insert(
            "ETHUSDT".to_owned(),
            MarkPriceQuote {
                symbol: "ETHUSDT".to_owned(),
                mark_price: Decimal::new(3_200, 0),
                index_price: Some(Decimal::new(3_199, 0)),
                last_funding_rate: Some(Decimal::new(1, 4)),
                next_funding_time_ms: Some(1_767_312_000_000),
                ticker_price: Some(Decimal::new(3_201, 0)),
                timestamp_ms: 1_767_300_000_000,
            },
        );
        mark_prices.insert(
            "1000PEPEUSDT".to_owned(),
            MarkPriceQuote {
                symbol: "1000PEPEUSDT".to_owned(),
                mark_price: Decimal::new(100, 4),
                index_price: Some(Decimal::new(100, 4)),
                last_funding_rate: Some(Decimal::new(1, 4)),
                next_funding_time_ms: Some(1_767_312_000_000),
                ticker_price: Some(Decimal::new(100, 4)),
                timestamp_ms: 1_767_300_000_000,
            },
        );

        let mut symbol_rules = HashMap::new();
        symbol_rules.insert(
            "BTCUSDT".to_owned(),
            default_symbol_rules("BTCUSDT", "BTC", Decimal::new(1, 1), Decimal::new(1, 3), 125),
        );
        symbol_rules.insert(
            "ETHUSDT".to_owned(),
            default_symbol_rules("ETHUSDT", "ETH", Decimal::new(1, 2), Decimal::new(1, 3), 100),
        );
        symbol_rules.insert(
            "1000PEPEUSDT".to_owned(),
            default_symbol_rules("1000PEPEUSDT", "1000PEPE", Decimal::new(1, 7), Decimal::new(1, 0), 50),
        );

        Self {
            is_testnet: false,
            credentials: None,
            account_snapshot: AccountSnapshot {
                total_margin_balance: Decimal::new(10_000, 0),
                available_balance: Decimal::new(10_000, 0),
                wallet_balance: Decimal::new(10_000, 0),
                unrealized_pnl: Decimal::ZERO,
                total_initial_margin: Decimal::ZERO,
                total_maint_margin: Decimal::ZERO,
                can_trade: true,
                multi_assets_margin: false,
                update_time_ms: Some(1_767_300_000_000),
            },
            account_config: AccountConfig {
                dual_side_position: false,
                multi_assets_margin: false,
                fee_tier: 0,
                can_trade: true,
                can_withdraw: false,
            },
            positions: Vec::new(),
            mark_prices,
            symbol_rules,
            margin_types: HashMap::new(),
            leverages: HashMap::new(),
            orders: Vec::new(),
            next_order_id: 100_000,
            next_algo_id: 900_000,
            klines: HashMap::new(),
            funding_rates: HashMap::new(),
            open_interests: HashMap::new(),
            income_history: Vec::new(),
            active_listen_keys: Vec::new(),
            next_listen_key_seq: 1,
            faults: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MockConnector {
    state: Arc<Mutex<MockState>>,
}

impl Default for MockConnector {
    fn default() -> Self {
        Self::new(false)
    }
}

impl MockConnector {
    #[must_use]
    pub fn new(is_testnet: bool) -> Self {
        let state = MockState {
            is_testnet,
            ..MockState::default()
        };
        Self {
            state: Arc::new(Mutex::new(state)),
        }
    }

    #[must_use]
    pub fn with_credentials(is_testnet: bool, credentials: ExchangeCredentials) -> Self {
        let key = credentials.api_key.expose_secret().trim();
        let can_trade = !key.contains("NOTRADE");
        let dual_side_position = key.contains("HEDGE");
        let multi_assets_margin = key.contains("MULTI_ASSET");

        let mut state = MockState {
            is_testnet,
            ..MockState::default()
        };
        state.account_config.dual_side_position = dual_side_position;
        state.account_config.multi_assets_margin = multi_assets_margin;
        state.account_config.can_trade = can_trade;
        state.account_snapshot.can_trade = can_trade;
        state.account_snapshot.multi_assets_margin = multi_assets_margin;
        state.credentials = Some(credentials);

        Self {
            state: Arc::new(Mutex::new(state)),
        }
    }

    pub fn inject_fault(&self, fault: MockFault) {
        self.lock_state().faults.push(fault);
    }

    pub fn clear_faults(&self) {
        self.lock_state().faults.clear();
    }

    pub fn set_mark_price(&self, symbol: &str, mark_price: Decimal) {
        let sym = symbol.trim().to_ascii_uppercase();
        let mut state = self.lock_state();
        state.mark_prices.insert(
            sym.clone(),
            MarkPriceQuote {
                symbol: sym,
                mark_price,
                index_price: Some(mark_price),
                last_funding_rate: Some(Decimal::new(1, 4)),
                next_funding_time_ms: Some(1_767_312_000_000),
                ticker_price: Some(mark_price),
                timestamp_ms: 1_767_300_000_000,
            },
        );
    }

    pub fn set_account_snapshot(&self, snapshot: AccountSnapshot) {
        self.lock_state().account_snapshot = snapshot;
    }

    pub fn set_account_config(&self, config: AccountConfig) {
        self.lock_state().account_config = config;
    }

    pub fn set_symbol_rules(&self, rules: SymbolRules) {
        let sym = rules.symbol.trim().to_ascii_uppercase();
        self.lock_state().symbol_rules.insert(sym, rules);
    }

    pub fn set_positions(&self, positions: Vec<PositionInfo>) {
        self.lock_state().positions = positions;
    }

    #[must_use]
    pub fn placed_orders(&self) -> Vec<UnifiedOrder> {
        self.lock_state().orders.clone()
    }

    pub fn push_klines(&self, symbol: &str, bars: Vec<CandleBar>) {
        let sym = symbol.trim().to_ascii_uppercase();
        self.lock_state().klines.insert(sym, bars);
    }

    pub fn push_funding_rates(&self, symbol: &str, points: Vec<FundingRatePoint>) {
        let sym = symbol.trim().to_ascii_uppercase();
        self.lock_state().funding_rates.insert(sym, points);
    }

    pub fn push_open_interest(&self, symbol: &str, points: Vec<OpenInterestPoint>) {
        let sym = symbol.trim().to_ascii_uppercase();
        self.lock_state().open_interests.insert(sym, points);
    }

    pub fn set_income_history(&self, records: Vec<IncomeRecord>) {
        self.lock_state().income_history = records;
    }

    pub fn push_income_record(&self, record: IncomeRecord) {
        self.lock_state().income_history.push(record);
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, MockState> {
        self.state.lock().expect("mock connector mutex poisoned")
    }
}

#[async_trait]
impl ExchangeConnector for MockConnector {
    fn provider(&self) -> ExchangeProvider {
        ExchangeProvider::Mock
    }

    fn is_testnet(&self) -> bool {
        self.lock_state().is_testnet
    }

    async fn verify_credentials(&self) -> Result<CredentialVerification, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;
        if state.faults.contains(&MockFault::WithdrawalEnabled) {
            return Err(ExchangeError::WithdrawalPermissionForbidden);
        }

        let creds = state.credentials.as_ref().ok_or(ExchangeError::AuthenticationFailed)?;
        let key = creds.api_key.expose_secret().trim();
        let secret = creds.api_secret.expose_secret().trim();

        if key.is_empty() || secret.is_empty() || key.contains("INVALID") {
            return Err(ExchangeError::AuthenticationFailed);
        }

        if key.contains("UPSTREAM_ERROR") {
            return Err(ExchangeError::UpstreamError(
                "Mock exchange upstream verification unavailable".to_owned(),
            ));
        }

        let enable_withdrawals = key.contains("WITHDRAW");
        let can_trade = !key.contains("NOTRADE");
        let enable_futures = !key.contains("NOFUTURES");
        let position_mode = if key.contains("HEDGE") || state.account_config.dual_side_position {
            "HEDGE".to_owned()
        } else {
            "ONE_WAY".to_owned()
        };
        let multi_assets_margin = key.contains("MULTI_ASSET") || state.account_config.multi_assets_margin;

        Ok(CredentialVerification {
            can_trade,
            enable_futures,
            enable_withdrawals,
            position_mode,
            multi_assets_margin,
        })
    }

    async fn get_account_snapshot(&self) -> Result<AccountSnapshot, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;
        Ok(state.account_snapshot.clone())
    }

    async fn get_account_config(&self) -> Result<AccountConfig, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;
        Ok(state.account_config.clone())
    }

    async fn get_positions(&self, symbol: Option<&str>) -> Result<Vec<PositionInfo>, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;

        match symbol.map(str::trim).filter(|s| !s.is_empty()) {
            Some(sym) => Ok(state
                .positions
                .iter()
                .filter(|p| p.symbol.eq_ignore_ascii_case(sym))
                .cloned()
                .collect()),
            None => Ok(state.positions.clone()),
        }
    }

    async fn get_mark_price(&self, symbol: &str) -> Result<MarkPriceQuote, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;

        let sym = symbol.trim().to_ascii_uppercase();
        state
            .mark_prices
            .get(&sym)
            .cloned()
            .ok_or(ExchangeError::SymbolNotFound(sym))
    }

    async fn get_all_mark_prices(&self) -> Result<Vec<MarkPriceQuote>, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;
        Ok(state.mark_prices.values().cloned().collect())
    }

    async fn get_symbol_rules(&self, symbol: &str) -> Result<SymbolRules, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;

        let sym = symbol.trim().to_ascii_uppercase();
        state
            .symbol_rules
            .get(&sym)
            .cloned()
            .ok_or(ExchangeError::SymbolNotFound(sym))
    }

    async fn get_leverage_brackets(&self, symbol: &str) -> Result<Vec<LeverageBracket>, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;

        let sym = symbol.trim().to_ascii_uppercase();
        state
            .symbol_rules
            .get(&sym)
            .map(|r| r.leverage_brackets.clone())
            .ok_or(ExchangeError::SymbolNotFound(sym))
    }

    async fn set_margin_type(&self, symbol: &str, margin_type: MarginType) -> Result<(), ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;
        if state.faults.contains(&MockFault::PositionModeConflict) {
            return Err(ExchangeError::PositionModeConflict {
                code: -4067,
                message: "Cannot change margin type while positions or open orders exist".to_owned(),
            });
        }

        let sym = symbol.trim().to_ascii_uppercase();
        state.margin_types.insert(sym, margin_type);
        Ok(())
    }

    async fn set_leverage(&self, symbol: &str, leverage: u32) -> Result<u32, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;
        if state.faults.contains(&MockFault::PositionModeConflict) {
            return Err(ExchangeError::PositionModeConflict {
                code: -4067,
                message: "Cannot change leverage while position mode conflicts".to_owned(),
            });
        }

        let sym = symbol.trim().to_ascii_uppercase();
        state.leverages.insert(sym, leverage);
        Ok(leverage)
    }

    async fn place_order(&self, req: PlaceOrderRequest) -> Result<UnifiedOrder, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;

        if state.faults.contains(&MockFault::PositionModeConflict) {
            return Err(ExchangeError::PositionModeConflict {
                code: -4068,
                message: "Order positionSide does not match account dualSidePosition".to_owned(),
            });
        }
        if state
            .faults
            .iter()
            .any(|f| matches!(f, MockFault::ImmediateTriggerOnOrderType(ot) if *ot == req.order_type))
        {
            return Err(ExchangeError::ImmediateTriggerRejected {
                code: -2021,
                message: "Order would immediately trigger.".to_owned(),
            });
        }
        if state.faults.contains(&MockFault::AlgoOrderRejected)
            && req.order_type.category() == OrderCategory::AlgoConditional
        {
            return Err(ExchangeError::AlgoOrderRejected {
                code: -5047,
                message: "Algo conditional order rejected.".to_owned(),
            });
        }
        if state.faults.contains(&MockFault::FailSlPlacement)
            && matches!(req.order_type, OrderType::StopMarket | OrderType::Stop)
            && (req.reduce_only || req.close_position)
        {
            return Err(ExchangeError::AlgoOrderRejected {
                code: -5047,
                message: "Simulated SL placement failure".to_owned(),
            });
        }

        let sym = req.symbol.trim().to_ascii_uppercase();
        let rules = state
            .symbol_rules
            .get(&sym)
            .cloned()
            .ok_or_else(|| ExchangeError::SymbolNotFound(sym.clone()))?;
        let dual_side = state.account_config.dual_side_position;
        let mark_price = state.mark_prices.get(&sym).map(|q| q.mark_price);

        let validated = BinanceValidator::validate_order(&req, &rules, dual_side, mark_price)?;
        let category = validated.order_type.category();

        let (exchange_order_id, exchange_algo_id) = match category {
            OrderCategory::Regular => {
                state.next_order_id += 1;
                (Some(state.next_order_id), None)
            }
            OrderCategory::AlgoConditional => {
                state.next_algo_id += 1;
                (None, Some(state.next_algo_id))
            }
        };

        let client_order_id = validated.client_order_id.clone().unwrap_or_else(|| {
            let seq = exchange_order_id.or(exchange_algo_id).unwrap_or(1);
            format!("MOCK_{seq}")
        });

        let (status, executed_quantity, avg_price) = if validated.order_type == OrderType::Market {
            (
                OrderStatus::Filled,
                validated.quantity.unwrap_or(Decimal::ZERO),
                mark_price.or(validated.reference_price),
            )
        } else {
            (OrderStatus::New, Decimal::ZERO, None)
        };

        let order = UnifiedOrder {
            exchange_order_id,
            exchange_algo_id,
            client_order_id,
            symbol: validated.symbol,
            category,
            order_type: validated.order_type,
            side: validated.side,
            position_side: validated.position_side.unwrap_or(PositionSide::Both),
            status,
            time_in_force: validated.time_in_force,
            price: validated.price,
            trigger_price: validated.trigger_price,
            activate_price: validated.activate_price,
            callback_rate: validated.callback_rate,
            working_type: validated.working_type,
            quantity: validated.quantity,
            executed_quantity,
            avg_price,
            reduce_only: validated.reduce_only,
            close_position: validated.close_position,
            price_protect: validated.price_protect,
            update_time_ms: Some(1_767_300_000_000),
            raw_payload: serde_json::json!({ "mock": true }),
        };

        state.orders.push(order.clone());
        Ok(order)
    }

    async fn get_order(&self, query: OrderQuery) -> Result<UnifiedOrder, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;

        find_matching_order(&state.orders, &query)
            .cloned()
            .ok_or(ExchangeError::OrderNotFound)
    }

    async fn get_open_orders(&self, symbol: Option<&str>) -> Result<Vec<UnifiedOrder>, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;

        let filter_sym = symbol
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_uppercase);

        Ok(state
            .orders
            .iter()
            .filter(|o| o.status.is_open())
            .filter(|o| filter_sym.as_ref().is_none_or(|sym| o.symbol == *sym))
            .cloned()
            .collect())
    }

    async fn cancel_order(&self, query: OrderQuery) -> Result<UnifiedOrder, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;

        let idx = find_matching_order_idx(&state.orders, &query).ok_or(ExchangeError::OrderNotFound)?;
        let order = &mut state.orders[idx];
        order.status = OrderStatus::Canceled;
        Ok(order.clone())
    }

    async fn cancel_all_open_orders(&self, symbol: &str) -> Result<u32, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;

        let sym = symbol.trim().to_ascii_uppercase();
        let mut canceled = 0_u32;
        for order in &mut state.orders {
            if order.symbol == sym && order.status.is_open() {
                order.status = OrderStatus::Canceled;
                canceled += 1;
            }
        }
        Ok(canceled)
    }

    async fn get_klines(&self, req: KlinesRequest) -> Result<Vec<CandleBar>, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;

        let sym = req.symbol.trim().to_ascii_uppercase();
        Ok(state.klines.get(&sym).cloned().unwrap_or_default())
    }

    async fn get_funding_rates(&self, req: FundingRateRequest) -> Result<Vec<FundingRatePoint>, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;

        match req.symbol.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(sym) => Ok(state
                .funding_rates
                .get(&sym.to_ascii_uppercase())
                .cloned()
                .unwrap_or_default()),
            None => Ok(state.funding_rates.values().flatten().cloned().collect()),
        }
    }

    async fn get_open_interest_hist(&self, req: OpenInterestRequest) -> Result<Vec<OpenInterestPoint>, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;

        let sym = req.symbol.trim().to_ascii_uppercase();
        Ok(state.open_interests.get(&sym).cloned().unwrap_or_default())
    }

    async fn get_income_history(&self, req: IncomeHistoryRequest) -> Result<Vec<IncomeRecord>, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;

        let filter_symbol = req
            .symbol
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_uppercase);
        let limit = req.limit.unwrap_or(1000).clamp(1, 1000) as usize;

        let mut records: Vec<IncomeRecord> = state
            .income_history
            .iter()
            .filter(|r| {
                filter_symbol
                    .as_ref()
                    .is_none_or(|sym| r.symbol.trim().eq_ignore_ascii_case(sym))
            })
            .filter(|r| req.income_type.as_ref().is_none_or(|t| r.income_type == *t))
            .filter(|r| req.start_time_ms.is_none_or(|start| r.time_ms >= start))
            .filter(|r| req.end_time_ms.is_none_or(|end| r.time_ms <= end))
            .cloned()
            .collect();

        records.sort_by_key(|r| r.time_ms);
        records.truncate(limit);
        Ok(records)
    }

    async fn create_user_stream_key(&self) -> Result<String, ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;

        let seq = state.next_listen_key_seq;
        state.next_listen_key_seq += 1;
        let key = format!("mock-listen-key-{seq}");
        state.active_listen_keys.push(key.clone());
        Ok(key)
    }

    async fn keepalive_user_stream_key(&self, key: &str) -> Result<(), ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;
        if !state.active_listen_keys.iter().any(|k| k == key) {
            state.active_listen_keys.push(key.to_owned());
        }
        Ok(())
    }

    async fn close_user_stream_key(&self, key: &str) -> Result<(), ExchangeError> {
        let mut state = self.lock_state();
        check_common_faults(&mut state)?;
        state.active_listen_keys.retain(|k| k != key);
        Ok(())
    }
}

#[derive(Clone, Debug, Default)]
pub struct MockStreamAdapter {
    mark_price_events: Arc<Mutex<VecDeque<Result<NormalizedStreamEvent, ExchangeError>>>>,
    user_data_events: Arc<Mutex<VecDeque<Result<NormalizedStreamEvent, ExchangeError>>>>,
}

impl MockStreamAdapter {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_mark_price_tick(&self, symbol: &str, mark_price: Decimal, event_time_ms: i64) {
        self.mark_price_events
            .lock()
            .expect("mock stream mutex")
            .push_back(Ok(NormalizedStreamEvent::MarkPriceTick {
                symbol: symbol.trim().to_ascii_uppercase(),
                mark_price,
                index_price: Some(mark_price),
                funding_rate: Some(Decimal::new(1, 4)),
                next_funding_time_ms: None,
                event_time_ms,
            }));
    }

    pub fn push_user_event(&self, event: NormalizedStreamEvent) {
        self.user_data_events
            .lock()
            .expect("mock stream mutex")
            .push_back(Ok(event));
    }

    pub fn push_user_error(&self, err: ExchangeError) {
        self.user_data_events
            .lock()
            .expect("mock stream mutex")
            .push_back(Err(err));
    }

    pub fn push_algo_update(&self, order: UnifiedOrder, event_time_ms: i64) {
        self.push_user_event(NormalizedStreamEvent::OrderUpdate {
            category: OrderCategory::AlgoConditional,
            order,
            realized_pnl: None,
            commission: None,
            commission_asset: None,
            trade_id: None,
            event_time_ms,
        });
    }

    pub fn push_stream_expired(&self) {
        self.push_user_event(NormalizedStreamEvent::StreamExpired);
    }

    pub fn push_raw_binance_user_event(&self, raw_json: &str) -> Result<(), ExchangeError> {
        if let Some(event) = BinanceResponseParser::parse_user_stream_event(raw_json)? {
            self.push_user_event(event);
        }
        Ok(())
    }
}

#[async_trait]
impl StreamAdapter for MockStreamAdapter {
    async fn connect_mark_price_stream(&self) -> Result<EventStream, ExchangeError> {
        let mut guard = self.mark_price_events.lock().expect("mock stream mutex");
        let items: Vec<_> = guard.drain(..).collect();
        Ok(Box::pin(stream::iter(items)))
    }

    async fn connect_user_data_stream(&self, _stream_key: &str) -> Result<EventStream, ExchangeError> {
        let mut guard = self.user_data_events.lock().expect("mock stream mutex");
        let items: Vec<_> = guard.drain(..).collect();
        Ok(Box::pin(stream::iter(items)))
    }
}

fn check_common_faults(state: &mut MockState) -> Result<(), ExchangeError> {
    if let Some(pos) = state
        .faults
        .iter()
        .position(|f| matches!(f, MockFault::TimestampOutOfWindowOnce))
    {
        state.faults.remove(pos);
        return Err(ExchangeError::TimestampOutOfWindow);
    }
    if state.faults.contains(&MockFault::AuthenticationFailed) {
        return Err(ExchangeError::AuthenticationFailed);
    }
    if state.faults.contains(&MockFault::UpstreamUnavailable) {
        return Err(ExchangeError::UpstreamUnavailable(
            503,
            "Simulated mock upstream unavailable".to_owned(),
        ));
    }
    Ok(())
}

fn find_matching_order<'a>(orders: &'a [UnifiedOrder], query: &OrderQuery) -> Option<&'a UnifiedOrder> {
    let idx = find_matching_order_idx(orders, query)?;
    orders.get(idx)
}

fn find_matching_order_idx(orders: &[UnifiedOrder], query: &OrderQuery) -> Option<usize> {
    let sym = query.symbol.trim().to_ascii_uppercase();
    orders.iter().position(|o| {
        if o.symbol != sym {
            return false;
        }
        if let Some(cat) = query.category
            && o.category != cat
        {
            return false;
        }
        if let Some(oid) = query.exchange_order_id
            && o.exchange_order_id == Some(oid)
        {
            return true;
        }
        if let Some(aid) = query.exchange_algo_id
            && o.exchange_algo_id == Some(aid)
        {
            return true;
        }
        if let Some(cid) = query.client_order_id.as_deref()
            && o.client_order_id == cid
        {
            return true;
        }
        false
    })
}

fn default_symbol_rules(
    symbol: &str,
    base_asset: &str,
    tick_size: Decimal,
    step_size: Decimal,
    max_leverage: u32,
) -> SymbolRules {
    SymbolRules {
        symbol: symbol.to_owned(),
        base_asset: base_asset.to_owned(),
        quote_asset: "USDT".to_owned(),
        margin_asset: "USDT".to_owned(),
        status: "TRADING".to_owned(),
        contract_type: "PERPETUAL".to_owned(),
        tick_size,
        step_size,
        min_qty: step_size,
        max_qty: Decimal::new(1_000_000, 0),
        min_notional: Decimal::new(5, 0),
        price_precision: tick_size.scale(),
        quantity_precision: step_size.scale(),
        trigger_protect: Some(Decimal::new(15, 2)),
        max_leverage,
        leverage_brackets: vec![
            LeverageBracket {
                bracket: 1,
                initial_leverage: max_leverage,
                notional_cap: Decimal::new(50_000, 0),
                notional_floor: Decimal::ZERO,
                maint_margin_ratio: Decimal::new(4, 3),
                cum: Decimal::ZERO,
            },
            LeverageBracket {
                bracket: 2,
                initial_leverage: (max_leverage / 2).max(1),
                notional_cap: Decimal::new(250_000, 0),
                notional_floor: Decimal::new(50_000, 0),
                maint_margin_ratio: Decimal::new(5, 3),
                cum: Decimal::new(50, 0),
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use futures_util::StreamExt;

    use super::*;
    use crate::exchange::types::OrderSide;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).expect("decimal")
    }

    #[tokio::test]
    async fn mock_connector_supports_stateful_orders_and_fault_injection() {
        let creds = ExchangeCredentials::new("valid_key_1234", "valid_secret_5678", None);
        let mock = MockConnector::with_credentials(true, creds);

        let verification = mock.verify_credentials().await.expect("verify");
        assert!(verification.can_trade);
        assert!(verification.enable_futures);
        assert!(!verification.enable_withdrawals);

        // TimestampOutOfWindowOnce triggers once then clears
        mock.inject_fault(MockFault::TimestampOutOfWindowOnce);
        assert_eq!(
            mock.get_account_config().await,
            Err(ExchangeError::TimestampOutOfWindow)
        );
        assert!(mock.get_account_config().await.is_ok());

        // Immediate trigger fault on StopMarket
        mock.inject_fault(MockFault::ImmediateTriggerOnOrderType(OrderType::StopMarket));
        let sl_req = PlaceOrderRequest {
            symbol: "BTCUSDT".to_owned(),
            side: OrderSide::Sell,
            position_side: None,
            order_type: OrderType::StopMarket,
            time_in_force: None,
            quantity: Some(dec("0.01")),
            price: None,
            trigger_price: Some(dec("63000")),
            activate_price: None,
            callback_rate: None,
            working_type: None,
            reduce_only: true,
            close_position: false,
            price_protect: false,
            client_order_id: Some("CR_SL_1".to_owned()),
            reference_price: None,
        };
        assert!(matches!(
            mock.place_order(sl_req.clone()).await,
            Err(ExchangeError::ImmediateTriggerRejected { code: -2021, .. })
        ));
        mock.clear_faults();

        // FailSlPlacement fault
        mock.inject_fault(MockFault::FailSlPlacement);
        assert!(matches!(
            mock.place_order(sl_req.clone()).await,
            Err(ExchangeError::AlgoOrderRejected { code: -5047, .. })
        ));
        mock.clear_faults();

        // Successful regular LIMIT + algo STOP_MARKET + cancel_all_open_orders
        let mut entry = PlaceOrderRequest::limit("BTCUSDT", OrderSide::Buy, dec("0.02"), dec("63500"));
        entry.client_order_id = Some("CR_ENTRY_1".to_owned());
        let placed_entry = mock.place_order(entry).await.expect("entry");
        let placed_sl = mock.place_order(sl_req).await.expect("sl");

        assert_eq!(placed_entry.category, OrderCategory::Regular);
        assert_eq!(placed_sl.category, OrderCategory::AlgoConditional);

        let open = mock.get_open_orders(Some("BTCUSDT")).await.expect("open orders");
        assert_eq!(open.len(), 2);

        let canceled = mock.cancel_all_open_orders("BTCUSDT").await.expect("cancel all");
        assert_eq!(canceled, 2);
        assert!(mock.get_open_orders(Some("BTCUSDT")).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn mock_stream_adapter_emits_algo_update_and_stream_expired() {
        let adapter = MockStreamAdapter::new();
        adapter.push_mark_price_tick("BTCUSDT", dec("64250.5"), 1_767_300_001_000);
        adapter
            .push_raw_binance_user_event(
                r#"{
                    "e": "ALGO_UPDATE",
                    "E": 1767300002000,
                    "o": {
                        "caid": "CR_TRD1_SL",
                        "aid": 555666,
                        "o": "STOP_MARKET",
                        "s": "BTCUSDT",
                        "S": "SELL",
                        "ps": "BOTH",
                        "q": "0.02",
                        "X": "TRIGGERED",
                        "ai": "123456",
                        "ap": "63000",
                        "aq": "0.02",
                        "tp": "63005",
                        "wt": "MARK_PRICE",
                        "R": true
                    }
                }"#,
            )
            .expect("push raw ALGO_UPDATE");
        adapter.push_stream_expired();

        let mark_events: Vec<_> = adapter.connect_mark_price_stream().await.unwrap().collect().await;
        assert_eq!(mark_events.len(), 1);
        assert!(matches!(
            mark_events[0],
            Ok(NormalizedStreamEvent::MarkPriceTick { ref symbol, mark_price, .. })
                if symbol == "BTCUSDT" && mark_price == dec("64250.5")
        ));

        let user_events: Vec<_> = adapter
            .connect_user_data_stream("mock-listen-key-1")
            .await
            .unwrap()
            .collect()
            .await;
        assert_eq!(user_events.len(), 2);
        assert!(matches!(
            user_events[0],
            Ok(NormalizedStreamEvent::OrderUpdate { category: OrderCategory::AlgoConditional, ref order, .. })
                if order.exchange_algo_id == Some(555666) && order.status == OrderStatus::Triggered
        ));
        assert_eq!(user_events[1], Ok(NormalizedStreamEvent::StreamExpired));
    }
}
