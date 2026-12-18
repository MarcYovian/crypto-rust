use std::collections::HashMap;
use std::str::FromStr;

use laravel::db;
use laravel::numeric::Decimal as LaravelDecimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::{Timestamp, ToSpan};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::Serialize;
use serde_json::json;

use crate::actions::execution;
use crate::actions::risk;
use crate::exchange::errors::ExchangeError;
use crate::exchange::registry::ConnectorRegistry;
use crate::exchange::types::ExchangeProvider;
use crate::http::envelope::PaginationMeta;
use crate::models::{
    Exchange, ExchangeAccount, ExchangeAccountPolicy, Instrument, Signal, SignalPolicy, SignalTarget, Trade,
    TradeTarget, User, UserTradingProfile,
};
use crate::services::deviation;
use crate::services::signal_parser::{self, ParsedSignal};

const DEFAULT_RISK_PCT: &str = "2.00";
const DEFAULT_SL_APPROVAL_EXPIRY_SECS: i64 = 180;
const FALLBACK_DECIMAL_STR: &str = "0.00000001";
const MIN_DEVIATION_PCT: Decimal = Decimal::from_parts(99_999_999, 0, 0, true, 4); // -9999.9999
const MAX_DEVIATION_PCT: Decimal = Decimal::from_parts(99_999_999, 0, 0, false, 4); //  9999.9999

#[derive(Clone, Debug, Serialize)]
pub struct SignalTargetDto {
    pub id: Uuid,
    pub target_index: i16,
    pub target_price: LaravelDecimal,
    pub allocation_pct: LaravelDecimal,
}

#[derive(Clone, Debug, Serialize)]
pub struct SignalDto {
    pub id: Uuid,
    pub exchange_id: i16,
    pub exchange_code: String,
    pub instrument_id: Option<i32>,
    pub symbol: Option<String>,
    pub raw_symbol: String,
    pub channel_source: Option<String>,
    pub side: String,
    pub entry_min: Option<LaravelDecimal>,
    pub entry_max: Option<LaravelDecimal>,
    pub entry_target: LaravelDecimal,
    pub stop_loss: LaravelDecimal,
    pub leverage: i32,
    pub confidence_score: i32,
    pub validation_status: String,
    pub rejection_reason: Option<String>,
    pub live_price_at_parse: Option<LaravelDecimal>,
    pub price_deviation_pct: Option<LaravelDecimal>,
    pub proposed_order_type: String,
    pub trade_id: Option<Uuid>,
    pub targets: Vec<SignalTargetDto>,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug)]
pub struct ParseSignalInput {
    pub raw_message: String,
    pub exchange_account_id: Option<Uuid>,
    pub channel_source: Option<String>,
    pub create_trade: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct ParseSignalFailure {
    pub code: &'static str,
    pub message: String,
    pub detail_field: Option<&'static str>,
    pub signal: Option<SignalDto>,
}

pub type ParseSignalOutcome = Result<SignalDto, ParseSignalFailure>;

pub async fn parse_and_persist_signal(
    user: &User,
    input: ParseSignalInput,
    registry: &ConnectorRegistry,
) -> laravel::Result<ParseSignalOutcome> {
    let channel_source = normalize_channel_source(input.channel_source);

    let (account, exchange) = match resolve_account_and_exchange(user, input.exchange_account_id).await? {
        Ok(pair) => pair,
        Err(failure) => return Ok(Err(failure)),
    };

    let profile = UserTradingProfile::find(user.id).await?;
    let risk_pct_snapshot = resolve_risk_pct_snapshot(profile.as_ref())?;

    let parsed = match signal_parser::parse_signal_fields(&input.raw_message) {
        Ok(parsed) => parsed,
        Err(err) => {
            let reason = err.to_string();
            let signal_dto = persist_rejected_signal(
                user.id,
                &exchange,
                None,
                None,
                &input.raw_message,
                channel_source,
                &reason,
                &[],
            )
            .await?;

            return Ok(Err(ParseSignalFailure {
                code: "SIGNAL_PARSE_FAILED",
                message: reason,
                detail_field: Some("raw_message"),
                signal: Some(signal_dto),
            }));
        }
    };

    if let Err(err) = signal_parser::validate_signal_hierarchy(&parsed) {
        let reason = err.to_string();
        let allocations = resolve_target_allocations(profile.as_ref(), parsed.targets.len());
        let mut parsed_for_persist = parsed.clone();
        if matches!(err, signal_parser::SignalValidationError::InvalidEntryRange { .. }) {
            parsed_for_persist.entry_min = None;
            parsed_for_persist.entry_max = None;
        }

        let signal_dto = persist_rejected_signal(
            user.id,
            &exchange,
            None,
            Some(&parsed_for_persist),
            &input.raw_message,
            channel_source,
            &reason,
            &allocations,
        )
        .await?;

        return Ok(Err(ParseSignalFailure {
            code: "PRICE_HIERARCHY_INVALID",
            message: reason,
            detail_field: Some("raw_message"),
            signal: Some(signal_dto),
        }));
    }

    let allocations = resolve_target_allocations(profile.as_ref(), parsed.targets.len());

    let mut instrument_id = signal_parser::resolve_instrument_id(exchange.id, &parsed.raw_symbol).await?;
    if instrument_id.is_none()
        && exchange.code == "MOCK"
        && let Some(binance) = Exchange::query()
            .filter(Exchange::code.eq("BINANCE_FUTURES"))
            .first()
            .await?
    {
        instrument_id = signal_parser::resolve_instrument_id(binance.id, &parsed.raw_symbol).await?;
    }

    let Some(inst_id) = instrument_id else {
        let reason = format!(
            "Instrument `{}` could not be resolved on exchange `{}`.",
            parsed.raw_symbol, exchange.code
        );
        let signal_dto = persist_rejected_signal(
            user.id,
            &exchange,
            None,
            Some(&parsed),
            &input.raw_message,
            channel_source,
            &reason,
            &allocations,
        )
        .await?;

        return Ok(Err(ParseSignalFailure {
            code: "SIGNAL_PARSE_FAILED",
            message: reason,
            detail_field: Some("raw_message"),
            signal: Some(signal_dto),
        }));
    };

    let instrument = Instrument::find_or_fail(inst_id).await?;
    let is_testnet = account.as_ref().is_some_and(|acc| acc.is_testnet);
    let allow_rest_fallback = account.is_some();
    let (live_price_at_parse, price_deviation_pct, proposed_order_type) = evaluate_live_deviation(
        &exchange.code,
        is_testnet,
        &instrument.ticker,
        &parsed,
        registry,
        allow_rest_fallback,
    )
    .await;

    let raw_symbol = truncate_chars(&parsed.raw_symbol, 32);
    let entry_min_db = parsed
        .entry_min
        .map(execution::to_laravel_decimal)
        .transpose()
        .map_err(map_exec_err)?;
    let entry_max_db = parsed
        .entry_max
        .map(execution::to_laravel_decimal)
        .transpose()
        .map_err(map_exec_err)?;
    let entry_target_db = execution::to_laravel_decimal(parsed.entry_target).map_err(map_exec_err)?;
    let stop_loss_db = execution::to_laravel_decimal(parsed.stop_loss).map_err(map_exec_err)?;

    let should_create_trade = input.create_trade != Some(false) && account.is_some();
    let user_id = user.id;
    let exchange_id = exchange.id;
    let exchange_code = exchange.code.clone();
    let instrument_symbol = instrument.ticker.clone();
    let raw_message = input.raw_message;
    let side = parsed.side.as_str().to_owned();
    let leverage = parsed.leverage;
    let confidence_score = parsed.confidence_score;
    let target_prices = parsed.targets.clone();
    let account_ref = account.clone();

    let (signal, signal_targets, created_trade_id) = db::transaction(async move |_| {
        let signal = Signal::create()
            .user_id(user_id)
            .exchange_id(exchange_id)
            .instrument_id(Some(instrument.id))
            .raw_symbol(raw_symbol)
            .raw_message(raw_message)
            .channel_source(channel_source)
            .side(side.clone())
            .entry_min(entry_min_db)
            .entry_max(entry_max_db)
            .entry_target(entry_target_db.clone())
            .stop_loss(stop_loss_db.clone())
            .leverage(leverage)
            .confidence_score(confidence_score)
            .validation_status("VALID")
            .rejection_reason(None::<String>)
            .live_price_at_parse(live_price_at_parse)
            .price_deviation_pct(price_deviation_pct)
            .proposed_order_type(proposed_order_type.clone())
            .await?;

        let mut persisted_targets = Vec::with_capacity(target_prices.len());
        for (idx, (price, alloc)) in target_prices.iter().zip(allocations.iter()).enumerate() {
            let target_index = i16::try_from(idx + 1).map_err(|_| laravel::Error::msg("too many targets"))?;
            let target_price_db = execution::to_laravel_decimal(*price).map_err(map_exec_err)?;
            let alloc_pct_db = execution::to_laravel_decimal_dp(*alloc, 2).map_err(map_exec_err)?;

            let target = SignalTarget::create()
                .signal_id(signal.id)
                .target_index(target_index)
                .target_price(target_price_db)
                .allocation_pct(alloc_pct_db)
                .await?;
            persisted_targets.push(target);
        }

        let created_trade_id = if should_create_trade && let Some(acc) = account_ref.as_ref() {
            let expires_at = (laravel::now() + DEFAULT_SL_APPROVAL_EXPIRY_SECS.seconds()).timestamp();
            let trade = Trade::create()
                .id(Uuid::new_v4())
                .user_id(user_id)
                .signal_id(signal.id)
                .exchange_account_id(acc.id)
                .instrument_id(instrument.id)
                .side(side)
                .position_mode(acc.position_mode.clone())
                .margin_mode("CROSSED")
                .leverage(leverage)
                .status("PENDING_APPROVAL")
                .planned_entry(entry_target_db)
                .stop_loss(stop_loss_db.clone())
                .current_stop_loss(stop_loss_db)
                .risk_pct_snapshot(risk_pct_snapshot)
                .approval_expires_at(expires_at)
                .await?;

            let target_count = persisted_targets.len();
            for st in &persisted_targets {
                let sl_action = match st.target_index {
                    1 if target_count > 1 => "MOVE_BEP",
                    2 if target_count > 2 => "MOVE_TRAILING",
                    _ => "NONE",
                };

                TradeTarget::create()
                    .id(Uuid::new_v4())
                    .trade_id(trade.id)
                    .target_index(st.target_index)
                    .target_price(st.target_price.clone())
                    .allocation_pct(st.allocation_pct.clone())
                    .sl_action_on_hit(sl_action)
                    .await?;
            }

            Some(trade.id)
        } else {
            None
        };

        risk::record_audit_event(
            user_id,
            account_ref.as_ref().map(|acc| acc.id),
            created_trade_id,
            "SIGNAL_PARSED",
            json!({
                "signal_id": signal.id,
                "exchange_code": exchange_code,
                "symbol": instrument_symbol,
                "proposed_order_type": proposed_order_type,
                "trade_created": created_trade_id.is_some(),
            }),
        )
        .await?;

        Ok::<_, laravel::Error>((signal, persisted_targets, created_trade_id))
    })
    .await?;

    if let Some(trade_id) = created_trade_id {
        crate::services::ws_publisher::publish_trade_update(
            user.id,
            json!({
                "trade_id": trade_id,
                "status": "PENDING_APPROVAL",
                "exchange_id": exchange.id,
                "symbol": &instrument.ticker,
            }),
        );
        if let Err(err) = crate::actions::telegram_bot::notify_trade_pending(trade_id).await {
            tracing::warn!(trade_id = %trade_id, error = %err, "Failed sending Telegram approval notification");
        }
    }

    Ok(Ok(build_signal_dto(
        &signal,
        &exchange.code,
        Some(instrument.ticker),
        created_trade_id,
        &signal_targets,
    )))
}

pub async fn list_for_user(
    user_id: u64,
    validation_status: Option<&str>,
    page: u64,
    limit: u64,
) -> laravel::Result<(Vec<SignalDto>, PaginationMeta)> {
    let normalized_status = validation_status
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_uppercase);

    let paginator = Signal::query()
        .filter(Signal::user_id.eq(user_id))
        .filter(normalized_status.as_deref().map(|s| Signal::validation_status.eq(s)))
        .with((Signal::exchange, Signal::instrument, Signal::targets))
        .order_by(Signal::created_at.desc())
        .order_by(Signal::id.desc())
        .paginate(limit)
        .page(Some(page))
        .await?;

    let pagination = PaginationMeta {
        total: paginator.total(),
        page: paginator.current_page(),
        limit: paginator.per_page(),
        pages: paginator.last_page(),
    };

    let signals = paginator.into_items();
    let signal_ids: Vec<Uuid> = signals.iter().map(|s| s.id).collect();
    let mut trade_by_signal = HashMap::new();
    if !signal_ids.is_empty() {
        let trades = Trade::query().filter(Trade::signal_id.is_in(signal_ids)).get().await?;
        for trade in trades {
            trade_by_signal.insert(trade.signal_id, trade.id);
        }
    }

    let items = signals
        .into_iter()
        .map(|signal| {
            let exchange_code = signal.exchange.code.clone();
            let symbol = signal.instrument.as_ref().map(|inst| inst.ticker.clone());
            let mut targets = signal.targets.to_vec();
            targets.sort_by_key(|t| t.target_index);
            let trade_id = trade_by_signal.get(&signal.id).copied();
            build_signal_dto(&signal, &exchange_code, symbol, trade_id, &targets)
        })
        .collect();

    Ok((items, pagination))
}

pub async fn find_detail_for_user(user: &User, id: Uuid) -> laravel::Result<SignalDto> {
    let signal = Signal::find_or_fail(id).await?;
    user.authorize(SignalPolicy::view, &signal).await?;

    let exchange = Exchange::find_or_fail(signal.exchange_id).await?;
    let symbol = match signal.instrument_id {
        Some(inst_id) => Instrument::find(inst_id).await?.map(|inst| inst.ticker),
        None => None,
    };
    let targets = SignalTarget::query()
        .filter(SignalTarget::signal_id.eq(signal.id))
        .order_by(SignalTarget::target_index.asc())
        .get()
        .await?;
    let trade_id = Trade::query()
        .filter(Trade::signal_id.eq(signal.id))
        .first()
        .await?
        .map(|t| t.id);

    Ok(build_signal_dto(&signal, &exchange.code, symbol, trade_id, &targets))
}

async fn resolve_account_and_exchange(
    user: &User,
    exchange_account_id: Option<Uuid>,
) -> laravel::Result<Result<(Option<ExchangeAccount>, Exchange), ParseSignalFailure>> {
    if let Some(account_id) = exchange_account_id {
        let account = ExchangeAccount::find_or_fail(account_id).await?;
        user.authorize(ExchangeAccountPolicy::view, &account).await?;

        if !account.is_active {
            return Ok(Err(ParseSignalFailure {
                code: "EXCHANGE_ACCOUNT_INACTIVE",
                message: "Selected exchange account is inactive.".to_owned(),
                detail_field: Some("exchange_account_id"),
                signal: None,
            }));
        }

        let exchange = Exchange::find_or_fail(account.exchange_id).await?;
        return Ok(Ok((Some(account), exchange)));
    }

    let account = ExchangeAccount::query()
        .filter(ExchangeAccount::user_id.eq(user.id) & ExchangeAccount::is_active.eq(true))
        .order_by(ExchangeAccount::is_default.desc())
        .order_by(ExchangeAccount::created_at.asc())
        .order_by(ExchangeAccount::id.asc())
        .first()
        .await?;

    if let Some(acc) = account {
        let exchange = Exchange::find_or_fail(acc.exchange_id).await?;
        Ok(Ok((Some(acc), exchange)))
    } else {
        let exchange = Exchange::query()
            .filter(Exchange::code.eq("BINANCE_FUTURES"))
            .first()
            .await?
            .ok_or_else(|| laravel::Error::msg("BINANCE_FUTURES exchange seed missing"))?;
        Ok(Ok((None, exchange)))
    }
}

async fn fetch_cached_mark_price_only(provider: ExchangeProvider, ticker: &str) -> Option<deviation::LiveMarkPrice> {
    if laravel::context::Context::current().is_none() {
        return None;
    }

    let normalized_symbol = ticker.trim().to_ascii_uppercase();
    if normalized_symbol.is_empty() {
        return None;
    }

    let now_ms = deviation::current_epoch_ms();
    let cache_key = deviation::ticker_cache_key(provider, &normalized_symbol);
    match laravel::redis::get(&cache_key).await {
        Ok(Some(raw)) => {
            if let Some(live) = deviation::parse_cached_ticker_if_fresh(&raw, provider, &normalized_symbol, now_ms) {
                return Some(live);
            }
        }
        Ok(None) => {}
        Err(err) => {
            tracing::warn!(key = %cache_key, error = %err, "Failed reading ticker cache from Redis");
        }
    }

    if provider == ExchangeProvider::BinanceFutures {
        let snapshot_key = deviation::binance_ticker_snapshot_key(&normalized_symbol);
        match laravel::redis::get(&snapshot_key).await {
            Ok(Some(raw)) => {
                if let Some(live) = deviation::parse_binance_snapshot_if_fresh(&raw, &normalized_symbol, now_ms) {
                    return Some(live);
                }
            }
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(key = %snapshot_key, error = %err, "Failed reading Binance ticker snapshot from Redis");
            }
        }
    }

    None
}

async fn evaluate_live_deviation(
    exchange_code: &str,
    is_testnet: bool,
    ticker: &str,
    parsed: &ParsedSignal,
    registry: &ConnectorRegistry,
    allow_rest_fallback: bool,
) -> (Option<LaravelDecimal>, Option<LaravelDecimal>, String) {
    let provider = match ExchangeProvider::from_str(exchange_code) {
        Ok(p) => p,
        Err(err) => {
            tracing::warn!(exchange_code = %exchange_code, error = %err, "Unsupported exchange provider for deviation check");
            return (None, None, "LIMIT".to_owned());
        }
    };

    let live = if allow_rest_fallback {
        let connector = match registry.build_public(provider, is_testnet) {
            Ok(c) => c,
            Err(err) => {
                tracing::warn!(provider = %provider, error = %err, "Failed building public connector for deviation check");
                return (None, None, "LIMIT".to_owned());
            }
        };

        match deviation::fetch_live_mark_price(provider, ticker, connector.as_ref()).await {
            Ok(live) => live,
            Err(err) => {
                match err {
                    deviation::DeviationError::Exchange(ExchangeError::SymbolNotFound(_)) => {
                        tracing::warn!(symbol = %ticker, provider = %provider, "Mark price symbol not found during parse");
                    }
                    _ => {
                        tracing::warn!(symbol = %ticker, provider = %provider, error = %err, "Live mark price lookup failed during parse");
                    }
                }
                return (None, None, "LIMIT".to_owned());
            }
        }
    } else {
        match fetch_cached_mark_price_only(provider, ticker).await {
            Some(live) => live,
            None => return (None, None, "LIMIT".to_owned()),
        }
    };

    match deviation::evaluate_deviation(
        parsed.side,
        parsed.entry_target,
        parsed.entry_min,
        parsed.entry_max,
        live.mark_price,
    ) {
        Ok(eval) => {
            let live_db = execution::to_laravel_decimal(eval.live_price).ok();
            let clamped_dev = eval.adverse_deviation_pct.clamp(MIN_DEVIATION_PCT, MAX_DEVIATION_PCT);
            let dev_db = execution::to_laravel_decimal_dp(clamped_dev, 4).ok();
            (live_db, dev_db, eval.recommended_order_type.as_str().to_owned())
        }
        Err(err) => {
            tracing::warn!(symbol = %ticker, error = %err, "Deviation evaluation failed");
            (None, None, "LIMIT".to_owned())
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn persist_rejected_signal(
    user_id: u64,
    exchange: &Exchange,
    instrument_id: Option<i32>,
    parsed: Option<&ParsedSignal>,
    raw_message: &str,
    channel_source: Option<String>,
    reason: &str,
    allocations: &[Decimal],
) -> laravel::Result<SignalDto> {
    let fallback_dec = FALLBACK_DECIMAL_STR
        .parse::<LaravelDecimal>()
        .map_err(|e| laravel::Error::msg(format!("invalid fallback decimal: {e}")))?;

    let (raw_symbol, side, entry_min, entry_max, entry_target, stop_loss, leverage, confidence_score, targets) =
        if let Some(p) = parsed {
            let entry_min = p
                .entry_min
                .map(execution::to_laravel_decimal)
                .transpose()
                .map_err(map_exec_err)?;
            let entry_max = p
                .entry_max
                .map(execution::to_laravel_decimal)
                .transpose()
                .map_err(map_exec_err)?;
            let entry_target = execution::to_laravel_decimal(p.entry_target).map_err(map_exec_err)?;
            let stop_loss = execution::to_laravel_decimal(p.stop_loss).map_err(map_exec_err)?;
            (
                truncate_chars(&p.raw_symbol, 32),
                p.side.as_str().to_owned(),
                entry_min,
                entry_max,
                entry_target,
                stop_loss,
                p.leverage,
                p.confidence_score,
                p.targets.clone(),
            )
        } else {
            (
                "UNKNOWN".to_owned(),
                "LONG".to_owned(),
                None,
                None,
                fallback_dec.clone(),
                fallback_dec,
                10,
                0,
                Vec::new(),
            )
        };

    let raw_message = raw_message.to_owned();
    let reason = reason.to_owned();
    let exchange_id = exchange.id;
    let allocations = allocations.to_vec();

    let (signal, signal_targets) = db::transaction(async move |_| {
        let signal = Signal::create()
            .user_id(user_id)
            .exchange_id(exchange_id)
            .instrument_id(instrument_id)
            .raw_symbol(raw_symbol)
            .raw_message(raw_message)
            .channel_source(channel_source)
            .side(side)
            .entry_min(entry_min)
            .entry_max(entry_max)
            .entry_target(entry_target)
            .stop_loss(stop_loss)
            .leverage(leverage)
            .confidence_score(confidence_score)
            .validation_status("REJECTED")
            .rejection_reason(Some(reason))
            .live_price_at_parse(None::<LaravelDecimal>)
            .price_deviation_pct(None::<LaravelDecimal>)
            .proposed_order_type("LIMIT")
            .await?;

        let mut persisted_targets = Vec::with_capacity(targets.len());
        for (idx, (price, alloc)) in targets.iter().zip(allocations.iter()).enumerate() {
            let target_index = i16::try_from(idx + 1).map_err(|_| laravel::Error::msg("too many targets"))?;
            let target_price_db = execution::to_laravel_decimal(*price).map_err(map_exec_err)?;
            let alloc_pct_db = execution::to_laravel_decimal_dp(*alloc, 2).map_err(map_exec_err)?;

            let target = SignalTarget::create()
                .signal_id(signal.id)
                .target_index(target_index)
                .target_price(target_price_db)
                .allocation_pct(alloc_pct_db)
                .await?;
            persisted_targets.push(target);
        }

        Ok::<_, laravel::Error>((signal, persisted_targets))
    })
    .await?;

    Ok(build_signal_dto(&signal, &exchange.code, None, None, &signal_targets))
}

fn build_signal_dto(
    signal: &Signal,
    exchange_code: &str,
    symbol: Option<String>,
    trade_id: Option<Uuid>,
    targets: &[SignalTarget],
) -> SignalDto {
    let target_dtos = targets
        .iter()
        .map(|t| SignalTargetDto {
            id: t.id,
            target_index: t.target_index,
            target_price: t.target_price.clone(),
            allocation_pct: t.allocation_pct.clone(),
        })
        .collect();

    SignalDto {
        id: signal.id,
        exchange_id: signal.exchange_id,
        exchange_code: exchange_code.to_owned(),
        instrument_id: signal.instrument_id,
        symbol,
        raw_symbol: signal.raw_symbol.clone(),
        channel_source: signal.channel_source.clone(),
        side: signal.side.clone(),
        entry_min: signal.entry_min.clone(),
        entry_max: signal.entry_max.clone(),
        entry_target: signal.entry_target.clone(),
        stop_loss: signal.stop_loss.clone(),
        leverage: signal.leverage,
        confidence_score: signal.confidence_score,
        validation_status: signal.validation_status.clone(),
        rejection_reason: signal.rejection_reason.clone(),
        live_price_at_parse: signal.live_price_at_parse.clone(),
        price_deviation_pct: signal.price_deviation_pct.clone(),
        proposed_order_type: signal.proposed_order_type.clone(),
        trade_id,
        targets: target_dtos,
        created_at: signal.created_at,
    }
}

fn resolve_risk_pct_snapshot(profile: Option<&UserTradingProfile>) -> laravel::Result<LaravelDecimal> {
    if let Some(p) = profile {
        return Ok(p.risk_per_trade_pct.clone());
    }
    DEFAULT_RISK_PCT
        .parse::<LaravelDecimal>()
        .map_err(|e| laravel::Error::msg(format!("invalid default risk_pct: {e}")))
}

fn resolve_target_allocations(profile: Option<&UserTradingProfile>, target_count: usize) -> Vec<Decimal> {
    if target_count == 0 {
        return Vec::new();
    }

    let profile_allocs = profile.and_then(|p| parse_tp_allocations(&p.default_tp_allocations));
    let default_allocs = vec![Decimal::new(5000, 2), Decimal::new(3000, 2), Decimal::new(2000, 2)];

    let candidate = profile_allocs.unwrap_or(default_allocs);
    if candidate.len() == target_count
        && candidate.iter().all(|v| *v > Decimal::ZERO)
        && candidate.iter().copied().sum::<Decimal>() == Decimal::ONE_HUNDRED
    {
        return candidate;
    }

    distribute_evenly(target_count)
}

fn parse_tp_allocations(value: &serde_json::Value) -> Option<Vec<Decimal>> {
    let arr = value.as_array()?;
    let mut parsed = Vec::with_capacity(arr.len());
    for item in arr {
        let dec = match item {
            serde_json::Value::Number(n) => Decimal::from_str(&n.to_string()).ok()?,
            serde_json::Value::String(s) => Decimal::from_str(s.trim()).ok()?,
            _ => return None,
        };
        parsed.push(dec.round_dp(2));
    }
    Some(parsed)
}

fn distribute_evenly(target_count: usize) -> Vec<Decimal> {
    if target_count == 0 {
        return Vec::new();
    }
    if target_count == 1 {
        return vec![Decimal::ONE_HUNDRED];
    }

    let count_dec = Decimal::from(target_count);
    let base = (Decimal::ONE_HUNDRED / count_dec).round_dp_with_strategy(2, RoundingStrategy::ToZero);
    let mut result = vec![base; target_count - 1];
    let remainder = Decimal::ONE_HUNDRED - (base * Decimal::from(target_count - 1));
    result.push(remainder);
    result
}

fn normalize_channel_source(source: Option<String>) -> Option<String> {
    source
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(&s, 128))
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn map_exec_err(err: execution::ExecutionError) -> laravel::Error {
    laravel::Error::msg(err.to_string())
}
