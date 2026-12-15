use std::str::FromStr;

use laravel::redis;
use laravel::time::ToSpan;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::exchange::errors::ExchangeError;
use crate::exchange::traits::ExchangeConnector;
use crate::exchange::types::{ExchangeProvider, LeverageBracket, SymbolRules};
use crate::models::{Exchange, Instrument};
use crate::services::redis_ns;

pub const SYMBOL_RULES_CACHE_TTL_SECS: i64 = 21_600;

#[derive(Debug, Error)]
pub enum PositionSizerError {
    #[error("symbol filter violation on `{field}`: {message}")]
    FilterViolation { field: String, message: String },

    #[error("insufficient margin: required {required_margin}, available {available_balance}")]
    InsufficientMargin {
        required_margin: Decimal,
        available_balance: Decimal,
    },

    #[error("calculated lot size is zero (raw_qty={raw_qty}, step_size={step_size})")]
    ZeroLotSize { raw_qty: Decimal, step_size: Decimal },

    #[error("invalid position sizer input: {0}")]
    InvalidInput(String),

    #[error(transparent)]
    Exchange(#[from] ExchangeError),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionSizeInput {
    #[serde(with = "rust_decimal::serde::str")]
    pub total_margin_balance: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub available_balance: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub risk_pct: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub entry_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub stop_loss: Decimal,
    pub requested_leverage: u32,
    pub rules: SymbolRules,
    pub tp_allocations: Vec<Decimal>,
    #[serde(default, with = "rust_decimal::serde::str_option")]
    pub risk_basis_override: Option<Decimal>,
}

/// Rounds a daily equity snapshot UP to the nearest multiple of `step`.
pub fn step_risk_basis(snapshot_equity: Decimal, step: Decimal) -> Result<Decimal, PositionSizerError> {
    if snapshot_equity <= Decimal::ZERO || step <= Decimal::ZERO {
        return Err(PositionSizerError::InvalidInput(format!(
            "step sizing requires positive snapshot_equity and step, got {snapshot_equity} / {step}"
        )));
    }
    let rem = snapshot_equity.checked_rem(step).ok_or_else(|| {
        PositionSizerError::InvalidInput(format!(
            "step sizing remainder overflow for {snapshot_equity} / {step}"
        ))
    })?;
    if rem.is_zero() {
        return Ok(snapshot_equity);
    }
    snapshot_equity
        .checked_sub(rem)
        .and_then(|v| v.checked_add(step))
        .ok_or_else(|| {
            PositionSizerError::InvalidInput(format!(
                "step sizing arithmetic overflow for {snapshot_equity} / {step}"
            ))
        })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionSizeResult {
    #[serde(with = "rust_decimal::serde::str")]
    pub risk_amount_usdt: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub stop_distance: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub raw_qty: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub lot_size: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub notional: Decimal,
    pub requested_leverage: u32,
    pub effective_leverage: u32,
    pub max_bracket_leverage: u32,
    #[serde(with = "rust_decimal::serde::str")]
    pub required_margin: Decimal,
    pub target_qtys: Vec<Decimal>,
    pub rules: SymbolRules,
}

pub fn symbol_rules_cache_key(provider: ExchangeProvider, symbol: &str) -> String {
    redis_ns::key(&format!(
        "symbol:rules:{}:{}",
        provider.as_str(),
        symbol.trim().to_ascii_uppercase()
    ))
}

pub fn floor_to_step(qty: Decimal, step_size: Decimal) -> Result<Decimal, PositionSizerError> {
    if step_size <= Decimal::ZERO {
        return Err(PositionSizerError::InvalidInput(format!(
            "step_size must be positive, got {step_size}"
        )));
    }
    if qty < Decimal::ZERO {
        return Err(PositionSizerError::InvalidInput(format!(
            "qty must be non-negative, got {qty}"
        )));
    }
    if qty == Decimal::ZERO {
        return Ok(Decimal::ZERO);
    }

    let steps = (qty / step_size).floor();
    Ok((steps * step_size).normalize())
}

pub fn apply_instrument_overrides(
    mut rules: SymbolRules,
    instrument: &Instrument,
) -> Result<SymbolRules, PositionSizerError> {
    if let Some(ref tick) = instrument.tick_size {
        let tick = convert_laravel_decimal("tick_size", tick)?;
        if tick <= Decimal::ZERO {
            return Err(PositionSizerError::InvalidInput(format!(
                "instrument tick_size must be positive, got {tick}"
            )));
        }
        rules.tick_size = tick;
        rules.price_precision = tick.normalize().scale();
    }

    if let Some(ref step) = instrument.step_size {
        let step = convert_laravel_decimal("step_size", step)?;
        if step <= Decimal::ZERO {
            return Err(PositionSizerError::InvalidInput(format!(
                "instrument step_size must be positive, got {step}"
            )));
        }
        rules.step_size = step;
        rules.quantity_precision = step.normalize().scale();
    }

    if let Some(ref min_qty) = instrument.min_qty {
        let min_qty = convert_laravel_decimal("min_qty", min_qty)?;
        if min_qty < Decimal::ZERO {
            return Err(PositionSizerError::InvalidInput(format!(
                "instrument min_qty must be non-negative, got {min_qty}"
            )));
        }
        rules.min_qty = min_qty;
    }

    if let Some(ref max_qty) = instrument.max_qty {
        let max_qty = convert_laravel_decimal("max_qty", max_qty)?;
        if max_qty < Decimal::ZERO {
            return Err(PositionSizerError::InvalidInput(format!(
                "instrument max_qty must be non-negative, got {max_qty}"
            )));
        }
        rules.max_qty = max_qty;
    }

    if let Some(ref min_notional) = instrument.min_notional {
        let min_notional = convert_laravel_decimal("min_notional", min_notional)?;
        if min_notional < Decimal::ZERO {
            return Err(PositionSizerError::InvalidInput(format!(
                "instrument min_notional must be non-negative, got {min_notional}"
            )));
        }
        rules.min_notional = min_notional;
    }

    if instrument.max_leverage > 0 {
        let inst_max = u32::try_from(instrument.max_leverage).unwrap_or(0);
        if inst_max > 0 {
            rules.max_leverage = if rules.max_leverage == 0 {
                inst_max
            } else {
                rules.max_leverage.min(inst_max)
            };
        }
    }

    Ok(rules)
}

pub async fn fetch_symbol_rules_cached(
    provider: ExchangeProvider,
    symbol: &str,
    connector: &dyn ExchangeConnector,
    instrument_override: Option<&Instrument>,
) -> Result<SymbolRules, PositionSizerError> {
    let normalized_symbol = symbol.trim().to_ascii_uppercase();
    if normalized_symbol.is_empty() {
        return Err(PositionSizerError::InvalidInput("symbol must not be empty".to_owned()));
    }

    let cache_key = symbol_rules_cache_key(provider, &normalized_symbol);
    let has_context = laravel::context::Context::current().is_some();

    if has_context {
        match redis::get(&cache_key).await {
            Ok(Some(raw)) => match serde_json::from_str::<SymbolRules>(&raw) {
                Ok(cached_rules) => {
                    return if let Some(inst) = instrument_override {
                        apply_instrument_overrides(cached_rules, inst)
                    } else {
                        Ok(cached_rules)
                    };
                }
                Err(err) => {
                    tracing::warn!(key = %cache_key, error = %err, "Failed deserializing cached SymbolRules");
                }
            },
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(key = %cache_key, error = %err, "Failed reading SymbolRules cache from Redis");
            }
        }
    }

    let mut rules = connector.get_symbol_rules(&normalized_symbol).await?;
    if rules.leverage_brackets.is_empty() {
        match connector.get_leverage_brackets(&normalized_symbol).await {
            Ok(brackets) if !brackets.is_empty() => {
                rules.leverage_brackets = brackets;
            }
            Ok(_) | Err(ExchangeError::AuthenticationFailed) => {}
            Err(err) => {
                tracing::warn!(symbol = %normalized_symbol, error = %err, "Failed fetching leverage brackets");
            }
        }
    }

    if instrument_override.is_none() && has_context {
        match load_instrument_override(provider, &normalized_symbol).await {
            Ok(Some(inst)) => {
                rules = apply_instrument_overrides(rules, &inst)?;
            }
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(
                    provider = provider.as_str(),
                    symbol = %normalized_symbol,
                    error = %err,
                    "Failed loading Instrument override from database"
                );
            }
        }
    }

    if has_context {
        match serde_json::to_string(&rules) {
            Ok(payload) => {
                if let Err(err) = redis::set_ex(&cache_key, &payload, SYMBOL_RULES_CACHE_TTL_SECS.seconds()).await {
                    tracing::warn!(key = %cache_key, error = %err, "Failed caching SymbolRules to Redis");
                }
            }
            Err(err) => {
                tracing::warn!(key = %cache_key, error = %err, "Failed serializing SymbolRules");
            }
        }
    }

    if let Some(inst) = instrument_override {
        rules = apply_instrument_overrides(rules, inst)?;
    }

    Ok(rules)
}

pub fn lookup_max_bracket_leverage(brackets: &[LeverageBracket], notional: Decimal, fallback_max_leverage: u32) -> u32 {
    if brackets.is_empty() {
        return fallback_max_leverage;
    }

    let matched = brackets
        .iter()
        .filter(|b| notional >= b.notional_floor && (b.notional_cap <= Decimal::ZERO || notional <= b.notional_cap))
        .min_by_key(|b| b.bracket)
        .or_else(|| brackets.iter().max_by_key(|b| b.notional_cap));

    let bracket_lev = matched.map(|b| b.initial_leverage).unwrap_or(fallback_max_leverage);
    if fallback_max_leverage > 0 {
        bracket_lev.min(fallback_max_leverage)
    } else {
        bracket_lev
    }
}

pub fn calculate_position_size(input: &PositionSizeInput) -> Result<PositionSizeResult, PositionSizerError> {
    if input.total_margin_balance <= Decimal::ZERO {
        return Err(PositionSizerError::InvalidInput(format!(
            "total_margin_balance must be positive, got {}",
            input.total_margin_balance
        )));
    }
    if input.available_balance < Decimal::ZERO {
        return Err(PositionSizerError::InvalidInput(format!(
            "available_balance must be non-negative, got {}",
            input.available_balance
        )));
    }
    if input.risk_pct <= Decimal::ZERO || input.risk_pct > Decimal::ONE_HUNDRED {
        return Err(PositionSizerError::InvalidInput(format!(
            "risk_pct must be in (0, 100], got {}",
            input.risk_pct
        )));
    }
    if input.entry_price <= Decimal::ZERO {
        return Err(PositionSizerError::InvalidInput(format!(
            "entry_price must be positive, got {}",
            input.entry_price
        )));
    }
    if input.stop_loss <= Decimal::ZERO {
        return Err(PositionSizerError::InvalidInput(format!(
            "stop_loss must be positive, got {}",
            input.stop_loss
        )));
    }
    if input.entry_price == input.stop_loss {
        return Err(PositionSizerError::InvalidInput(
            "entry_price and stop_loss must differ".to_owned(),
        ));
    }
    if input.requested_leverage == 0 {
        return Err(PositionSizerError::InvalidInput(
            "requested_leverage must be >= 1".to_owned(),
        ));
    }
    if input.rules.step_size <= Decimal::ZERO {
        return Err(PositionSizerError::InvalidInput(format!(
            "rules.step_size must be positive, got {}",
            input.rules.step_size
        )));
    }
    if input.tp_allocations.is_empty() {
        return Err(PositionSizerError::InvalidInput(
            "tp_allocations must not be empty".to_owned(),
        ));
    }

    let mut alloc_sum = Decimal::ZERO;
    for alloc in &input.tp_allocations {
        if *alloc <= Decimal::ZERO {
            return Err(PositionSizerError::InvalidInput(format!(
                "each tp_allocation must be positive, got {alloc}"
            )));
        }
        alloc_sum += *alloc;
    }
    if alloc_sum != Decimal::ONE_HUNDRED {
        return Err(PositionSizerError::InvalidInput(format!(
            "tp_allocations must sum to 100, got {alloc_sum}"
        )));
    }

    if let Some(basis) = input.risk_basis_override
        && basis <= Decimal::ZERO
    {
        return Err(PositionSizerError::InvalidInput(format!(
            "risk_basis_override must be positive, got {basis}"
        )));
    }

    let risk_basis = input.risk_basis_override.unwrap_or(input.total_margin_balance);
    let risk_amount_usdt = risk_basis * input.risk_pct / Decimal::ONE_HUNDRED;
    let stop_distance = (input.entry_price - input.stop_loss).abs();
    let raw_qty = risk_amount_usdt / stop_distance;

    let lot_size = floor_to_step(raw_qty, input.rules.step_size)?;
    if lot_size <= Decimal::ZERO {
        return Err(PositionSizerError::ZeroLotSize {
            raw_qty,
            step_size: input.rules.step_size,
        });
    }

    if lot_size < input.rules.min_qty {
        return Err(PositionSizerError::FilterViolation {
            field: "min_qty".to_owned(),
            message: format!("lot_size {lot_size} is below min_qty {}", input.rules.min_qty),
        });
    }
    if input.rules.max_qty > Decimal::ZERO && lot_size > input.rules.max_qty {
        return Err(PositionSizerError::FilterViolation {
            field: "max_qty".to_owned(),
            message: format!("lot_size {lot_size} exceeds max_qty {}", input.rules.max_qty),
        });
    }

    let notional = lot_size * input.entry_price;
    if input.rules.min_notional > Decimal::ZERO && notional < input.rules.min_notional {
        return Err(PositionSizerError::FilterViolation {
            field: "min_notional".to_owned(),
            message: format!("notional {notional} is below min_notional {}", input.rules.min_notional),
        });
    }

    let max_bracket_leverage =
        lookup_max_bracket_leverage(&input.rules.leverage_brackets, notional, input.rules.max_leverage);
    if max_bracket_leverage == 0 {
        return Err(PositionSizerError::InvalidInput(
            "max_bracket_leverage resolved to 0".to_owned(),
        ));
    }

    let effective_leverage = input.requested_leverage.min(max_bracket_leverage);
    let required_margin = notional / Decimal::from(effective_leverage);

    if required_margin > input.available_balance {
        return Err(PositionSizerError::InsufficientMargin {
            required_margin,
            available_balance: input.available_balance,
        });
    }

    let mut target_qtys = Vec::with_capacity(input.tp_allocations.len());
    let mut allocated = Decimal::ZERO;
    for (idx, pct) in input.tp_allocations.iter().enumerate() {
        if idx + 1 == input.tp_allocations.len() {
            target_qtys.push((lot_size - allocated).normalize());
        } else {
            let raw_target = lot_size * *pct / Decimal::ONE_HUNDRED;
            let floored = floor_to_step(raw_target, input.rules.step_size)?;
            allocated += floored;
            target_qtys.push(floored);
        }
    }

    Ok(PositionSizeResult {
        risk_amount_usdt,
        stop_distance,
        raw_qty,
        lot_size,
        notional,
        requested_leverage: input.requested_leverage,
        effective_leverage,
        max_bracket_leverage,
        required_margin,
        target_qtys,
        rules: input.rules.clone(),
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn compute_position_size(
    provider: ExchangeProvider,
    symbol: &str,
    connector: &dyn ExchangeConnector,
    entry_price: Decimal,
    stop_loss: Decimal,
    risk_pct: Decimal,
    requested_leverage: u32,
    tp_allocations: Vec<Decimal>,
    instrument_override: Option<&Instrument>,
    risk_basis_override: Option<Decimal>,
) -> Result<PositionSizeResult, PositionSizerError> {
    let snapshot = connector.get_account_snapshot().await?;
    let rules = fetch_symbol_rules_cached(provider, symbol, connector, instrument_override).await?;

    calculate_position_size(&PositionSizeInput {
        total_margin_balance: snapshot.total_margin_balance,
        available_balance: snapshot.available_balance,
        risk_pct,
        entry_price,
        stop_loss,
        requested_leverage,
        rules,
        tp_allocations,
        risk_basis_override,
    })
}

fn convert_laravel_decimal(field: &str, val: &laravel::numeric::Decimal) -> Result<Decimal, PositionSizerError> {
    Decimal::from_str(&val.to_string())
        .map_err(|err| PositionSizerError::InvalidInput(format!("failed converting {field} decimal `{val}`: {err}")))
}

async fn load_instrument_override(
    provider: ExchangeProvider,
    normalized_symbol: &str,
) -> laravel::Result<Option<Instrument>> {
    let Some(exchange) = Exchange::query()
        .filter(Exchange::code.eq(provider.as_str()))
        .first()
        .await?
    else {
        return Ok(None);
    };

    Instrument::query()
        .filter(
            Instrument::exchange_id.eq(exchange.id)
                & Instrument::ticker.eq(normalized_symbol)
                & Instrument::is_active.eq(true),
        )
        .first()
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exchange::connectors::mock::MockConnector;
    use laravel::time::Timestamp;

    fn dec(val: i64, scale: u32) -> Decimal {
        Decimal::new(val, scale)
    }

    fn sample_rules() -> SymbolRules {
        SymbolRules {
            symbol: "BTCUSDT".to_owned(),
            base_asset: "BTC".to_owned(),
            quote_asset: "USDT".to_owned(),
            margin_asset: "USDT".to_owned(),
            status: "TRADING".to_owned(),
            contract_type: "PERPETUAL".to_owned(),
            tick_size: dec(1, 1),
            step_size: dec(1, 3), // 0.001
            min_qty: dec(1, 3),
            max_qty: dec(100, 0),
            min_notional: dec(5, 0),
            price_precision: 1,
            quantity_precision: 3,
            trigger_protect: None,
            max_leverage: 125,
            leverage_brackets: vec![
                LeverageBracket {
                    bracket: 1,
                    initial_leverage: 125,
                    notional_cap: dec(50_000, 0),
                    notional_floor: Decimal::ZERO,
                    maint_margin_ratio: dec(4, 3),
                    cum: Decimal::ZERO,
                },
                LeverageBracket {
                    bracket: 2,
                    initial_leverage: 50,
                    notional_cap: dec(250_000, 0),
                    notional_floor: dec(50_000, 0),
                    maint_margin_ratio: dec(5, 3),
                    cum: dec(50, 0),
                },
                LeverageBracket {
                    bracket: 3,
                    initial_leverage: 20,
                    notional_cap: dec(1_000_000, 0),
                    notional_floor: dec(250_000, 0),
                    maint_margin_ratio: dec(1, 2),
                    cum: dec(1_300, 0),
                },
            ],
        }
    }

    fn sample_instrument() -> Instrument {
        let now = Timestamp::now();
        Instrument {
            id: 1,
            exchange_id: 1,
            ticker: "BTCUSDT".to_owned(),
            name: "BTC Perpetual".to_owned(),
            asset_type: "CRYPTO".to_owned(),
            market_type: "futures".to_owned(),
            contract_type: "PERPETUAL".to_owned(),
            base_currency: "BTC".to_owned(),
            quote_currency: "USDT".to_owned(),
            price_scale: 2,
            volume_scale: 3,
            is_active: true,
            is_streaming: true,
            tick_size: Some(laravel::numeric::Decimal::from_str("0.01").unwrap()),
            step_size: Some(laravel::numeric::Decimal::from_str("0.005").unwrap()),
            min_qty: Some(laravel::numeric::Decimal::from_str("0.010").unwrap()),
            max_qty: Some(laravel::numeric::Decimal::from_str("50").unwrap()),
            min_notional: Some(laravel::numeric::Decimal::from_str("20").unwrap()),
            max_leverage: 25,
            onboard_date: None,
            created_at: now,
            updated_at: now,
            exchange: Default::default(),
            chart_layouts: Default::default(),
            __connection: Default::default(),
        }
    }

    #[test]
    fn floor_to_step_precision_and_zero_lot_size() {
        assert_eq!(floor_to_step(dec(12349, 4), dec(1, 3)).unwrap(), dec(1234, 3));
        assert_eq!(floor_to_step(Decimal::ZERO, dec(1, 3)).unwrap(), Decimal::ZERO);
        assert_eq!(floor_to_step(dec(9, 4), dec(1, 3)).unwrap(), Decimal::ZERO);

        // ZeroLotSize error in calculate_position_size when raw_qty < step_size
        let err = calculate_position_size(&PositionSizeInput {
            total_margin_balance: dec(100, 0),
            available_balance: dec(100, 0),
            risk_pct: dec(1, 0), // $1 risk
            entry_price: dec(50_000, 0),
            stop_loss: dec(48_000, 0), // $2000 stop -> raw_qty = 0.0005 < step 0.001
            requested_leverage: 10,
            rules: sample_rules(),
            tp_allocations: vec![dec(100, 0)],
            risk_basis_override: None,
        })
        .unwrap_err();
        assert!(matches!(err, PositionSizerError::ZeroLotSize { .. }));
    }

    #[test]
    fn tp_allocation_50_30_20_remainder_to_tp3() {
        // total=10000, risk=2% ($200), entry=1000, sl=990 (stop=10) -> raw_qty=20, lot=20.000
        // Use step_size = 0.3 so 50%, 30%, 20% don't divide evenly and remainder goes to TP3
        let mut rules = sample_rules();
        rules.step_size = dec(3, 1); // 0.3
        rules.min_qty = dec(3, 1);
        // 20 / 0.3 = 66.666 -> lot_size = 66 * 0.3 = 19.8
        let res = calculate_position_size(&PositionSizeInput {
            total_margin_balance: dec(10_000, 0),
            available_balance: dec(10_000, 0),
            risk_pct: dec(2, 0),
            entry_price: dec(1_000, 0),
            stop_loss: dec(990, 0),
            requested_leverage: 10,
            rules,
            tp_allocations: vec![dec(50, 0), dec(30, 0), dec(20, 0)],
            risk_basis_override: None,
        })
        .unwrap();

        assert_eq!(res.lot_size, dec(198, 1));
        assert_eq!(res.target_qtys.len(), 3);
        let sum: Decimal = res.target_qtys.iter().copied().sum();
        assert_eq!(sum, res.lot_size);
        for qty in &res.target_qtys {
            assert_eq!(*qty % dec(3, 1), Decimal::ZERO);
        }
        // 50% of 19.8 = 9.9 -> 9.9
        // 30% of 19.8 = 5.94 -> floored to 0.3 = 5.7
        // TP3 gets exact remainder: 19.8 - 9.9 - 5.7 = 4.2
        assert_eq!(res.target_qtys, vec![dec(99, 1), dec(57, 1), dec(42, 1)]);
    }

    #[test]
    fn leverage_bracket_clamping_across_boundaries() {
        let rules = sample_rules();
        assert_eq!(
            lookup_max_bracket_leverage(&rules.leverage_brackets, dec(50_000, 0), 125),
            125
        );
        assert_eq!(
            lookup_max_bracket_leverage(&rules.leverage_brackets, dec(50_001, 0), 125),
            50
        );
        assert_eq!(
            lookup_max_bracket_leverage(&rules.leverage_brackets, dec(250_001, 0), 125),
            20
        );
        assert_eq!(
            lookup_max_bracket_leverage(&rules.leverage_brackets, dec(2_000_000, 0), 125),
            20
        );

        // End-to-end calculate_position_size clamps effective_leverage to Bracket 2 (50x)
        // total=100,000, risk=2% ($2,000), entry=1000, sl=990 (stop=10) -> lot=200, notional=200,000 (>50k -> 50x)
        let mut high_max_qty_rules = rules;
        high_max_qty_rules.max_qty = dec(1_000, 0);
        let sized = calculate_position_size(&PositionSizeInput {
            total_margin_balance: dec(100_000, 0),
            available_balance: dec(10_000, 0),
            risk_pct: dec(2, 0),
            entry_price: dec(1_000, 0),
            stop_loss: dec(990, 0),
            requested_leverage: 100,
            rules: high_max_qty_rules,
            tp_allocations: vec![dec(50, 0), dec(30, 0), dec(20, 0)],
            risk_basis_override: None,
        })
        .unwrap();
        assert_eq!(sized.notional, dec(200_000, 0));
        assert_eq!(sized.max_bracket_leverage, 50);
        assert_eq!(sized.effective_leverage, 50);
        assert_eq!(sized.required_margin, dec(4_000, 0));
    }

    #[test]
    fn filter_violations_and_insufficient_margin() {
        // min_qty violation
        let mut min_qty_rules = sample_rules();
        min_qty_rules.min_qty = dec(1, 0);
        let err = calculate_position_size(&PositionSizeInput {
            total_margin_balance: dec(10_000, 0),
            available_balance: dec(10_000, 0),
            risk_pct: dec(1, 0), // $100 risk
            entry_price: dec(1_000, 0),
            stop_loss: dec(800, 0), // stop=200 -> lot=0.5 < min_qty 1.0
            requested_leverage: 10,
            rules: min_qty_rules,
            tp_allocations: vec![dec(100, 0)],
            risk_basis_override: None,
        })
        .unwrap_err();
        assert!(matches!(err, PositionSizerError::FilterViolation { ref field, .. } if field == "min_qty"));

        // max_qty violation
        let mut max_qty_rules = sample_rules();
        max_qty_rules.max_qty = dec(1, 0);
        let err = calculate_position_size(&PositionSizeInput {
            total_margin_balance: dec(10_000, 0),
            available_balance: dec(10_000, 0),
            risk_pct: dec(10, 0), // $1000 risk
            entry_price: dec(1_000, 0),
            stop_loss: dec(900, 0), // stop=100 -> lot=10 > max_qty 1.0
            requested_leverage: 10,
            rules: max_qty_rules,
            tp_allocations: vec![dec(100, 0)],
            risk_basis_override: None,
        })
        .unwrap_err();
        assert!(matches!(err, PositionSizerError::FilterViolation { ref field, .. } if field == "max_qty"));

        // min_notional violation
        let mut min_notional_rules = sample_rules();
        min_notional_rules.min_notional = dec(500, 0);
        let err = calculate_position_size(&PositionSizeInput {
            total_margin_balance: dec(10_000, 0),
            available_balance: dec(10_000, 0),
            risk_pct: dec(1, 0), // $100 risk
            entry_price: dec(100, 0),
            stop_loss: dec(50, 0), // stop=50 -> lot=2 -> notional=200 < 500
            requested_leverage: 10,
            rules: min_notional_rules,
            tp_allocations: vec![dec(100, 0)],
            risk_basis_override: None,
        })
        .unwrap_err();
        assert!(matches!(
            err,
            PositionSizerError::FilterViolation { ref field, .. } if field == "min_notional"
        ));

        // InsufficientMargin
        let err = calculate_position_size(&PositionSizeInput {
            total_margin_balance: dec(10_000, 0),
            available_balance: dec(100, 0), // only $100 available
            risk_pct: dec(1, 0),            // $100 risk
            entry_price: dec(50_000, 0),
            stop_loss: dec(49_900, 0), // stop=100 -> lot=1.0 -> notional=50,000, lev=10 -> margin=5000 > 100
            requested_leverage: 10,
            rules: sample_rules(),
            tp_allocations: vec![dec(100, 0)],
            risk_basis_override: None,
        })
        .unwrap_err();
        assert!(matches!(err, PositionSizerError::InsufficientMargin { .. }));
    }

    #[test]
    fn apply_instrument_overrides_updates_filters_precision_and_clamps_leverage() {
        let rules = sample_rules();
        let inst = sample_instrument();

        let overridden = apply_instrument_overrides(rules, &inst).unwrap();
        assert_eq!(overridden.tick_size, dec(1, 2));
        assert_eq!(overridden.price_precision, 2);
        assert_eq!(overridden.step_size, dec(5, 3));
        assert_eq!(overridden.quantity_precision, 3);
        assert_eq!(overridden.min_qty, dec(10, 3));
        assert_eq!(overridden.max_qty, dec(50, 0));
        assert_eq!(overridden.min_notional, dec(20, 0));
        assert_eq!(overridden.max_leverage, 25);
    }

    #[tokio::test]
    async fn compute_position_size_with_mock_connector() {
        let connector = MockConnector::new(false);
        let res = compute_position_size(
            ExchangeProvider::Mock,
            "BTCUSDT",
            &connector,
            dec(50_000, 0),
            dec(49_000, 0), // stop_distance = 1000
            dec(2, 0),      // 2% of 10,000 = 200 USDT
            100,            // requested 100x
            vec![dec(50, 0), dec(30, 0), dec(20, 0)],
            None,
            None,
        )
        .await
        .expect("compute position size via mock connector");

        // raw_qty = 200 / 1000 = 0.2, step_size = 0.001 -> lot_size = 0.2
        assert_eq!(res.risk_amount_usdt, dec(200, 0));
        assert_eq!(res.lot_size, dec(2, 1));
        assert_eq!(res.notional, dec(10_000, 0));
        assert_eq!(res.effective_leverage, 100);
        assert_eq!(res.required_margin, dec(100, 0));
        assert_eq!(res.target_qtys, vec![dec(10, 2), dec(6, 2), dec(4, 2)]);
    }

    #[test]
    fn step_risk_basis_rounds_up_to_nearest_multiple() {
        assert_eq!(step_risk_basis(dec(200, 0), dec(100, 0)).unwrap(), dec(200, 0));
        assert_eq!(step_risk_basis(dec(20001, 2), dec(100, 0)).unwrap(), dec(300, 0));
        assert_eq!(step_risk_basis(dec(10001, 2), dec(100, 0)).unwrap(), dec(200, 0));
        assert_eq!(step_risk_basis(dec(1, 2), dec(100, 0)).unwrap(), dec(100, 0));
        assert_eq!(step_risk_basis(dec(220, 0), dec(100, 0)).unwrap(), dec(300, 0));
        assert_eq!(step_risk_basis(dec(190, 0), dec(100, 0)).unwrap(), dec(200, 0));
        assert_eq!(step_risk_basis(dec(260, 0), dec(250, 0)).unwrap(), dec(500, 0));

        assert!(matches!(
            step_risk_basis(Decimal::ZERO, dec(100, 0)),
            Err(PositionSizerError::InvalidInput(_))
        ));
        assert!(matches!(
            step_risk_basis(dec(100, 0), Decimal::ZERO),
            Err(PositionSizerError::InvalidInput(_))
        ));
    }

    #[test]
    fn calculate_position_size_uses_risk_basis_override() {
        let mut rules = sample_rules();
        rules.min_notional = dec(10, 0);
        let res = calculate_position_size(&PositionSizeInput {
            total_margin_balance: dec(180, 0),
            available_balance: dec(180, 0),
            risk_pct: dec(2, 0),
            entry_price: dec(100, 0),
            stop_loss: dec(90, 0), // stop = 10 -> raw_qty = 6 / 10 = 0.6
            requested_leverage: 10,
            rules,
            tp_allocations: vec![dec(100, 0)],
            risk_basis_override: Some(dec(300, 0)),
        })
        .unwrap();

        assert_eq!(res.risk_amount_usdt, dec(6, 0));
        assert_eq!(res.lot_size, dec(6, 1));
    }
}
