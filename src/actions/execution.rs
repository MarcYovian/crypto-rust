use std::str::FromStr;
use std::sync::Arc;

use laravel::model::update;
use laravel::numeric::Decimal as LaravelDecimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use rust_decimal::Decimal;
use serde_json::json;

use crate::actions::risk::{self, RiskActionError};
use crate::exchange::connectors::MockConnector;
use crate::exchange::connectors::binance::validator::BinanceValidator;
use crate::exchange::errors::ExchangeError;
use crate::exchange::registry::ConnectorRegistry;
use crate::exchange::traits::ExchangeConnector;
use crate::exchange::types::{
    ExchangeCredentials, ExchangeProvider, MarginType, OrderSide, OrderStatus, OrderType, PlaceOrderRequest,
    PositionSide, UnifiedOrder, WorkingType,
};
use crate::models::{
    DailyRiskLedger, Exchange, ExchangeAccount, ExchangeCredentialSecret, Instrument, Order, OrderFill, Signal,
    SignalTarget, Trade, TradePolicy, TradeTarget, User, UserTradingProfile,
};
use crate::services::anti_fomo::{self, AntiFomoError, AntiFomoResult, FomoAbortReason};
use crate::services::crypto_vault::{CryptoVault, EncryptedCredentials, VaultError};
use crate::services::deviation::{self, DeviationError};
use crate::services::position_sizer::{self, PositionSizerError};
use crate::services::redis_risk;
use crate::services::signal_parser::SignalSide;

pub(crate) const TAKER_FEE_RATE: Decimal = Decimal::from_parts(4, 0, 0, false, 4); // 0.0004 (4 bps)
const APPROVAL_LOCK_TTL_SECS: u64 = 10;

#[derive(Debug, thiserror::Error)]
pub enum ExecutionError {
    #[error("A trade approval or rejection action is already in progress.")]
    DuplicateActionInProgress,

    #[error("Trade approval window has expired.")]
    ApprovalExpired,

    #[error("Anti-FOMO guard aborted execution ({reason:?}, deviation {adverse_deviation_pct}%).")]
    AntiFomoTriggered {
        reason: FomoAbortReason,
        adverse_deviation_pct: Decimal,
    },

    #[error("Bracket order deployment failed: {0}")]
    BracketDeploymentFailed(String),

    #[error("Invalid trade state: expected {expected}, got {actual}.")]
    InvalidTradeState { expected: String, actual: String },

    #[error("Invalid execution input: {0}")]
    InvalidInput(String),

    #[error("Missing encrypted credentials for exchange account {0}.")]
    MissingCredentials(Uuid),

    #[error(transparent)]
    Risk(#[from] RiskActionError),

    #[error(transparent)]
    AntiFomo(#[from] AntiFomoError),

    #[error(transparent)]
    Deviation(#[from] DeviationError),

    #[error(transparent)]
    PositionSizer(#[from] PositionSizerError),

    #[error(transparent)]
    Exchange(#[from] ExchangeError),

    #[error(transparent)]
    Vault(#[from] VaultError),

    #[error("{0}")]
    Laravel(laravel::Error),
}

impl From<laravel::Error> for ExecutionError {
    fn from(err: laravel::Error) -> Self {
        Self::Laravel(err)
    }
}

impl From<laravel::validation::InvalidInput> for ExecutionError {
    fn from(err: laravel::validation::InvalidInput) -> Self {
        Self::Laravel(err.into())
    }
}

fn emit_trade_ws_update(trade: &Trade) {
    crate::services::ws_publisher::publish_trade_update(
        trade.user_id,
        json!({
            "trade_id": trade.id,
            "exchange_account_id": trade.exchange_account_id,
            "status": trade.status,
            "exit_reason": trade.exit_reason,
        }),
    );
}

#[must_use]
pub fn client_order_id(trade_id: Uuid, purpose: &str) -> String {
    let hex = trade_id.simple().to_string().to_ascii_uppercase();
    let prefix = &hex[..8];
    let suffix = purpose.trim().to_ascii_uppercase();
    let mut id = format!("CR_TRD{prefix}_{suffix}");
    if id.len() > 36 {
        id.truncate(36);
    }
    id
}

pub(crate) async fn resolve_client_order_id(trade_id: Uuid, purpose: &str) -> Result<String, ExecutionError> {
    let candidate = client_order_id(trade_id, purpose);
    let collision = Order::query()
        .filter(Order::client_order_id.eq(&candidate) & Order::trade_id.ne(trade_id))
        .exists()
        .await?;

    if !collision {
        return Ok(candidate);
    }

    let hex = trade_id.simple().to_string().to_ascii_uppercase();
    let prefix = &hex[..8];
    let tail = &hex[hex.len() - 6..];
    let suffix = purpose.trim().to_ascii_uppercase();
    let mut disambiguated = format!("CR_TRD{prefix}{tail}_{suffix}");
    if disambiguated.len() > 36 {
        disambiguated.truncate(36);
    }
    Ok(disambiguated)
}

pub(crate) fn map_order_status_for_db(status: OrderStatus, executed_quantity: Decimal) -> &'static str {
    match status {
        OrderStatus::New | OrderStatus::Triggering => "NEW",
        OrderStatus::PartiallyFilled => "PARTIALLY_FILLED",
        OrderStatus::Filled => "FILLED",
        OrderStatus::Canceled => "CANCELED",
        OrderStatus::Expired => "EXPIRED",
        OrderStatus::Rejected => "REJECTED",
        OrderStatus::Triggered => "TRIGGERED",
        OrderStatus::Finished => {
            if executed_quantity > Decimal::ZERO {
                "FILLED"
            } else {
                "CANCELED"
            }
        }
    }
}

pub(crate) fn to_rust_decimal(field: &str, val: &LaravelDecimal) -> Result<Decimal, ExecutionError> {
    Decimal::from_str(&val.to_string())
        .map_err(|err| ExecutionError::InvalidInput(format!("failed converting {field} `{val}`: {err}")))
}

pub(crate) fn to_laravel_decimal(val: Decimal) -> Result<LaravelDecimal, ExecutionError> {
    to_laravel_decimal_dp(val, 8)
}

pub(crate) fn to_laravel_decimal_dp(val: Decimal, dp: u32) -> Result<LaravelDecimal, ExecutionError> {
    let rounded = val.round_dp(dp).normalize();
    let clean = if rounded.is_zero() { Decimal::ZERO } else { rounded };
    LaravelDecimal::from_str(&clean.to_string())
        .map_err(|err| ExecutionError::InvalidInput(format!("failed converting decimal `{val}`: {err}")))
}

pub(crate) fn parse_signal_side(side: &str) -> Result<SignalSide, ExecutionError> {
    match side.trim().to_ascii_uppercase().as_str() {
        "LONG" => Ok(SignalSide::Long),
        "SHORT" => Ok(SignalSide::Short),
        other => Err(ExecutionError::InvalidInput(format!(
            "unsupported trade side `{other}`"
        ))),
    }
}

pub(crate) fn exit_order_side(side: SignalSide) -> OrderSide {
    match side {
        SignalSide::Long => OrderSide::Sell,
        SignalSide::Short => OrderSide::Buy,
    }
}

pub(crate) fn position_side_for_trade(position_mode: &str, side: SignalSide) -> PositionSide {
    if position_mode.eq_ignore_ascii_case("HEDGE") {
        match side {
            SignalSide::Long => PositionSide::Long,
            SignalSide::Short => PositionSide::Short,
        }
    } else {
        PositionSide::Both
    }
}

pub(crate) fn compute_gross_pnl(side: SignalSide, entry_price: Decimal, exit_price: Decimal, qty: Decimal) -> Decimal {
    match side {
        SignalSide::Long => (exit_price - entry_price) * qty,
        SignalSide::Short => (entry_price - exit_price) * qty,
    }
}

pub async fn build_connector_for_account(
    account: &ExchangeAccount,
    registry: &ConnectorRegistry,
) -> Result<Arc<dyn ExchangeConnector>, ExecutionError> {
    let exchange = Exchange::find_or_fail(account.exchange_id).await?;
    let provider = ExchangeProvider::from_str(&exchange.code)?;

    if let Some(custom) = registry.get_override(provider, account.is_testnet) {
        return Ok(custom);
    }

    if let Some(secret) = ExchangeCredentialSecret::find(account.id).await? {
        let encrypted = EncryptedCredentials {
            api_key_masked: secret.api_key_masked,
            encrypted_api_key: secret.encrypted_api_key,
            encrypted_api_secret: secret.encrypted_api_secret,
            encrypted_passphrase: secret.encrypted_passphrase,
            api_key_iv: secret.api_key_iv,
            api_secret_iv: secret.api_secret_iv,
            passphrase_iv: secret.passphrase_iv,
            api_key_auth_tag: secret.api_key_auth_tag,
            api_secret_auth_tag: secret.api_secret_auth_tag,
            passphrase_auth_tag: secret.passphrase_auth_tag,
            key_salt: secret.key_salt,
            encryption_version: secret.encryption_version,
        };
        let decrypted = CryptoVault::decrypt_credentials_async(account.user_id, encrypted).await?;
        let creds = ExchangeCredentials::new(decrypted.api_key, decrypted.api_secret, decrypted.passphrase);
        return Ok(registry.build_authenticated(provider, account.is_testnet, creds)?);
    }

    if registry.uses_mock_driver(provider) {
        let mock = MockConnector::new(account.is_testnet);
        if account.position_mode.eq_ignore_ascii_case("HEDGE") {
            let mut cfg = mock.get_account_config().await?;
            cfg.dual_side_position = true;
            mock.set_account_config(cfg);
        }
        return Ok(Arc::new(mock));
    }

    Err(ExecutionError::MissingCredentials(account.id))
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn save_order_record(
    trade: &Trade,
    unified: &UnifiedOrder,
    purpose: &str,
    target_id: Option<Uuid>,
    parent_algo_order_id: Option<Uuid>,
    fallback_qty: Decimal,
    executed_at: Option<Timestamp>,
) -> Result<Order, ExecutionError> {
    let quantity = to_laravel_decimal(unified.quantity.unwrap_or(fallback_qty))?;
    let executed_quantity = to_laravel_decimal(unified.executed_quantity)?;
    let price = unified.price.map(to_laravel_decimal).transpose()?;
    let trigger_price = unified.trigger_price.map(to_laravel_decimal).transpose()?;
    let activate_price = unified.activate_price.map(to_laravel_decimal).transpose()?;
    let callback_rate = unified.callback_rate.map(to_laravel_decimal).transpose()?;
    let avg_fill_price = unified.avg_price.map(to_laravel_decimal).transpose()?;
    let status = map_order_status_for_db(unified.status, unified.executed_quantity);
    let working_type = unified.working_type.map(|w| w.as_str().to_owned());

    let order = Order::create()
        .trade_id(trade.id)
        .user_id(trade.user_id)
        .target_id(target_id)
        .parent_algo_order_id(parent_algo_order_id)
        .order_category(unified.category.as_str())
        .exchange_order_id(unified.exchange_order_id.map(|id| id.to_string()))
        .exchange_algo_id(unified.exchange_algo_id.map(|id| id.to_string()))
        .client_order_id(unified.client_order_id.clone())
        .order_type(unified.order_type.as_str())
        .purpose(purpose)
        .side(unified.side.as_str())
        .position_side(unified.position_side.as_str())
        .working_type(working_type)
        .price(price)
        .trigger_price(trigger_price)
        .activate_price(activate_price)
        .callback_rate(callback_rate)
        .quantity(quantity)
        .executed_quantity(executed_quantity)
        .avg_fill_price(avg_fill_price)
        .status(status)
        .reduce_only(unified.reduce_only)
        .close_position(unified.close_position)
        .raw_exchange_response(unified.raw_payload.clone())
        .executed_at(executed_at)
        .await?;

    Ok(order)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn record_order_fill_if_absent(
    order: &Order,
    exchange_trade_id: &str,
    price: Decimal,
    quantity: Decimal,
    commission: Decimal,
    commission_asset: &str,
    realized_pnl: Decimal,
    is_maker: bool,
    filled_at: Timestamp,
) -> Result<Option<OrderFill>, ExecutionError> {
    if price <= Decimal::ZERO || quantity <= Decimal::ZERO {
        return Ok(None);
    }

    if let Some(_existing) = OrderFill::query()
        .filter(OrderFill::order_id.eq(order.id) & OrderFill::exchange_trade_id.eq(exchange_trade_id))
        .first()
        .await?
    {
        return Ok(None);
    }

    let quote_qty = (price * quantity).max(Decimal::ZERO);
    let commission_usdt = if commission_asset.eq_ignore_ascii_case("USDT") {
        commission
    } else {
        quote_qty * TAKER_FEE_RATE
    };

    let fill = OrderFill::create()
        .order_id(order.id)
        .trade_id(order.trade_id)
        .exchange_trade_id(exchange_trade_id)
        .price(to_laravel_decimal(price)?)
        .quantity(to_laravel_decimal(quantity)?)
        .quote_qty(to_laravel_decimal(quote_qty)?)
        .commission(to_laravel_decimal(commission)?)
        .commission_asset(commission_asset)
        .commission_usdt(to_laravel_decimal(commission_usdt)?)
        .realized_pnl(to_laravel_decimal(realized_pnl)?)
        .is_maker(is_maker)
        .filled_at(filled_at)
        .await?;

    Ok(Some(fill))
}

pub(crate) async fn recompute_trade_financials(trade: &mut Trade) -> Result<Decimal, ExecutionError> {
    let fills = OrderFill::query()
        .filter(OrderFill::trade_id.eq(trade.id))
        .get()
        .await?;

    let mut gross_pnl = Decimal::ZERO;
    let mut total_fee = Decimal::ZERO;
    for fill in fills {
        gross_pnl += to_rust_decimal("fill.realized_pnl", &fill.realized_pnl)?;
        total_fee += to_rust_decimal("fill.commission_usdt", &fill.commission_usdt)?;
    }

    let net_pnl = gross_pnl - total_fee;
    let initial_margin = to_rust_decimal("initial_margin", &trade.initial_margin)?;
    let net_roi_pct = if initial_margin > Decimal::ZERO {
        (net_pnl * Decimal::ONE_HUNDRED / initial_margin).round_dp(4)
    } else {
        Decimal::ZERO
    };

    let realized_pnl_db = to_laravel_decimal(net_pnl)?;
    let total_fee_db = to_laravel_decimal(total_fee)?;
    let net_roi_db = to_laravel_decimal_dp(net_roi_pct, 4)?;

    update!(trade {
        realized_pnl: realized_pnl_db,
        total_fee_usdt: total_fee_db,
        net_roi_pct: net_roi_db,
    })
    .await?;

    Ok(net_pnl)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn deploy_protective_sl_or_flatten(
    trade: &mut Trade,
    symbol: &str,
    connector: &dyn ExchangeConnector,
    side: SignalSide,
    position_side: PositionSide,
    fill_qty: Decimal,
    fill_price: Decimal,
    tick_size: Decimal,
) -> Result<Order, ExecutionError> {
    let now_ts = laravel::now().timestamp();
    let sl_price_raw = to_rust_decimal("stop_loss", &trade.stop_loss)?;
    let sl_trigger = BinanceValidator::round_to_tick(sl_price_raw, tick_size)?;
    let exit_side = exit_order_side(side);

    let sl_req = PlaceOrderRequest {
        symbol: symbol.to_owned(),
        side: exit_side,
        position_side: Some(position_side),
        order_type: OrderType::StopMarket,
        time_in_force: None,
        quantity: Some(fill_qty),
        price: None,
        trigger_price: Some(sl_trigger),
        activate_price: None,
        callback_rate: None,
        working_type: Some(WorkingType::MarkPrice),
        reduce_only: true,
        close_position: false,
        price_protect: false,
        client_order_id: Some(resolve_client_order_id(trade.id, "SL").await?),
        reference_price: None,
    };

    match connector.place_order(sl_req).await {
        Ok(sl_unified) => {
            let sl_order = save_order_record(trade, &sl_unified, "SL", None, None, fill_qty, None).await?;
            let exec_entry_db = to_laravel_decimal(fill_price)?;
            let remaining_db = to_laravel_decimal(fill_qty)?;
            let curr_sl_db = to_laravel_decimal(sl_trigger)?;

            update!(trade {
                status: "OPEN",
                executed_entry: Some(exec_entry_db),
                current_stop_loss: curr_sl_db,
                remaining_qty: remaining_db,
                opened_at: Some(now_ts),
            })
            .await?;

            recompute_trade_financials(trade).await?;

            risk::record_audit_event(
                trade.user_id,
                Some(trade.exchange_account_id),
                Some(trade.id),
                "TRADE_OPENED",
                json!({
                    "trade_id": trade.id,
                    "symbol": symbol,
                    "executed_entry": fill_price.to_string(),
                    "filled_qty": fill_qty.to_string(),
                    "stop_loss": sl_trigger.to_string(),
                    "sl_order_id": sl_order.id,
                }),
            )
            .await?;

            emit_trade_ws_update(trade);

            Ok(sl_order)
        }
        Err(sl_err) => {
            let err_msg = sl_err.to_string();
            let mut flatten_req = PlaceOrderRequest::market(symbol, exit_side, fill_qty);
            flatten_req.position_side = Some(position_side);
            flatten_req.reduce_only = true;
            flatten_req.client_order_id = Some(resolve_client_order_id(trade.id, "FLATTEN").await?);
            flatten_req.reference_price = Some(fill_price);

            let mut flatten_order_id: Option<Uuid> = None;
            let mut flatten_error: Option<String> = None;
            match connector.place_order(flatten_req).await {
                Ok(flatten_unified) => {
                    let flatten_order = save_order_record(
                        trade,
                        &flatten_unified,
                        "EMERGENCY_FLATTEN",
                        None,
                        None,
                        fill_qty,
                        Some(now_ts),
                    )
                    .await?;
                    flatten_order_id = Some(flatten_order.id);

                    if flatten_unified.executed_quantity > Decimal::ZERO {
                        let flatten_price = flatten_unified.avg_price.unwrap_or(fill_price);
                        let flatten_qty = flatten_unified.executed_quantity;
                        let commission = flatten_price * flatten_qty * TAKER_FEE_RATE;
                        let gross_pnl = compute_gross_pnl(side, fill_price, flatten_price, flatten_qty);

                        record_order_fill_if_absent(
                            &flatten_order,
                            &format!("flatten-{}", flatten_order.id),
                            flatten_price,
                            flatten_qty,
                            commission,
                            "USDT",
                            gross_pnl,
                            false,
                            now_ts,
                        )
                        .await?;
                    }
                }
                Err(flatten_err) => {
                    tracing::error!(
                        trade_id = %trade.id,
                        symbol = %symbol,
                        sl_error = %err_msg,
                        flatten_error = %flatten_err,
                        "Emergency flatten failed after SL placement failure"
                    );
                    flatten_error = Some(flatten_err.to_string());
                }
            }

            let exec_entry_db = to_laravel_decimal(fill_price)?;
            let zero_db = to_laravel_decimal(Decimal::ZERO)?;

            update!(trade {
                status: "FAILED",
                exit_reason: Some("SL_PLACEMENT_FLATTEN"),
                executed_entry: Some(exec_entry_db),
                remaining_qty: zero_db,
                opened_at: Some(now_ts),
                closed_at: Some(now_ts),
            })
            .await?;

            recompute_trade_financials(trade).await?;

            risk::record_audit_event(
                trade.user_id,
                Some(trade.exchange_account_id),
                Some(trade.id),
                "SL_PLACEMENT_FLATTEN",
                json!({
                    "trade_id": trade.id,
                    "symbol": symbol,
                    "sl_error": err_msg,
                    "flatten_order_id": flatten_order_id,
                    "flatten_error": flatten_error,
                }),
            )
            .await?;

            emit_trade_ws_update(trade);

            let detail = match flatten_error {
                Some(fe) => format!("SL placement failed ({err_msg}); emergency flatten also failed ({fe})"),
                None => format!("SL placement failed ({err_msg}); emergency flatten executed"),
            };
            Err(ExecutionError::BracketDeploymentFailed(detail))
        }
    }
}

pub async fn approve_and_execute_trade(
    user: &User,
    trade_id: Uuid,
    registry: &ConnectorRegistry,
) -> Result<Trade, ExecutionError> {
    let lock_key = redis_risk::trade_approval_lock_key(user.id, trade_id);
    let Some(lock_token) = redis_risk::acquire_lock(&lock_key, APPROVAL_LOCK_TTL_SECS).await? else {
        return Err(ExecutionError::DuplicateActionInProgress);
    };

    let result = approve_and_execute_trade_inner(user, trade_id, registry).await;

    if let Err(err) = redis_risk::release_lock(&lock_key, &lock_token).await {
        tracing::warn!(
            user_id = user.id,
            trade_id = %trade_id,
            error = %err,
            "Failed releasing trade approval lock"
        );
    }

    if let Ok(ref trade) = result
        && let Err(err) = crate::actions::telegram_bot::notify_trade_update(trade.id).await
    {
        tracing::warn!(trade_id = %trade_id, error = %err, "Failed sending Telegram trade notification");
    }

    result
}

async fn approve_and_execute_trade_inner(
    user: &User,
    trade_id: Uuid,
    registry: &ConnectorRegistry,
) -> Result<Trade, ExecutionError> {
    let mut trade = Trade::find_or_fail(trade_id).await?;
    user.authorize(TradePolicy::update, &trade).await?;
    risk::assert_trading_allowed(user.id, trade.exchange_account_id).await?;
    risk::assert_within_concurrent_trade_limit(user.id).await?;

    if trade.status != "PENDING_APPROVAL" {
        return Err(ExecutionError::InvalidTradeState {
            expected: "PENDING_APPROVAL".to_owned(),
            actual: trade.status.clone(),
        });
    }

    let now_ts = laravel::now().timestamp();
    if trade.approval_expires_at <= now_ts {
        update!(trade {
            status: "EXPIRED",
            exit_reason: Some("APPROVAL_EXPIRED"),
            closed_at: Some(now_ts),
        })
        .await?;

        risk::record_audit_event(
            user.id,
            Some(trade.exchange_account_id),
            Some(trade.id),
            "APPROVAL_EXPIRED",
            json!({
                "trade_id": trade.id,
                "approval_expires_at": trade.approval_expires_at,
                "expired_at": now_ts,
            }),
        )
        .await?;

        emit_trade_ws_update(&trade);

        return Err(ExecutionError::ApprovalExpired);
    }

    let signal = Signal::find_or_fail(trade.signal_id).await?;
    let instrument = Instrument::find_or_fail(trade.instrument_id).await?;
    let account = ExchangeAccount::find_or_fail(trade.exchange_account_id).await?;
    let profile = UserTradingProfile::find(user.id).await?;

    let mut targets = TradeTarget::query()
        .filter(TradeTarget::trade_id.eq(trade.id))
        .order_by(TradeTarget::target_index.asc())
        .get()
        .await?;

    if targets.is_empty() {
        let sig_targets = SignalTarget::query()
            .filter(SignalTarget::signal_id.eq(signal.id))
            .order_by(SignalTarget::target_index.asc())
            .get()
            .await?;
        let total = sig_targets.len();
        for st in sig_targets {
            let sl_action = if total > 1 && st.target_index == 1 {
                "MOVE_BEP"
            } else if total > 2 && st.target_index == 2 {
                "MOVE_TRAILING"
            } else {
                "NONE"
            };
            let tt = TradeTarget::create()
                .trade_id(trade.id)
                .target_index(st.target_index)
                .target_price(st.target_price)
                .allocation_pct(st.allocation_pct)
                .sl_action_on_hit(sl_action)
                .await?;
            targets.push(tt);
        }
    }

    if targets.is_empty() {
        return Err(ExecutionError::InvalidInput(
            "Trade has no take-profit targets".to_owned(),
        ));
    }

    let connector = build_connector_for_account(&account, registry).await?;
    let provider = connector.provider();
    let side = parse_signal_side(&trade.side)?;

    let planned_entry = to_rust_decimal("planned_entry", &trade.planned_entry)?;
    let stop_loss = to_rust_decimal("stop_loss", &trade.stop_loss)?;
    let tp1_price = to_rust_decimal("tp1", &targets[0].target_price)?;
    let entry_min = signal
        .entry_min
        .as_ref()
        .map(|d| to_rust_decimal("entry_min", d))
        .transpose()?;
    let entry_max = signal
        .entry_max
        .as_ref()
        .map(|d| to_rust_decimal("entry_max", d))
        .transpose()?;
    let max_fomo_dev = profile
        .as_ref()
        .map(|p| to_rust_decimal("max_fomo_deviation_pct", &p.max_fomo_deviation_pct))
        .transpose()?;

    if let AntiFomoResult::Aborted {
        reason,
        adverse_deviation_pct,
    } = anti_fomo::check_pre_flight_anti_fomo(
        provider,
        &instrument.ticker,
        connector.as_ref(),
        side,
        planned_entry,
        entry_min,
        entry_max,
        stop_loss,
        tp1_price,
        max_fomo_dev,
    )
    .await?
    {
        let abort_ts = laravel::now().timestamp();
        update!(trade {
            status: "ABORTED_FOMO",
            exit_reason: Some("FOMO_ABORT"),
            closed_at: Some(abort_ts),
        })
        .await?;

        risk::record_audit_event(
            user.id,
            Some(trade.exchange_account_id),
            Some(trade.id),
            "FOMO_ABORTED",
            json!({
                "trade_id": trade.id,
                "reason": reason,
                "adverse_deviation_pct": adverse_deviation_pct.to_string(),
            }),
        )
        .await?;

        emit_trade_ws_update(&trade);

        return Err(ExecutionError::AntiFomoTriggered {
            reason,
            adverse_deviation_pct,
        });
    }

    let is_market_entry = signal.proposed_order_type.eq_ignore_ascii_case("MARKET");
    let entry_price = if is_market_entry {
        deviation::fetch_live_mark_price(provider, &instrument.ticker, connector.as_ref())
            .await?
            .mark_price
    } else {
        planned_entry
    };

    let risk_pct = match profile.as_ref() {
        Some(p) => to_rust_decimal("risk_per_trade_pct", &p.risk_per_trade_pct)?,
        None => to_rust_decimal("risk_pct_snapshot", &trade.risk_pct_snapshot)?,
    };
    let risk_basis_override = match profile.as_ref() {
        Some(p) if p.risk_sizing_mode == "STEP" => {
            if let Some(ref step_db) = p.risk_balance_step {
                let today = laravel::now().date();
                let existing_snapshot = DailyRiskLedger::query()
                    .filter(
                        DailyRiskLedger::exchange_account_id.eq(trade.exchange_account_id)
                            & DailyRiskLedger::trade_date.eq(today),
                    )
                    .first()
                    .await?
                    .map(|l| l.starting_equity)
                    .filter(|eq| *eq > LaravelDecimal::from(0));

                let snapshot_db = match existing_snapshot {
                    Some(eq) => eq,
                    None => {
                        tracing::warn!(
                            trade_id = %trade.id,
                            exchange_account_id = %trade.exchange_account_id,
                            "Daily equity snapshot missing for today; capturing live balance fallback"
                        );
                        let live_snap = connector.get_account_snapshot().await?;
                        risk::ensure_daily_equity_snapshot(
                            user.id,
                            trade.exchange_account_id,
                            to_laravel_decimal(live_snap.total_margin_balance)?,
                        )
                        .await?
                    }
                };

                let snapshot_dec = to_rust_decimal("starting_equity", &snapshot_db)?;
                let step_dec = to_rust_decimal("risk_balance_step", step_db)?;
                let basis = position_sizer::step_risk_basis(snapshot_dec, step_dec)?;
                tracing::info!(
                    trade_id = %trade.id,
                    risk_sizing_mode = "STEP",
                    snapshot_equity = %snapshot_dec,
                    step = %step_dec,
                    risk_basis = %basis,
                    "Resolved STEP risk basis"
                );
                Some(basis)
            } else {
                None
            }
        }
        _ => None,
    };
    let requested_leverage = u32::try_from(trade.leverage.max(1)).unwrap_or(10);
    let tp_allocations: Vec<Decimal> = targets
        .iter()
        .map(|t| to_rust_decimal("allocation_pct", &t.allocation_pct))
        .collect::<Result<Vec<_>, _>>()?;

    let sized = position_sizer::compute_position_size(
        provider,
        &instrument.ticker,
        connector.as_ref(),
        entry_price,
        stop_loss,
        risk_pct,
        requested_leverage,
        tp_allocations,
        Some(&instrument),
        risk_basis_override,
    )
    .await?;

    let acct_cfg = connector.get_account_config().await?;
    let position_mode = if acct_cfg.dual_side_position {
        "HEDGE"
    } else {
        "ONE_WAY"
    };
    let position_side = position_side_for_trade(position_mode, side);

    let lot_db = to_laravel_decimal(sized.lot_size)?;
    let margin_db = to_laravel_decimal(sized.required_margin)?;
    let risk_amt_db = to_laravel_decimal(sized.risk_amount_usdt)?;
    let risk_pct_db = to_laravel_decimal_dp(risk_pct, 2)?;
    let effective_lev_i32 = i32::try_from(sized.effective_leverage).unwrap_or(trade.leverage);

    let planned_qtys_db: Vec<LaravelDecimal> = sized
        .target_qtys
        .iter()
        .map(|qty| to_laravel_decimal(*qty))
        .collect::<Result<Vec<_>, _>>()?;

    let limit_outcome = laravel::db::transaction(async |_| {
        if let Err(err) = risk::assert_within_concurrent_trade_limit(user.id).await {
            return Ok::<Result<(), RiskActionError>, laravel::Error>(Err(err));
        }

        update!(trade {
            status: "EXECUTING",
            lot_size: lot_db.clone(),
            remaining_qty: lot_db,
            initial_margin: margin_db,
            risk_amount_usdt: risk_amt_db,
            risk_pct_snapshot: risk_pct_db,
            leverage: effective_lev_i32,
            position_mode: position_mode,
        })
        .await?;

        for (target, planned_qty_db) in targets.iter_mut().zip(planned_qtys_db.iter()) {
            update!(target {
                planned_qty: planned_qty_db.clone(),
            })
            .await?;
        }

        Ok::<Result<(), RiskActionError>, laravel::Error>(Ok(()))
    })
    .await?;
    limit_outcome?;

    let margin_type = MarginType::from_str(&trade.margin_mode).unwrap_or(MarginType::Crossed);
    if let Err(err) = connector.set_margin_type(&instrument.ticker, margin_type).await {
        return fail_execution(&mut trade, &instrument.ticker, err.into()).await;
    }
    if let Err(err) = connector
        .set_leverage(&instrument.ticker, sized.effective_leverage)
        .await
    {
        return fail_execution(&mut trade, &instrument.ticker, err.into()).await;
    }

    let entry_side = match side {
        SignalSide::Long => OrderSide::Buy,
        SignalSide::Short => OrderSide::Sell,
    };
    let entry_cid = resolve_client_order_id(trade.id, "ENTRY").await?;
    let mut entry_req = if is_market_entry {
        let mut req = PlaceOrderRequest::market(&instrument.ticker, entry_side, sized.lot_size);
        req.reference_price = Some(entry_price);
        req
    } else {
        let rounded_entry = BinanceValidator::round_to_tick(entry_price, sized.rules.tick_size)?;
        PlaceOrderRequest::limit(&instrument.ticker, entry_side, sized.lot_size, rounded_entry)
    };
    entry_req.position_side = Some(position_side);
    entry_req.client_order_id = Some(entry_cid);

    let entry_unified = match connector.place_order(entry_req).await {
        Ok(order) => order,
        Err(err) => return fail_execution(&mut trade, &instrument.ticker, err.into()).await,
    };

    let exec_ts = laravel::now().timestamp();
    let is_filled = matches!(entry_unified.status, OrderStatus::Filled)
        || (matches!(entry_unified.status, OrderStatus::PartiallyFilled)
            && entry_unified.executed_quantity > Decimal::ZERO);

    if is_filled {
        let fill_qty = if entry_unified.executed_quantity > Decimal::ZERO {
            entry_unified.executed_quantity
        } else {
            sized.lot_size
        };
        let fill_price = entry_unified.avg_price.unwrap_or(entry_price);
        let entry_order = save_order_record(
            &trade,
            &entry_unified,
            "ENTRY",
            None,
            None,
            sized.lot_size,
            Some(exec_ts),
        )
        .await?;

        let commission = fill_price * fill_qty * TAKER_FEE_RATE;
        record_order_fill_if_absent(
            &entry_order,
            &format!("entry-{}", entry_order.id),
            fill_price,
            fill_qty,
            commission,
            "USDT",
            Decimal::ZERO,
            false,
            exec_ts,
        )
        .await?;

        deploy_protective_sl_or_flatten(
            &mut trade,
            &instrument.ticker,
            connector.as_ref(),
            side,
            position_side,
            fill_qty,
            fill_price,
            sized.rules.tick_size,
        )
        .await?;

        Ok(trade)
    } else if entry_unified.status == OrderStatus::New {
        let entry_order = save_order_record(&trade, &entry_unified, "ENTRY", None, None, sized.lot_size, None).await?;

        update!(trade {
            status: "WAITING_ENTRY",
        })
        .await?;

        risk::record_audit_event(
            user.id,
            Some(trade.exchange_account_id),
            Some(trade.id),
            "ENTRY_ORDER_PLACED",
            json!({
                "trade_id": trade.id,
                "symbol": instrument.ticker,
                "order_id": entry_order.id,
                "client_order_id": entry_order.client_order_id,
                "price": entry_unified.price.map(|p| p.to_string()),
                "quantity": sized.lot_size.to_string(),
            }),
        )
        .await?;

        emit_trade_ws_update(&trade);

        Ok(trade)
    } else {
        save_order_record(&trade, &entry_unified, "ENTRY", None, None, sized.lot_size, None).await?;
        fail_execution(
            &mut trade,
            &instrument.ticker,
            ExecutionError::BracketDeploymentFailed(format!(
                "Unexpected entry order status `{}`",
                entry_unified.status
            )),
        )
        .await
    }
}

async fn fail_execution(trade: &mut Trade, symbol: &str, err: ExecutionError) -> Result<Trade, ExecutionError> {
    let fail_ts = laravel::now().timestamp();
    let zero_db = to_laravel_decimal(Decimal::ZERO)?;

    update!(trade {
        status: "FAILED",
        exit_reason: Some("EXECUTION_ERROR"),
        remaining_qty: zero_db,
        closed_at: Some(fail_ts),
    })
    .await?;

    risk::record_audit_event(
        trade.user_id,
        Some(trade.exchange_account_id),
        Some(trade.id),
        "EXECUTION_FAILED",
        json!({
            "trade_id": trade.id,
            "symbol": symbol,
            "error": err.to_string(),
        }),
    )
    .await?;

    emit_trade_ws_update(trade);

    Err(err)
}

pub async fn reject_trade(user: &User, trade_id: Uuid) -> Result<Trade, ExecutionError> {
    let lock_key = redis_risk::trade_approval_lock_key(user.id, trade_id);
    let Some(lock_token) = redis_risk::acquire_lock(&lock_key, APPROVAL_LOCK_TTL_SECS).await? else {
        return Err(ExecutionError::DuplicateActionInProgress);
    };

    let result = reject_trade_inner(user, trade_id).await;

    if let Err(err) = redis_risk::release_lock(&lock_key, &lock_token).await {
        tracing::warn!(
            user_id = user.id,
            trade_id = %trade_id,
            error = %err,
            "Failed releasing trade rejection lock"
        );
    }

    if let Ok(ref trade) = result
        && let Err(err) = crate::actions::telegram_bot::notify_trade_update(trade.id).await
    {
        tracing::warn!(trade_id = %trade_id, error = %err, "Failed sending Telegram trade notification");
    }

    result
}

async fn reject_trade_inner(user: &User, trade_id: Uuid) -> Result<Trade, ExecutionError> {
    let mut trade = Trade::find_or_fail(trade_id).await?;
    user.authorize(TradePolicy::update, &trade).await?;

    if trade.status != "PENDING_APPROVAL" {
        return Err(ExecutionError::InvalidTradeState {
            expected: "PENDING_APPROVAL".to_owned(),
            actual: trade.status.clone(),
        });
    }

    let now_ts = laravel::now().timestamp();
    update!(trade {
        status: "REJECTED",
        exit_reason: Some("USER_REJECTED"),
        closed_at: Some(now_ts),
    })
    .await?;

    risk::record_audit_event(
        user.id,
        Some(trade.exchange_account_id),
        Some(trade.id),
        "TRADE_REJECTED",
        json!({
            "trade_id": trade.id,
            "rejected_at": now_ts,
        }),
    )
    .await?;

    emit_trade_ws_update(&trade);

    Ok(trade)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_order_id_format_and_length() {
        let id = Uuid::parse_str("12345678-90ab-cdef-1234-567890abcdef").unwrap();
        assert_eq!(client_order_id(id, "entry"), "CR_TRD12345678_ENTRY");
        assert_eq!(client_order_id(id, "tp1"), "CR_TRD12345678_TP1");
        assert_eq!(client_order_id(id, "bep_sl"), "CR_TRD12345678_BEP_SL");
        assert_eq!(client_order_id(id, "trailing_sl"), "CR_TRD12345678_TRAILING_SL");
        assert_eq!(client_order_id(id, "manual_exit"), "CR_TRD12345678_MANUAL_EXIT");

        let long_id = client_order_id(id, "VERY_LONG_PURPOSE_NAME_THAT_EXCEEDS_36_CHARS");
        assert!(long_id.len() <= 36);
    }

    #[test]
    fn order_status_db_mapping_respects_check_constraint() {
        assert_eq!(map_order_status_for_db(OrderStatus::Triggering, Decimal::ZERO), "NEW");
        assert_eq!(map_order_status_for_db(OrderStatus::Finished, Decimal::ONE), "FILLED");
        assert_eq!(
            map_order_status_for_db(OrderStatus::Finished, Decimal::ZERO),
            "CANCELED"
        );
        assert_eq!(
            map_order_status_for_db(OrderStatus::Triggered, Decimal::ZERO),
            "TRIGGERED"
        );
        assert_eq!(
            map_order_status_for_db(OrderStatus::PartiallyFilled, Decimal::ONE),
            "PARTIALLY_FILLED"
        );
    }
}
