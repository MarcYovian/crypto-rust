use std::collections::HashMap;
use std::str::FromStr;

use reqwest::StatusCode;
use reqwest::header::HeaderMap;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::Value;

use crate::exchange::errors::{ExchangeError, sanitize_upstream_message};
use crate::exchange::types::{
    AccountBalanceDelta, AccountConfig, AccountPositionDelta, AccountSnapshot, CandleBar, FundingRatePoint,
    IncomeRecord, IncomeType, LeverageBracket, MarginType, MarkPriceQuote, NormalizedStreamEvent, OpenInterestPoint,
    OrderCategory, OrderQuery, OrderSide, OrderStatus, OrderType, PlaceOrderRequest, PositionInfo, PositionSide,
    SymbolRules, TimeInForce, UnifiedOrder, WorkingType,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinanceApiRestrictions {
    pub enable_withdrawals: bool,
    pub enable_futures: bool,
    pub enable_spot_and_margin_trading: bool,
    pub ip_restrict: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawApiRestrictions {
    #[serde(default)]
    enable_withdrawals: bool,
    #[serde(default)]
    enable_futures: bool,
    #[serde(default)]
    enable_spot_and_margin_trading: bool,
    #[serde(default)]
    ip_restrict: bool,
}

#[derive(Debug, Deserialize)]
struct RawBinanceError {
    code: i64,
    #[serde(default)]
    msg: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAccountV3 {
    total_initial_margin: Value,
    total_maint_margin: Value,
    total_wallet_balance: Value,
    total_unrealized_profit: Value,
    total_margin_balance: Value,
    available_balance: Value,
    #[serde(default)]
    can_trade: Option<bool>,
    #[serde(default)]
    multi_assets_margin: Option<bool>,
    #[serde(default)]
    update_time: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAccountConfig {
    #[serde(default)]
    fee_tier: i32,
    #[serde(default)]
    can_trade: bool,
    #[serde(default)]
    can_withdraw: bool,
    #[serde(default)]
    dual_side_position: bool,
    #[serde(default)]
    multi_assets_margin: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPositionRiskV3 {
    symbol: String,
    #[serde(default = "default_both")]
    position_side: String,
    position_amt: Value,
    entry_price: Value,
    #[serde(default)]
    break_even_price: Option<Value>,
    mark_price: Value,
    un_realized_profit: Value,
    liquidation_price: Value,
    #[serde(default)]
    isolated_margin: Option<Value>,
    #[serde(default)]
    notional: Option<Value>,
    #[serde(default)]
    margin_asset: String,
    #[serde(default)]
    initial_margin: Option<Value>,
    #[serde(default)]
    maint_margin: Option<Value>,
    #[serde(default)]
    update_time: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPremiumIndex {
    symbol: String,
    mark_price: Value,
    #[serde(default)]
    index_price: Option<Value>,
    #[serde(default)]
    last_funding_rate: Option<Value>,
    #[serde(default)]
    next_funding_time: Option<i64>,
    #[serde(default)]
    time: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTickerPrice {
    symbol: String,
    price: Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawExchangeInfo {
    #[serde(default)]
    symbols: Vec<RawSymbolInfo>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSymbolInfo {
    symbol: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    contract_type: String,
    #[serde(default)]
    base_asset: String,
    #[serde(default)]
    quote_asset: String,
    #[serde(default)]
    margin_asset: String,
    #[serde(default)]
    price_precision: u32,
    #[serde(default)]
    quantity_precision: u32,
    #[serde(default)]
    trigger_protect: Option<Value>,
    #[serde(default)]
    filters: Vec<RawSymbolFilter>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSymbolFilter {
    filter_type: String,
    #[serde(default)]
    tick_size: Option<Value>,
    #[serde(default)]
    step_size: Option<Value>,
    #[serde(default)]
    min_qty: Option<Value>,
    #[serde(default)]
    max_qty: Option<Value>,
    #[serde(default)]
    notional: Option<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLeverageBracketItem {
    symbol: String,
    #[serde(default)]
    brackets: Vec<RawLeverageBracket>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLeverageBracket {
    bracket: u32,
    initial_leverage: u32,
    notional_cap: Value,
    notional_floor: Value,
    maint_margin_ratio: Value,
    cum: Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFundingRateItem {
    symbol: String,
    funding_rate: Value,
    funding_time: i64,
    #[serde(default)]
    mark_price: Option<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawOpenInterestItem {
    symbol: String,
    sum_open_interest: Value,
    sum_open_interest_value: Value,
    timestamp: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawIncomeRecord {
    #[serde(default)]
    symbol: Option<String>,
    income_type: String,
    income: Value,
    #[serde(default)]
    asset: Option<String>,
    #[serde(default)]
    info: Option<String>,
    time: i64,
    #[serde(default)]
    tran_id: Option<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawListenKey {
    listen_key: String,
}

#[derive(Debug, Deserialize)]
struct RawLeverageResponse {
    leverage: u32,
}

pub struct BinanceRequestParser;

impl BinanceRequestParser {
    #[must_use]
    pub fn build_place_order(
        req: &PlaceOrderRequest,
        dual_side_position: bool,
    ) -> (&'static str, Vec<(String, String)>) {
        let mut params = Vec::with_capacity(14);
        let position_side = if !dual_side_position {
            PositionSide::Both
        } else {
            req.position_side.unwrap_or(PositionSide::Both)
        };

        params.push(("symbol".to_owned(), req.symbol.trim().to_ascii_uppercase()));
        params.push(("side".to_owned(), req.side.as_str().to_owned()));
        params.push(("positionSide".to_owned(), position_side.as_str().to_owned()));
        params.push(("type".to_owned(), req.order_type.as_str().to_owned()));

        match req.order_type.category() {
            OrderCategory::Regular => {
                if let Some(qty) = req.quantity {
                    params.push(("quantity".to_owned(), qty.normalize().to_string()));
                }
                if req.order_type == OrderType::Limit {
                    let tif = req.time_in_force.unwrap_or(TimeInForce::Gtc);
                    params.push(("timeInForce".to_owned(), tif.as_str().to_owned()));
                    if let Some(price) = req.price {
                        params.push(("price".to_owned(), price.normalize().to_string()));
                    }
                }
                // Binance forbids `reduceOnly` in Hedge Mode (`dualSidePosition = true`).
                if !dual_side_position && req.reduce_only {
                    params.push(("reduceOnly".to_owned(), "true".to_owned()));
                }
                if let Some(cid) = req.client_order_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    params.push(("newClientOrderId".to_owned(), cid.to_owned()));
                }
                params.push(("newOrderRespType".to_owned(), "RESULT".to_owned()));

                ("/fapi/v1/order", params)
            }
            OrderCategory::AlgoConditional => {
                params.push(("algoType".to_owned(), "CONDITIONAL".to_owned()));
                let working_type = req.working_type.unwrap_or(WorkingType::MarkPrice);
                params.push(("workingType".to_owned(), working_type.as_str().to_owned()));

                if req.close_position {
                    params.push(("closePosition".to_owned(), "true".to_owned()));
                } else {
                    if let Some(qty) = req.quantity {
                        params.push(("quantity".to_owned(), qty.normalize().to_string()));
                    }
                    // Binance forbids `reduceOnly` in Hedge Mode or alongside `closePosition=true`.
                    if !dual_side_position && req.reduce_only {
                        params.push(("reduceOnly".to_owned(), "true".to_owned()));
                    }
                }

                if let Some(price) = req.price {
                    params.push(("price".to_owned(), price.normalize().to_string()));
                }
                if let Some(trigger_price) = req.trigger_price {
                    params.push(("triggerPrice".to_owned(), trigger_price.normalize().to_string()));
                }
                if let Some(activate_price) = req.activate_price {
                    params.push(("activatePrice".to_owned(), activate_price.normalize().to_string()));
                }
                if let Some(callback_rate) = req.callback_rate {
                    params.push(("callbackRate".to_owned(), callback_rate.normalize().to_string()));
                }

                if matches!(req.order_type, OrderType::Stop | OrderType::TakeProfit) {
                    let tif = req.time_in_force.unwrap_or(TimeInForce::Gtc);
                    params.push(("timeInForce".to_owned(), tif.as_str().to_owned()));
                } else if let Some(tif) = req.time_in_force {
                    params.push(("timeInForce".to_owned(), tif.as_str().to_owned()));
                }

                if req.price_protect {
                    params.push(("priceProtect".to_owned(), "true".to_owned()));
                }
                if let Some(cid) = req.client_order_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    params.push(("clientAlgoId".to_owned(), cid.to_owned()));
                }
                params.push(("newOrderRespType".to_owned(), "RESULT".to_owned()));

                ("/fapi/v1/algoOrder", params)
            }
        }
    }

    pub fn build_regular_order_query(query: &OrderQuery) -> Result<Vec<(String, String)>, ExchangeError> {
        let mut params = vec![("symbol".to_owned(), query.symbol.trim().to_ascii_uppercase())];
        if let Some(order_id) = query.exchange_order_id {
            params.push(("orderId".to_owned(), order_id.to_string()));
        } else if let Some(cid) = query
            .client_order_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            params.push(("origClientOrderId".to_owned(), cid.to_owned()));
        } else {
            return Err(ExchangeError::FilterViolation {
                field: "order_id".to_owned(),
                message: "Regular order query requires exchange_order_id or client_order_id".to_owned(),
            });
        }
        Ok(params)
    }

    pub fn build_algo_order_query(query: &OrderQuery) -> Result<Vec<(String, String)>, ExchangeError> {
        let mut params = Vec::with_capacity(1);
        if let Some(algo_id) = query.exchange_algo_id {
            params.push(("algoId".to_owned(), algo_id.to_string()));
        } else if let Some(cid) = query
            .client_order_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            params.push(("clientAlgoId".to_owned(), cid.to_owned()));
        } else {
            return Err(ExchangeError::FilterViolation {
                field: "algo_id".to_owned(),
                message: "Algo order query requires exchange_algo_id or client_order_id".to_owned(),
            });
        }
        Ok(params)
    }
}

pub struct BinanceResponseParser;

impl BinanceResponseParser {
    pub fn parse_api_restrictions(body: &str) -> Result<BinanceApiRestrictions, ExchangeError> {
        let raw: RawApiRestrictions = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing apiRestrictions: {err}")))?;
        Ok(BinanceApiRestrictions {
            enable_withdrawals: raw.enable_withdrawals,
            enable_futures: raw.enable_futures,
            enable_spot_and_margin_trading: raw.enable_spot_and_margin_trading,
            ip_restrict: raw.ip_restrict,
        })
    }

    pub fn parse_account_config(body: &str) -> Result<AccountConfig, ExchangeError> {
        let raw: RawAccountConfig = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing accountConfig: {err}")))?;
        Ok(AccountConfig {
            dual_side_position: raw.dual_side_position,
            multi_assets_margin: raw.multi_assets_margin,
            fee_tier: raw.fee_tier,
            can_trade: raw.can_trade,
            can_withdraw: raw.can_withdraw,
        })
    }

    pub fn parse_account_snapshot(
        body: &str,
        config: Option<&AccountConfig>,
    ) -> Result<AccountSnapshot, ExchangeError> {
        let raw: RawAccountV3 = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing /fapi/v3/account: {err}")))?;

        Ok(AccountSnapshot {
            total_margin_balance: parse_decimal_value(&raw.total_margin_balance, "totalMarginBalance")?,
            available_balance: parse_decimal_value(&raw.available_balance, "availableBalance")?,
            wallet_balance: parse_decimal_value(&raw.total_wallet_balance, "totalWalletBalance")?,
            unrealized_pnl: parse_decimal_value(&raw.total_unrealized_profit, "totalUnrealizedProfit")?,
            total_initial_margin: parse_decimal_value(&raw.total_initial_margin, "totalInitialMargin")?,
            total_maint_margin: parse_decimal_value(&raw.total_maint_margin, "totalMaintMargin")?,
            can_trade: raw.can_trade.or_else(|| config.map(|c| c.can_trade)).unwrap_or(true),
            multi_assets_margin: raw
                .multi_assets_margin
                .or_else(|| config.map(|c| c.multi_assets_margin))
                .unwrap_or(false),
            update_time_ms: raw.update_time,
        })
    }

    pub fn parse_positions(body: &str) -> Result<Vec<PositionInfo>, ExchangeError> {
        let raw_list: Vec<RawPositionRiskV3> = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing /fapi/v3/positionRisk: {err}")))?;

        let mut positions = Vec::with_capacity(raw_list.len());
        for item in raw_list {
            positions.push(PositionInfo {
                symbol: item.symbol.trim().to_ascii_uppercase(),
                position_side: PositionSide::from_str(&item.position_side)?,
                position_amt: parse_decimal_value(&item.position_amt, "positionAmt")?,
                entry_price: parse_decimal_value(&item.entry_price, "entryPrice")?,
                break_even_price: item
                    .break_even_price
                    .as_ref()
                    .map(|v| parse_decimal_value(v, "breakEvenPrice"))
                    .transpose()?
                    .unwrap_or(Decimal::ZERO),
                mark_price: parse_decimal_value(&item.mark_price, "markPrice")?,
                unrealized_pnl: parse_decimal_value(&item.un_realized_profit, "unRealizedProfit")?,
                liquidation_price: parse_decimal_value(&item.liquidation_price, "liquidationPrice")?,
                isolated_margin: item
                    .isolated_margin
                    .as_ref()
                    .map(|v| parse_decimal_value(v, "isolatedMargin"))
                    .transpose()?
                    .unwrap_or(Decimal::ZERO),
                notional: item
                    .notional
                    .as_ref()
                    .map(|v| parse_decimal_value(v, "notional"))
                    .transpose()?
                    .unwrap_or(Decimal::ZERO),
                margin_asset: item.margin_asset,
                initial_margin: item
                    .initial_margin
                    .as_ref()
                    .map(|v| parse_decimal_value(v, "initialMargin"))
                    .transpose()?
                    .unwrap_or(Decimal::ZERO),
                maint_margin: item
                    .maint_margin
                    .as_ref()
                    .map(|v| parse_decimal_value(v, "maintMargin"))
                    .transpose()?
                    .unwrap_or(Decimal::ZERO),
                update_time_ms: item.update_time,
            });
        }

        Ok(positions)
    }

    pub fn parse_mark_price(premium_body: &str, ticker_body: Option<&str>) -> Result<MarkPriceQuote, ExchangeError> {
        let raw: RawPremiumIndex = serde_json::from_str(premium_body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing premiumIndex: {err}")))?;

        let ticker_price = if let Some(body) = ticker_body {
            let ticker: RawTickerPrice = serde_json::from_str(body)
                .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing ticker price: {err}")))?;
            Some(parse_decimal_value(&ticker.price, "price")?)
        } else {
            None
        };

        Ok(MarkPriceQuote {
            symbol: raw.symbol.trim().to_ascii_uppercase(),
            mark_price: parse_decimal_value(&raw.mark_price, "markPrice")?,
            index_price: raw
                .index_price
                .as_ref()
                .map(|v| parse_decimal_value(v, "indexPrice"))
                .transpose()?,
            last_funding_rate: raw
                .last_funding_rate
                .as_ref()
                .map(|v| parse_decimal_value(v, "lastFundingRate"))
                .transpose()?,
            next_funding_time_ms: raw.next_funding_time,
            ticker_price,
            timestamp_ms: raw.time,
        })
    }

    pub fn parse_all_mark_prices(
        premium_body: &str,
        ticker_body: Option<&str>,
    ) -> Result<Vec<MarkPriceQuote>, ExchangeError> {
        let raw_list: Vec<RawPremiumIndex> = serde_json::from_str(premium_body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing premiumIndex array: {err}")))?;

        let mut ticker_map: HashMap<String, Decimal> = HashMap::new();
        if let Some(body) = ticker_body
            && let Ok(tickers) = serde_json::from_str::<Vec<RawTickerPrice>>(body)
        {
            for t in tickers {
                if let Ok(price) = parse_decimal_value(&t.price, "price") {
                    ticker_map.insert(t.symbol.trim().to_ascii_uppercase(), price);
                }
            }
        }

        let mut quotes = Vec::with_capacity(raw_list.len());
        for raw in raw_list {
            let symbol = raw.symbol.trim().to_ascii_uppercase();
            let ticker_price = ticker_map.get(&symbol).copied();
            quotes.push(MarkPriceQuote {
                symbol,
                mark_price: parse_decimal_value(&raw.mark_price, "markPrice")?,
                index_price: raw
                    .index_price
                    .as_ref()
                    .map(|v| parse_decimal_value(v, "indexPrice"))
                    .transpose()?,
                last_funding_rate: raw
                    .last_funding_rate
                    .as_ref()
                    .map(|v| parse_decimal_value(v, "lastFundingRate"))
                    .transpose()?,
                next_funding_time_ms: raw.next_funding_time,
                ticker_price,
                timestamp_ms: raw.time,
            });
        }

        Ok(quotes)
    }

    pub fn parse_symbol_rules(body: &str, target_symbol: &str) -> Result<SymbolRules, ExchangeError> {
        let info: RawExchangeInfo = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing exchangeInfo: {err}")))?;
        let target = target_symbol.trim().to_ascii_uppercase();

        let sym = info
            .symbols
            .into_iter()
            .find(|s| s.symbol.trim().eq_ignore_ascii_case(&target))
            .ok_or_else(|| ExchangeError::SymbolNotFound(target.clone()))?;

        let mut tick_size = None;
        let mut step_size = None;
        let mut min_qty = None;
        let mut max_qty = None;
        let mut min_notional = Decimal::ZERO;

        for filter in &sym.filters {
            match filter.filter_type.as_str() {
                "PRICE_FILTER" => {
                    if let Some(val) = &filter.tick_size {
                        tick_size = Some(parse_decimal_value(val, "tickSize")?);
                    }
                }
                "LOT_SIZE" => {
                    if let Some(val) = &filter.step_size {
                        step_size = Some(parse_decimal_value(val, "stepSize")?);
                    }
                    if let Some(val) = &filter.min_qty {
                        min_qty = Some(parse_decimal_value(val, "minQty")?);
                    }
                    if let Some(val) = &filter.max_qty {
                        max_qty = Some(parse_decimal_value(val, "maxQty")?);
                    }
                }
                "MIN_NOTIONAL" => {
                    if let Some(val) = &filter.notional {
                        min_notional = parse_decimal_value(val, "notional")?;
                    }
                }
                _ => {}
            }
        }

        let tick_size = tick_size.ok_or_else(|| ExchangeError::FilterViolation {
            field: "tick_size".to_owned(),
            message: format!("Missing PRICE_FILTER.tickSize for {target}"),
        })?;
        let step_size = step_size.ok_or_else(|| ExchangeError::FilterViolation {
            field: "step_size".to_owned(),
            message: format!("Missing LOT_SIZE.stepSize for {target}"),
        })?;
        let min_qty = min_qty.unwrap_or(step_size);
        let max_qty = max_qty.unwrap_or(Decimal::ZERO);

        Ok(SymbolRules {
            symbol: sym.symbol.trim().to_ascii_uppercase(),
            base_asset: sym.base_asset,
            quote_asset: sym.quote_asset,
            margin_asset: sym.margin_asset,
            status: sym.status,
            contract_type: sym.contract_type,
            tick_size,
            step_size,
            min_qty,
            max_qty,
            min_notional,
            price_precision: sym.price_precision,
            quantity_precision: sym.quantity_precision,
            trigger_protect: sym
                .trigger_protect
                .as_ref()
                .map(|v| parse_decimal_value(v, "triggerProtect"))
                .transpose()?,
            max_leverage: 125,
            leverage_brackets: Vec::new(),
        })
    }

    pub fn parse_leverage_brackets(body: &str, target_symbol: &str) -> Result<Vec<LeverageBracket>, ExchangeError> {
        let target = target_symbol.trim().to_ascii_uppercase();
        let value: Value = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing leverageBracket: {err}")))?;

        let items: Vec<RawLeverageBracketItem> = if value.is_array() {
            serde_json::from_value(value)
                .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing leverageBracket array: {err}")))?
        } else {
            let one: RawLeverageBracketItem = serde_json::from_value(value)
                .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing leverageBracket object: {err}")))?;
            vec![one]
        };

        let found = items
            .into_iter()
            .find(|item| item.symbol.trim().eq_ignore_ascii_case(&target))
            .ok_or(ExchangeError::SymbolNotFound(target))?;

        let mut brackets = Vec::with_capacity(found.brackets.len());
        for b in found.brackets {
            brackets.push(LeverageBracket {
                bracket: b.bracket,
                initial_leverage: b.initial_leverage,
                notional_cap: parse_decimal_value(&b.notional_cap, "notionalCap")?,
                notional_floor: parse_decimal_value(&b.notional_floor, "notionalFloor")?,
                maint_margin_ratio: parse_decimal_value(&b.maint_margin_ratio, "maintMarginRatio")?,
                cum: parse_decimal_value(&b.cum, "cum")?,
            });
        }
        brackets.sort_by_key(|b| b.bracket);
        Ok(brackets)
    }

    pub fn parse_leverage_response(body: &str) -> Result<u32, ExchangeError> {
        let raw: RawLeverageResponse = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing leverage response: {err}")))?;
        Ok(raw.leverage)
    }

    pub fn parse_regular_order(body: &str) -> Result<UnifiedOrder, ExchangeError> {
        let raw: Value = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing regular order: {err}")))?;
        Self::parse_regular_order_value(raw)
    }

    pub fn parse_open_regular_orders(body: &str) -> Result<Vec<UnifiedOrder>, ExchangeError> {
        let raw_list: Vec<Value> = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing openOrders: {err}")))?;
        raw_list.into_iter().map(Self::parse_regular_order_value).collect()
    }

    pub fn parse_regular_order_value(raw: Value) -> Result<UnifiedOrder, ExchangeError> {
        let order_id = raw.get("orderId").and_then(Value::as_u64);
        let client_order_id = raw
            .get("clientOrderId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let symbol = raw
            .get("symbol")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase();
        let order_type_raw = raw
            .get("type")
            .and_then(Value::as_str)
            .or_else(|| raw.get("origType").and_then(Value::as_str))
            .ok_or_else(|| ExchangeError::UpstreamError("Missing order `type` in response".to_owned()))?;
        let order_type = OrderType::from_str(order_type_raw)?;
        let side = OrderSide::from_str(
            raw.get("side")
                .and_then(Value::as_str)
                .ok_or_else(|| ExchangeError::UpstreamError("Missing order `side` in response".to_owned()))?,
        )?;
        let position_side = raw
            .get("positionSide")
            .and_then(Value::as_str)
            .map(PositionSide::from_str)
            .transpose()?
            .unwrap_or(PositionSide::Both);
        let status = OrderStatus::from_str(
            raw.get("status")
                .and_then(Value::as_str)
                .ok_or_else(|| ExchangeError::UpstreamError("Missing order `status` in response".to_owned()))?,
        )?;
        let time_in_force = raw
            .get("timeInForce")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(TimeInForce::from_str)
            .transpose()?;

        let price = opt_positive_decimal(raw.get("price"), "price")?;
        let trigger_price = opt_positive_decimal(raw.get("stopPrice"), "stopPrice")?;
        let activate_price = opt_positive_decimal(raw.get("activatePrice"), "activatePrice")?;
        let callback_rate = opt_positive_decimal(raw.get("priceRate"), "priceRate")?;
        let working_type = raw
            .get("workingType")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(WorkingType::from_str)
            .transpose()?;
        let quantity = opt_positive_decimal(raw.get("origQty"), "origQty")?;
        let executed_quantity = raw
            .get("executedQty")
            .map(|v| parse_decimal_value(v, "executedQty"))
            .transpose()?
            .unwrap_or(Decimal::ZERO);
        let avg_price = opt_positive_decimal(raw.get("avgPrice"), "avgPrice")?;
        let reduce_only = raw.get("reduceOnly").and_then(Value::as_bool).unwrap_or(false);
        let close_position = raw.get("closePosition").and_then(Value::as_bool).unwrap_or(false);
        let price_protect = raw.get("priceProtect").and_then(Value::as_bool).unwrap_or(false);
        let update_time_ms = raw.get("updateTime").and_then(Value::as_i64);

        Ok(UnifiedOrder {
            exchange_order_id: order_id,
            exchange_algo_id: None,
            client_order_id,
            symbol,
            category: OrderCategory::Regular,
            order_type,
            side,
            position_side,
            status,
            time_in_force,
            price,
            trigger_price,
            activate_price,
            callback_rate,
            working_type,
            quantity,
            executed_quantity,
            avg_price,
            reduce_only,
            close_position,
            price_protect,
            update_time_ms,
            raw_payload: raw,
        })
    }

    pub fn parse_algo_order(body: &str) -> Result<UnifiedOrder, ExchangeError> {
        let raw: Value = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing algo order: {err}")))?;
        Self::parse_algo_order_value(raw)
    }

    pub fn parse_open_algo_orders(body: &str) -> Result<Vec<UnifiedOrder>, ExchangeError> {
        let raw_list: Vec<Value> = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing openAlgoOrders: {err}")))?;
        raw_list.into_iter().map(Self::parse_algo_order_value).collect()
    }

    pub fn parse_cancel_algo_order(body: &str, query: &OrderQuery) -> Result<UnifiedOrder, ExchangeError> {
        let raw: Value = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing cancel algo order: {err}")))?;

        if raw.get("orderType").is_some() && raw.get("algoStatus").is_some() {
            return Self::parse_algo_order_value(raw);
        }

        let algo_id = raw.get("algoId").and_then(Value::as_u64).or(query.exchange_algo_id);
        let client_order_id = raw
            .get("clientAlgoId")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| query.client_order_id.clone())
            .unwrap_or_default();

        Ok(UnifiedOrder {
            exchange_order_id: query.exchange_order_id,
            exchange_algo_id: algo_id,
            client_order_id,
            symbol: query.symbol.trim().to_ascii_uppercase(),
            category: OrderCategory::AlgoConditional,
            order_type: OrderType::StopMarket,
            side: OrderSide::Sell,
            position_side: PositionSide::Both,
            status: OrderStatus::Canceled,
            time_in_force: None,
            price: None,
            trigger_price: None,
            activate_price: None,
            callback_rate: None,
            working_type: Some(WorkingType::MarkPrice),
            quantity: None,
            executed_quantity: Decimal::ZERO,
            avg_price: None,
            reduce_only: false,
            close_position: false,
            price_protect: false,
            update_time_ms: None,
            raw_payload: raw,
        })
    }

    pub fn parse_algo_order_value(raw: Value) -> Result<UnifiedOrder, ExchangeError> {
        let algo_id = raw.get("algoId").and_then(Value::as_u64);
        let actual_order_id = raw
            .get("actualOrderId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|s| s.parse::<u64>().ok());
        let client_order_id = raw
            .get("clientAlgoId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let symbol = raw
            .get("symbol")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase();
        let order_type_raw = raw
            .get("orderType")
            .and_then(Value::as_str)
            .or_else(|| raw.get("type").and_then(Value::as_str))
            .ok_or_else(|| ExchangeError::UpstreamError("Missing `orderType` in algo order response".to_owned()))?;
        let order_type = OrderType::from_str(order_type_raw)?;
        let side = OrderSide::from_str(
            raw.get("side")
                .and_then(Value::as_str)
                .ok_or_else(|| ExchangeError::UpstreamError("Missing `side` in algo order response".to_owned()))?,
        )?;
        let position_side = raw
            .get("positionSide")
            .and_then(Value::as_str)
            .map(PositionSide::from_str)
            .transpose()?
            .unwrap_or(PositionSide::Both);
        let status_raw = raw
            .get("algoStatus")
            .and_then(Value::as_str)
            .or_else(|| raw.get("status").and_then(Value::as_str))
            .ok_or_else(|| ExchangeError::UpstreamError("Missing `algoStatus` in algo order response".to_owned()))?;
        let status = OrderStatus::from_str(status_raw)?;
        let time_in_force = raw
            .get("timeInForce")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(TimeInForce::from_str)
            .transpose()?;

        let price = opt_positive_decimal(raw.get("price"), "price")?;
        let trigger_price = opt_positive_decimal(raw.get("triggerPrice"), "triggerPrice")?;
        let activate_price = opt_positive_decimal(raw.get("activatePrice"), "activatePrice")?;
        let callback_rate = opt_positive_decimal(raw.get("callbackRate"), "callbackRate")?;
        let working_type = raw
            .get("workingType")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(WorkingType::from_str)
            .transpose()?;
        let quantity = opt_positive_decimal(raw.get("quantity"), "quantity")?;
        let executed_quantity = raw
            .get("actualQty")
            .map(|v| parse_decimal_value(v, "actualQty"))
            .transpose()?
            .unwrap_or(Decimal::ZERO);
        let avg_price = opt_positive_decimal(raw.get("actualPrice"), "actualPrice")?;
        let reduce_only = raw.get("reduceOnly").and_then(Value::as_bool).unwrap_or(false);
        let close_position = raw.get("closePosition").and_then(Value::as_bool).unwrap_or(false);
        let price_protect = raw.get("priceProtect").and_then(Value::as_bool).unwrap_or(false);
        let update_time_ms = raw.get("updateTime").and_then(Value::as_i64);

        Ok(UnifiedOrder {
            exchange_order_id: actual_order_id,
            exchange_algo_id: algo_id,
            client_order_id,
            symbol,
            category: OrderCategory::AlgoConditional,
            order_type,
            side,
            position_side,
            status,
            time_in_force,
            price,
            trigger_price,
            activate_price,
            callback_rate,
            working_type,
            quantity,
            executed_quantity,
            avg_price,
            reduce_only,
            close_position,
            price_protect,
            update_time_ms,
            raw_payload: raw,
        })
    }

    pub fn parse_klines(body: &str, now_ms: i64) -> Result<Vec<CandleBar>, ExchangeError> {
        let rows: Vec<Vec<Value>> = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing klines: {err}")))?;

        let mut bars = Vec::with_capacity(rows.len());
        for row in rows {
            if row.len() < 11 {
                return Err(ExchangeError::UpstreamError(
                    "Invalid kline tuple length from Binance".to_owned(),
                ));
            }
            let open_time_ms = row[0]
                .as_i64()
                .ok_or_else(|| ExchangeError::UpstreamError("Invalid kline openTime".to_owned()))?;
            let close_time_ms = row[6]
                .as_i64()
                .ok_or_else(|| ExchangeError::UpstreamError("Invalid kline closeTime".to_owned()))?;
            let trades_count = row[8].as_u64().unwrap_or(0);

            bars.push(CandleBar {
                open_time_ms,
                close_time_ms,
                open: parse_decimal_value(&row[1], "open")?,
                high: parse_decimal_value(&row[2], "high")?,
                low: parse_decimal_value(&row[3], "low")?,
                close: parse_decimal_value(&row[4], "close")?,
                volume: parse_decimal_value(&row[5], "volume")?,
                quote_volume: parse_decimal_value(&row[7], "quoteVolume")?,
                trades_count,
                taker_buy_volume: parse_decimal_value(&row[9], "takerBuyBaseVolume")?,
                taker_buy_quote_volume: parse_decimal_value(&row[10], "takerBuyQuoteVolume")?,
                is_closed: close_time_ms <= now_ms,
            });
        }

        Ok(bars)
    }

    pub fn parse_funding_rates(body: &str) -> Result<Vec<FundingRatePoint>, ExchangeError> {
        let items: Vec<RawFundingRateItem> = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing fundingRate: {err}")))?;

        let mut points = Vec::with_capacity(items.len());
        for item in items {
            let mark_price = match item.mark_price.as_ref() {
                Some(Value::String(s)) if s.trim().is_empty() => None,
                Some(Value::Null) | None => None,
                Some(v) => Some(parse_decimal_value(v, "markPrice")?),
            };
            points.push(FundingRatePoint {
                symbol: item.symbol.trim().to_ascii_uppercase(),
                funding_rate: parse_decimal_value(&item.funding_rate, "fundingRate")?,
                funding_time_ms: item.funding_time,
                mark_price,
            });
        }
        Ok(points)
    }

    pub fn parse_open_interest_hist(body: &str) -> Result<Vec<OpenInterestPoint>, ExchangeError> {
        let items: Vec<RawOpenInterestItem> = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing openInterestHist: {err}")))?;

        let mut points = Vec::with_capacity(items.len());
        for item in items {
            points.push(OpenInterestPoint {
                symbol: item.symbol.trim().to_ascii_uppercase(),
                sum_open_interest: parse_decimal_value(&item.sum_open_interest, "sumOpenInterest")?,
                sum_open_interest_value: parse_decimal_value(&item.sum_open_interest_value, "sumOpenInterestValue")?,
                timestamp_ms: item.timestamp,
            });
        }
        Ok(points)
    }

    pub fn parse_income_history(body: &str) -> Result<Vec<IncomeRecord>, ExchangeError> {
        let items: Vec<RawIncomeRecord> = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing income history: {err}")))?;

        let mut records = Vec::with_capacity(items.len());
        for item in items {
            records.push(IncomeRecord {
                symbol: item.symbol.unwrap_or_default().trim().to_ascii_uppercase(),
                income_type: IncomeType::from_str(&item.income_type)?,
                income: parse_decimal_value(&item.income, "income")?,
                asset: item.asset.unwrap_or_default().trim().to_ascii_uppercase(),
                info: item.info.unwrap_or_default(),
                time_ms: item.time,
                tran_id: parse_tran_id(item.tran_id.as_ref())?,
            });
        }

        Ok(records)
    }

    pub fn parse_listen_key(body: &str) -> Result<String, ExchangeError> {
        let parsed: RawListenKey = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing listenKey: {err}")))?;
        Ok(parsed.listen_key)
    }

    pub fn parse_user_stream_event(body: &str) -> Result<Option<NormalizedStreamEvent>, ExchangeError> {
        let raw: Value = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing user stream event: {err}")))?;
        Self::parse_user_stream_value(&raw)
    }

    /// Parses either a raw user-data event or a combined-stream envelope
    /// (`{"stream": "...", "data": {...}}`).
    pub fn parse_user_stream_frame(body: &str) -> Result<Option<NormalizedStreamEvent>, ExchangeError> {
        let raw: Value = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing user stream frame: {err}")))?;
        match raw.get("stream") {
            Some(_) => Self::parse_user_stream_value(raw.get("data").unwrap_or(&Value::Null)),
            None => Self::parse_user_stream_value(&raw),
        }
    }

    /// Parses a `!markPrice@arr@1s` frame into normalized mark-price ticks.
    ///
    /// Accepts a raw array, a single event object, or a combined-stream
    /// envelope. Both the WebSocket short keys (`s`, `p`, `i`, `r`, `T`, `E`)
    /// and the REST camelCase keys (`symbol`, `markPrice`, ...) are supported.
    pub fn parse_mark_price_stream_frame(body: &str) -> Result<Vec<NormalizedStreamEvent>, ExchangeError> {
        let raw: Value = serde_json::from_str(body)
            .map_err(|err| ExchangeError::UpstreamError(format!("Failed parsing mark-price stream frame: {err}")))?;
        let payload = match raw.get("stream") {
            Some(_) => raw.get("data").cloned().unwrap_or(Value::Null),
            None => raw,
        };

        let items: Vec<&Value> = match &payload {
            Value::Array(list) => list.iter().collect(),
            Value::Object(_) => vec![&payload],
            _ => Vec::new(),
        };

        let mut events = Vec::with_capacity(items.len());
        for item in items {
            let event_type = item.get("e").and_then(Value::as_str).unwrap_or("markPriceUpdate");
            if !event_type.eq_ignore_ascii_case("markPriceUpdate") {
                continue;
            }
            let Some(symbol) = item.get("s").or_else(|| item.get("symbol")).and_then(Value::as_str) else {
                continue;
            };
            let mark_price_raw = item.get("p").or_else(|| item.get("markPrice"));
            let mark_price = match mark_price_raw {
                Some(value) => parse_decimal_value(value, "markPrice")?,
                None => continue,
            };
            let index_price = item
                .get("i")
                .or_else(|| item.get("indexPrice"))
                .map(|v| parse_decimal_value(v, "indexPrice"))
                .transpose()?;
            let funding_rate = item
                .get("r")
                .or_else(|| item.get("lastFundingRate"))
                .map(|v| parse_decimal_value(v, "lastFundingRate"))
                .transpose()?;
            let next_funding_time_ms = item
                .get("T")
                .or_else(|| item.get("nextFundingTime"))
                .and_then(Value::as_i64);
            let event_time_ms = item
                .get("E")
                .or_else(|| item.get("time"))
                .and_then(Value::as_i64)
                .unwrap_or(0);

            events.push(NormalizedStreamEvent::MarkPriceTick {
                symbol: symbol.trim().to_ascii_uppercase(),
                mark_price,
                index_price,
                funding_rate,
                next_funding_time_ms,
                event_time_ms,
            });
        }

        Ok(events)
    }

    fn parse_user_stream_value(raw: &Value) -> Result<Option<NormalizedStreamEvent>, ExchangeError> {
        let event_type = raw.get("e").and_then(Value::as_str).unwrap_or_default();
        let event_time_ms = raw.get("E").and_then(Value::as_i64).unwrap_or(0);

        match event_type {
            "listenKeyExpired" => Ok(Some(NormalizedStreamEvent::StreamExpired)),
            "ORDER_TRADE_UPDATE" => {
                let o = raw
                    .get("o")
                    .ok_or_else(|| ExchangeError::UpstreamError("Missing `o` in ORDER_TRADE_UPDATE".to_owned()))?;
                let order = UnifiedOrder {
                    exchange_order_id: o.get("i").and_then(Value::as_u64),
                    exchange_algo_id: None,
                    client_order_id: o.get("c").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    symbol: o
                        .get("s")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_ascii_uppercase(),
                    category: OrderCategory::Regular,
                    order_type: OrderType::from_str(o.get("o").and_then(Value::as_str).unwrap_or("MARKET"))?,
                    side: OrderSide::from_str(o.get("S").and_then(Value::as_str).unwrap_or("BUY"))?,
                    position_side: PositionSide::from_str(o.get("ps").and_then(Value::as_str).unwrap_or("BOTH"))?,
                    status: OrderStatus::from_str(o.get("X").and_then(Value::as_str).unwrap_or("NEW"))?,
                    time_in_force: o
                        .get("f")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(TimeInForce::from_str)
                        .transpose()?,
                    price: opt_positive_decimal(o.get("p"), "p")?,
                    trigger_price: opt_positive_decimal(o.get("sp"), "sp")?,
                    activate_price: opt_positive_decimal(o.get("AP"), "AP")?,
                    callback_rate: opt_positive_decimal(o.get("cr"), "cr")?,
                    working_type: o
                        .get("wt")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(WorkingType::from_str)
                        .transpose()?,
                    quantity: opt_positive_decimal(o.get("q"), "q")?,
                    executed_quantity: o
                        .get("z")
                        .map(|v| parse_decimal_value(v, "z"))
                        .transpose()?
                        .unwrap_or(Decimal::ZERO),
                    avg_price: opt_positive_decimal(o.get("ap"), "ap")?,
                    reduce_only: o.get("R").and_then(Value::as_bool).unwrap_or(false),
                    close_position: o.get("cp").and_then(Value::as_bool).unwrap_or(false),
                    price_protect: o.get("pP").and_then(Value::as_bool).unwrap_or(false),
                    update_time_ms: o.get("T").and_then(Value::as_i64).or(Some(event_time_ms)),
                    raw_payload: raw.clone(),
                };
                let realized_pnl = o.get("rp").map(|v| parse_decimal_value(v, "rp")).transpose()?;
                let commission = o.get("n").map(|v| parse_decimal_value(v, "n")).transpose()?;
                let commission_asset = o.get("N").and_then(Value::as_str).map(str::to_owned);
                let trade_id = o
                    .get("t")
                    .and_then(Value::as_i64)
                    .filter(|&id| id > 0)
                    .map(|id| id.to_string());

                Ok(Some(NormalizedStreamEvent::OrderUpdate {
                    category: OrderCategory::Regular,
                    order,
                    realized_pnl,
                    commission,
                    commission_asset,
                    trade_id,
                    event_time_ms,
                }))
            }
            "ALGO_UPDATE" => {
                let o = raw
                    .get("o")
                    .ok_or_else(|| ExchangeError::UpstreamError("Missing `o` in ALGO_UPDATE".to_owned()))?;
                let actual_order_id = o
                    .get("ai")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .and_then(|s| s.parse::<u64>().ok());
                let order = UnifiedOrder {
                    exchange_order_id: actual_order_id,
                    exchange_algo_id: o.get("aid").and_then(Value::as_u64),
                    client_order_id: o.get("caid").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    symbol: o
                        .get("s")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_ascii_uppercase(),
                    category: OrderCategory::AlgoConditional,
                    order_type: OrderType::from_str(o.get("o").and_then(Value::as_str).unwrap_or("STOP_MARKET"))?,
                    side: OrderSide::from_str(o.get("S").and_then(Value::as_str).unwrap_or("SELL"))?,
                    position_side: PositionSide::from_str(o.get("ps").and_then(Value::as_str).unwrap_or("BOTH"))?,
                    status: OrderStatus::from_str(o.get("X").and_then(Value::as_str).unwrap_or("NEW"))?,
                    time_in_force: o
                        .get("f")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(TimeInForce::from_str)
                        .transpose()?,
                    price: opt_positive_decimal(o.get("p"), "p")?,
                    trigger_price: opt_positive_decimal(o.get("tp"), "tp")?,
                    activate_price: opt_positive_decimal(o.get("AP"), "AP")?,
                    callback_rate: opt_positive_decimal(o.get("cr"), "cr")?,
                    working_type: o
                        .get("wt")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(WorkingType::from_str)
                        .transpose()?,
                    quantity: opt_positive_decimal(o.get("q"), "q")?,
                    executed_quantity: o
                        .get("aq")
                        .map(|v| parse_decimal_value(v, "aq"))
                        .transpose()?
                        .unwrap_or(Decimal::ZERO),
                    avg_price: opt_positive_decimal(o.get("ap"), "ap")?,
                    reduce_only: o.get("R").and_then(Value::as_bool).unwrap_or(false),
                    close_position: o.get("cp").and_then(Value::as_bool).unwrap_or(false),
                    price_protect: o.get("pP").and_then(Value::as_bool).unwrap_or(false),
                    update_time_ms: o.get("T").and_then(Value::as_i64).or(Some(event_time_ms)),
                    raw_payload: raw.clone(),
                };

                Ok(Some(NormalizedStreamEvent::OrderUpdate {
                    category: OrderCategory::AlgoConditional,
                    order,
                    realized_pnl: None,
                    commission: None,
                    commission_asset: None,
                    trade_id: None,
                    event_time_ms,
                }))
            }
            "ACCOUNT_UPDATE" => {
                let a = raw
                    .get("a")
                    .ok_or_else(|| ExchangeError::UpstreamError("Missing `a` in ACCOUNT_UPDATE".to_owned()))?;
                let reason = a.get("m").and_then(Value::as_str).unwrap_or("UNKNOWN").to_owned();
                let mut balances = Vec::new();
                if let Some(raw_balances) = a.get("B").and_then(Value::as_array) {
                    for b in raw_balances {
                        balances.push(AccountBalanceDelta {
                            asset: b.get("a").and_then(Value::as_str).unwrap_or_default().to_owned(),
                            wallet_balance: b
                                .get("wb")
                                .map(|v| parse_decimal_value(v, "wb"))
                                .transpose()?
                                .unwrap_or(Decimal::ZERO),
                            cross_wallet_balance: b
                                .get("cw")
                                .map(|v| parse_decimal_value(v, "cw"))
                                .transpose()?
                                .unwrap_or(Decimal::ZERO),
                            balance_change: b
                                .get("bc")
                                .map(|v| parse_decimal_value(v, "bc"))
                                .transpose()?
                                .unwrap_or(Decimal::ZERO),
                        });
                    }
                }
                let mut positions = Vec::new();
                if let Some(raw_positions) = a.get("P").and_then(Value::as_array) {
                    for p in raw_positions {
                        let margin_type = p
                            .get("mt")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(MarginType::from_str)
                            .transpose()?;
                        positions.push(AccountPositionDelta {
                            symbol: p
                                .get("s")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_ascii_uppercase(),
                            position_side: PositionSide::from_str(
                                p.get("ps").and_then(Value::as_str).unwrap_or("BOTH"),
                            )?,
                            position_amt: p
                                .get("pa")
                                .map(|v| parse_decimal_value(v, "pa"))
                                .transpose()?
                                .unwrap_or(Decimal::ZERO),
                            entry_price: p
                                .get("ep")
                                .map(|v| parse_decimal_value(v, "ep"))
                                .transpose()?
                                .unwrap_or(Decimal::ZERO),
                            unrealized_pnl: p
                                .get("up")
                                .map(|v| parse_decimal_value(v, "up"))
                                .transpose()?
                                .unwrap_or(Decimal::ZERO),
                            margin_type,
                        });
                    }
                }
                Ok(Some(NormalizedStreamEvent::AccountUpdate {
                    reason,
                    balances,
                    positions,
                    event_time_ms,
                }))
            }
            _ => Ok(None),
        }
    }
}

pub struct BinanceErrorMapper;

impl BinanceErrorMapper {
    #[must_use]
    pub fn extract_code(body: &str) -> Option<i64> {
        serde_json::from_str::<RawBinanceError>(body).ok().map(|err| err.code)
    }

    #[must_use]
    pub fn map(status: StatusCode, headers: &HeaderMap, body: &str) -> ExchangeError {
        let retry_after_ms = parse_retry_after_ms(headers);

        if let Ok(parsed) = serde_json::from_str::<RawBinanceError>(body) {
            let safe_msg = sanitize_upstream_message(&parsed.msg);
            return match parsed.code {
                -1021 => ExchangeError::TimestampOutOfWindow,
                -1022 | -2014 | -2015 => ExchangeError::AuthenticationFailed,
                -1003 | -1015 => ExchangeError::RateLimited {
                    retry_after_ms: retry_after_ms.unwrap_or(60_000),
                },
                -1111 => ExchangeError::FilterViolation {
                    field: "precision".to_owned(),
                    message: safe_msg,
                },
                -1121 => ExchangeError::SymbolNotFound(safe_msg),
                -2011 | -2013 => ExchangeError::OrderNotFound,
                -2018 | -2019 => ExchangeError::InsufficientMargin {
                    code: parsed.code,
                    message: safe_msg,
                },
                -2021 => ExchangeError::ImmediateTriggerRejected {
                    code: parsed.code,
                    message: safe_msg,
                },
                -4003 => ExchangeError::FilterViolation {
                    field: "quantity".to_owned(),
                    message: safe_msg,
                },
                -4014 => ExchangeError::FilterViolation {
                    field: "price".to_owned(),
                    message: safe_msg,
                },
                -4015 => ExchangeError::FilterViolation {
                    field: "client_order_id".to_owned(),
                    message: safe_msg,
                },
                -4061 | -4067 | -4068 => ExchangeError::PositionModeConflict {
                    code: parsed.code,
                    message: safe_msg,
                },
                -4164 => ExchangeError::FilterViolation {
                    field: "min_notional".to_owned(),
                    message: safe_msg,
                },
                -5047 => ExchangeError::AlgoOrderRejected {
                    code: parsed.code,
                    message: safe_msg,
                },
                other_code => {
                    if status.as_u16() == 429 || status.as_u16() == 418 {
                        ExchangeError::RateLimited {
                            retry_after_ms: retry_after_ms.unwrap_or(60_000),
                        }
                    } else if status.is_server_error() {
                        ExchangeError::UpstreamUnavailable(status.as_u16(), format!("[code {other_code}] {safe_msg}"))
                    } else {
                        ExchangeError::UpstreamError(format!("[code {other_code}] {safe_msg}"))
                    }
                }
            };
        }

        match status.as_u16() {
            401 | 403 => ExchangeError::AuthenticationFailed,
            418 | 429 => ExchangeError::RateLimited {
                retry_after_ms: retry_after_ms.unwrap_or(60_000),
            },
            500..=599 => ExchangeError::UpstreamUnavailable(
                status.as_u16(),
                status
                    .canonical_reason()
                    .unwrap_or("Upstream service unavailable")
                    .to_owned(),
            ),
            _ => ExchangeError::UpstreamError(format!(
                "HTTP {} ({})",
                status.as_u16(),
                status.canonical_reason().unwrap_or("Unexpected upstream response")
            )),
        }
    }
}

fn parse_retry_after_ms(headers: &HeaderMap) -> Option<u64> {
    headers
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|secs| secs.saturating_mul(1_000))
}

fn parse_decimal_value(val: &Value, field: &str) -> Result<Decimal, ExchangeError> {
    match val {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed == "null" {
                Ok(Decimal::ZERO)
            } else {
                Decimal::from_str(trimmed)
                    .map_err(|err| ExchangeError::UpstreamError(format!("Invalid decimal for `{field}`: {err}")))
            }
        }
        Value::Number(n) => Decimal::from_str(&n.to_string())
            .map_err(|err| ExchangeError::UpstreamError(format!("Invalid numeric decimal for `{field}`: {err}"))),
        Value::Null => Ok(Decimal::ZERO),
        _ => Err(ExchangeError::UpstreamError(format!(
            "Expected string or number for `{field}`"
        ))),
    }
}

fn opt_positive_decimal(val: Option<&Value>, field: &str) -> Result<Option<Decimal>, ExchangeError> {
    let Some(v) = val else {
        return Ok(None);
    };
    if v.is_null() {
        return Ok(None);
    }
    if let Value::String(s) = v {
        let trimmed = s.trim();
        if trimmed.is_empty() || trimmed == "null" {
            return Ok(None);
        }
    }
    let parsed = parse_decimal_value(v, field)?;
    if parsed > Decimal::ZERO {
        Ok(Some(parsed.normalize()))
    } else {
        Ok(None)
    }
}

fn parse_tran_id(val: Option<&Value>) -> Result<Option<String>, ExchangeError> {
    match val {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_owned()))
            }
        }
        Some(Value::Number(n)) => Ok(Some(n.to_string())),
        Some(_) => Err(ExchangeError::UpstreamError(
            "Invalid `tranId` type in income record".to_owned(),
        )),
    }
}


fn default_both() -> String {
    "BOTH".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).expect("decimal")
    }

    #[test]
    fn request_parser_routes_regular_and_algo_conditional_orders() {
        let mut limit_req = PlaceOrderRequest::limit("btcusdt", OrderSide::Buy, dec("0.100"), dec("64050.5"));
        limit_req.client_order_id = Some("CR_TRD1_ENTRY".to_owned());
        limit_req.reduce_only = true;

        let (endpoint, params) = BinanceRequestParser::build_place_order(&limit_req, false);
        assert_eq!(endpoint, "/fapi/v1/order");
        assert!(params.contains(&("newClientOrderId".to_owned(), "CR_TRD1_ENTRY".to_owned())));
        assert!(params.contains(&("reduceOnly".to_owned(), "true".to_owned())));
        assert!(params.contains(&("positionSide".to_owned(), "BOTH".to_owned())));
        assert!(params.contains(&("newOrderRespType".to_owned(), "RESULT".to_owned())));

        // Hedge mode omits reduceOnly per Binance OpenAPI 3.0.2
        limit_req.position_side = Some(PositionSide::Long);
        let (_, hedge_params) = BinanceRequestParser::build_place_order(&limit_req, true);
        assert!(!hedge_params.iter().any(|(k, _)| k == "reduceOnly"));
        assert!(hedge_params.contains(&("positionSide".to_owned(), "LONG".to_owned())));

        let algo_req = PlaceOrderRequest {
            symbol: "BTCUSDT".to_owned(),
            side: OrderSide::Sell,
            position_side: Some(PositionSide::Both),
            order_type: OrderType::TrailingStopMarket,
            time_in_force: None,
            quantity: Some(dec("0.05")),
            price: None,
            trigger_price: None,
            activate_price: Some(dec("65000.1")),
            callback_rate: Some(dec("1.5")),
            working_type: None,
            reduce_only: true,
            close_position: false,
            price_protect: true,
            client_order_id: Some("CR_TRD1_TRAIL".to_owned()),
            reference_price: None,
        };
        let (algo_ep, algo_params) = BinanceRequestParser::build_place_order(&algo_req, false);
        assert_eq!(algo_ep, "/fapi/v1/algoOrder");
        assert!(algo_params.contains(&("algoType".to_owned(), "CONDITIONAL".to_owned())));
        assert!(algo_params.contains(&("workingType".to_owned(), "MARK_PRICE".to_owned())));
        assert!(algo_params.contains(&("clientAlgoId".to_owned(), "CR_TRD1_TRAIL".to_owned())));
        assert!(algo_params.contains(&("activatePrice".to_owned(), "65000.1".to_owned())));
        assert!(algo_params.contains(&("callbackRate".to_owned(), "1.5".to_owned())));
        assert!(algo_params.contains(&("priceProtect".to_owned(), "true".to_owned())));
    }

    #[test]
    fn error_mapper_covers_all_critical_binance_codes() {
        let headers = HeaderMap::new();
        let mut rate_headers = HeaderMap::new();
        rate_headers.insert("retry-after", "3".parse().unwrap());

        let cases = vec![
            (
                -1021,
                StatusCode::BAD_REQUEST,
                &headers,
                ExchangeError::TimestampOutOfWindow,
            ),
            (
                -1022,
                StatusCode::BAD_REQUEST,
                &headers,
                ExchangeError::AuthenticationFailed,
            ),
            (
                -2014,
                StatusCode::UNAUTHORIZED,
                &headers,
                ExchangeError::AuthenticationFailed,
            ),
            (
                -2015,
                StatusCode::UNAUTHORIZED,
                &headers,
                ExchangeError::AuthenticationFailed,
            ),
            (
                -1003,
                StatusCode::TOO_MANY_REQUESTS,
                &rate_headers,
                ExchangeError::RateLimited { retry_after_ms: 3_000 },
            ),
            (
                -1015,
                StatusCode::TOO_MANY_REQUESTS,
                &headers,
                ExchangeError::RateLimited { retry_after_ms: 60_000 },
            ),
            (
                -1111,
                StatusCode::BAD_REQUEST,
                &headers,
                ExchangeError::FilterViolation {
                    field: "precision".to_owned(),
                    message: "err".to_owned(),
                },
            ),
            (
                -1121,
                StatusCode::BAD_REQUEST,
                &headers,
                ExchangeError::SymbolNotFound("err".to_owned()),
            ),
            (-2011, StatusCode::BAD_REQUEST, &headers, ExchangeError::OrderNotFound),
            (-2013, StatusCode::BAD_REQUEST, &headers, ExchangeError::OrderNotFound),
            (
                -2018,
                StatusCode::BAD_REQUEST,
                &headers,
                ExchangeError::InsufficientMargin {
                    code: -2018,
                    message: "err".to_owned(),
                },
            ),
            (
                -2019,
                StatusCode::BAD_REQUEST,
                &headers,
                ExchangeError::InsufficientMargin {
                    code: -2019,
                    message: "err".to_owned(),
                },
            ),
            (
                -2021,
                StatusCode::BAD_REQUEST,
                &headers,
                ExchangeError::ImmediateTriggerRejected {
                    code: -2021,
                    message: "err".to_owned(),
                },
            ),
            (
                -4003,
                StatusCode::BAD_REQUEST,
                &headers,
                ExchangeError::FilterViolation {
                    field: "quantity".to_owned(),
                    message: "err".to_owned(),
                },
            ),
            (
                -4014,
                StatusCode::BAD_REQUEST,
                &headers,
                ExchangeError::FilterViolation {
                    field: "price".to_owned(),
                    message: "err".to_owned(),
                },
            ),
            (
                -4015,
                StatusCode::BAD_REQUEST,
                &headers,
                ExchangeError::FilterViolation {
                    field: "client_order_id".to_owned(),
                    message: "err".to_owned(),
                },
            ),
            (
                -4067,
                StatusCode::BAD_REQUEST,
                &headers,
                ExchangeError::PositionModeConflict {
                    code: -4067,
                    message: "err".to_owned(),
                },
            ),
            (
                -4068,
                StatusCode::BAD_REQUEST,
                &headers,
                ExchangeError::PositionModeConflict {
                    code: -4068,
                    message: "err".to_owned(),
                },
            ),
            (
                -4164,
                StatusCode::BAD_REQUEST,
                &headers,
                ExchangeError::FilterViolation {
                    field: "min_notional".to_owned(),
                    message: "err".to_owned(),
                },
            ),
            (
                -5047,
                StatusCode::BAD_REQUEST,
                &headers,
                ExchangeError::AlgoOrderRejected {
                    code: -5047,
                    message: "err".to_owned(),
                },
            ),
        ];

        for (code, status, hdrs, expected) in cases {
            let body = format!(r#"{{"code": {code}, "msg": "err"}}"#);
            assert_eq!(BinanceErrorMapper::map(status, hdrs, &body), expected, "code={code}");
        }

        let html_502 = "<html><body>502 Bad Gateway from https://internal.binance.local:8443</body></html>";
        let mapped_502 = BinanceErrorMapper::map(StatusCode::BAD_GATEWAY, &headers, html_502);
        assert_eq!(
            mapped_502,
            ExchangeError::UpstreamUnavailable(502, "Bad Gateway".to_owned())
        );

        let raw_400 = "Bad request X-MBX-APIKEY=secret123 https://fapi.binance.com/secret";
        let mapped_400 = BinanceErrorMapper::map(StatusCode::BAD_REQUEST, &headers, raw_400);
        assert_eq!(
            mapped_400,
            ExchangeError::UpstreamError("HTTP 400 (Bad Request)".to_owned())
        );

        let json_with_url = r#"{"code": -1099, "msg": "Failed at https://internal.node/v1 api_key=abc123"}"#;
        let mapped_json = BinanceErrorMapper::map(StatusCode::BAD_REQUEST, &headers, json_with_url);
        let text = mapped_json.to_string();
        assert!(text.contains("[code -1099]"));
        assert!(!text.contains("internal.node"));
        assert!(!text.contains("abc123"));
    }

    #[test]
    fn response_parser_handles_leverage_brackets_one_of_and_algo_update() {
        let brackets_obj = r#"{
            "symbol": "ETHUSDT",
            "brackets": [{
                "bracket": 1,
                "initialLeverage": 75,
                "notionalCap": 10000,
                "notionalFloor": 0,
                "maintMarginRatio": 0.0065,
                "cum": 0
            }]
        }"#;
        let parsed = BinanceResponseParser::parse_leverage_brackets(brackets_obj, "ETHUSDT").expect("object shape");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].initial_leverage, 75);
        assert_eq!(parsed[0].maint_margin_ratio, dec("0.0065"));

        let brackets_arr = format!("[{brackets_obj}]");
        let parsed_arr = BinanceResponseParser::parse_leverage_brackets(&brackets_arr, "ETHUSDT").expect("array shape");
        assert_eq!(parsed_arr, parsed);

        let algo_update = r#"{
            "e": "ALGO_UPDATE",
            "E": 1750485492076,
            "o": {
                "caid": "CR_TRD1_SL",
                "aid": 2146760,
                "at": "CONDITIONAL",
                "o": "STOP_MARKET",
                "s": "BTCUSDT",
                "S": "SELL",
                "ps": "BOTH",
                "f": "GTC",
                "q": "0.05",
                "X": "TRIGGERED",
                "ai": "998877",
                "ap": "63000.5",
                "aq": "0.05",
                "tp": "63010.0",
                "p": "0",
                "wt": "MARK_PRICE",
                "cp": false,
                "pP": false,
                "R": true
            }
        }"#;
        let event = BinanceResponseParser::parse_user_stream_event(algo_update)
            .expect("parse ALGO_UPDATE")
            .expect("some event");
        match event {
            NormalizedStreamEvent::OrderUpdate { category, order, .. } => {
                assert_eq!(category, OrderCategory::AlgoConditional);
                assert_eq!(order.exchange_algo_id, Some(2_146_760));
                assert_eq!(order.exchange_order_id, Some(998_877));
                assert_eq!(order.status, OrderStatus::Triggered);
                assert_eq!(order.trigger_price, Some(dec("63010")));
                assert_eq!(order.avg_price, Some(dec("63000.5")));
                assert_eq!(order.activate_price, None);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let expired = r#"{"e":"listenKeyExpired","E":1750485492999}"#;
        assert_eq!(
            BinanceResponseParser::parse_user_stream_event(expired).unwrap(),
            Some(NormalizedStreamEvent::StreamExpired)
        );
    }
}
