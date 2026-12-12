use rust_decimal::{Decimal, RoundingStrategy};

use crate::exchange::errors::ExchangeError;
use crate::exchange::types::{
    OrderSide, OrderType, PlaceOrderRequest, PositionSide, SymbolRules, TimeInForce, WorkingType,
};

pub struct BinanceValidator;

impl BinanceValidator {
    pub fn round_to_tick(price: Decimal, tick_size: Decimal) -> Result<Decimal, ExchangeError> {
        if tick_size <= Decimal::ZERO {
            return Err(ExchangeError::FilterViolation {
                field: "tick_size".to_owned(),
                message: format!("Invalid tick_size `{tick_size}`: must be positive"),
            });
        }
        if price <= Decimal::ZERO {
            return Err(ExchangeError::FilterViolation {
                field: "price".to_owned(),
                message: format!("Invalid price `{price}`: must be positive"),
            });
        }

        let steps = (price / tick_size).round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
        let rounded = steps
            .checked_mul(tick_size)
            .ok_or_else(|| ExchangeError::FilterViolation {
                field: "price".to_owned(),
                message: "Price overflow during tick_size rounding".to_owned(),
            })?
            .normalize();

        if rounded <= Decimal::ZERO {
            return Err(ExchangeError::FilterViolation {
                field: "price".to_owned(),
                message: format!("Price `{price}` rounds to zero under tick_size `{tick_size}`"),
            });
        }

        Ok(rounded)
    }

    pub fn floor_to_step(qty: Decimal, step_size: Decimal) -> Result<Decimal, ExchangeError> {
        if step_size <= Decimal::ZERO {
            return Err(ExchangeError::FilterViolation {
                field: "step_size".to_owned(),
                message: format!("Invalid step_size `{step_size}`: must be positive"),
            });
        }
        if qty <= Decimal::ZERO {
            return Err(ExchangeError::FilterViolation {
                field: "quantity".to_owned(),
                message: format!("Invalid quantity `{qty}`: must be positive"),
            });
        }

        let steps = (qty / step_size).floor();
        let floored = steps
            .checked_mul(step_size)
            .ok_or_else(|| ExchangeError::FilterViolation {
                field: "quantity".to_owned(),
                message: "Quantity overflow during step_size flooring".to_owned(),
            })?
            .normalize();

        if floored <= Decimal::ZERO {
            return Err(ExchangeError::FilterViolation {
                field: "quantity".to_owned(),
                message: format!("Quantity `{qty}` floors to zero under step_size `{step_size}`"),
            });
        }

        Ok(floored)
    }

    pub fn validate_order(
        req: &PlaceOrderRequest,
        rules: &SymbolRules,
        dual_side_position: bool,
        reference_price: Option<Decimal>,
    ) -> Result<PlaceOrderRequest, ExchangeError> {
        let mut validated = req.clone();
        validated.symbol = validated.symbol.trim().to_ascii_uppercase();

        if validated.symbol.is_empty() {
            return Err(ExchangeError::FilterViolation {
                field: "symbol".to_owned(),
                message: "Order symbol must not be empty".to_owned(),
            });
        }

        // CM-UM dualSidePosition guard: One-Way forces BOTH; Hedge requires explicit LONG or SHORT.
        if !dual_side_position {
            validated.position_side = Some(PositionSide::Both);
        } else {
            match validated.position_side {
                Some(PositionSide::Long | PositionSide::Short) => {}
                None | Some(PositionSide::Both) => {
                    return Err(ExchangeError::PositionModeConflict {
                        code: -4061,
                        message: "Hedge mode (dualSidePosition=true) requires explicit LONG or SHORT positionSide"
                            .to_owned(),
                    });
                }
            }
        }

        match validated.order_type {
            OrderType::Market => {
                validated.price = None;
                validated.trigger_price = None;
                validated.activate_price = None;
                validated.callback_rate = None;
                validated.time_in_force = None;
            }
            OrderType::Limit => {
                let raw_price = validated.price.ok_or_else(|| ExchangeError::FilterViolation {
                    field: "price".to_owned(),
                    message: "LIMIT order requires a positive price".to_owned(),
                })?;
                validated.price = Some(Self::round_to_tick(raw_price, rules.tick_size)?);
                validated.trigger_price = None;
                validated.activate_price = None;
                validated.callback_rate = None;
                validated.time_in_force = Some(validated.time_in_force.unwrap_or(TimeInForce::Gtc));
            }
            OrderType::Stop | OrderType::TakeProfit => {
                let raw_price = validated.price.ok_or_else(|| ExchangeError::FilterViolation {
                    field: "price".to_owned(),
                    message: format!("{} order requires a positive price", validated.order_type),
                })?;
                let raw_trigger = validated.trigger_price.ok_or_else(|| ExchangeError::FilterViolation {
                    field: "trigger_price".to_owned(),
                    message: format!("{} order requires a positive trigger_price", validated.order_type),
                })?;
                validated.price = Some(Self::round_to_tick(raw_price, rules.tick_size)?);
                validated.trigger_price = Some(Self::round_to_tick(raw_trigger, rules.tick_size)?);
                validated.activate_price = None;
                validated.callback_rate = None;
                validated.time_in_force = Some(validated.time_in_force.unwrap_or(TimeInForce::Gtc));
                validated.working_type = Some(validated.working_type.unwrap_or(WorkingType::MarkPrice));
            }
            OrderType::StopMarket | OrderType::TakeProfitMarket => {
                let raw_trigger = validated.trigger_price.ok_or_else(|| ExchangeError::FilterViolation {
                    field: "trigger_price".to_owned(),
                    message: format!("{} order requires a positive trigger_price", validated.order_type),
                })?;
                validated.price = None;
                validated.trigger_price = Some(Self::round_to_tick(raw_trigger, rules.tick_size)?);
                validated.activate_price = None;
                validated.callback_rate = None;
                validated.working_type = Some(validated.working_type.unwrap_or(WorkingType::MarkPrice));
            }
            OrderType::TrailingStopMarket => {
                let min_cb = Decimal::new(1, 1);
                let max_cb = Decimal::new(100, 1);
                let callback = validated.callback_rate.ok_or_else(|| ExchangeError::FilterViolation {
                    field: "callback_rate".to_owned(),
                    message: "TRAILING_STOP_MARKET order requires callback_rate between 0.1 and 10.0".to_owned(),
                })?;
                if callback < min_cb || callback > max_cb {
                    return Err(ExchangeError::FilterViolation {
                        field: "callback_rate".to_owned(),
                        message: format!("callback_rate `{callback}` is outside valid range [0.1, 10.0]"),
                    });
                }
                validated.price = None;
                validated.trigger_price = None;
                validated.callback_rate = Some(callback.normalize());
                if let Some(raw_activate) = validated.activate_price {
                    validated.activate_price = Some(Self::round_to_tick(raw_activate, rules.tick_size)?);
                }
                validated.working_type = Some(validated.working_type.unwrap_or(WorkingType::MarkPrice));
            }
        }

        if validated.close_position {
            if !matches!(
                validated.order_type,
                OrderType::StopMarket | OrderType::TakeProfitMarket
            ) {
                return Err(ExchangeError::FilterViolation {
                    field: "close_position".to_owned(),
                    message: "close_position=true is only supported on STOP_MARKET and TAKE_PROFIT_MARKET".to_owned(),
                });
            }
            if validated.quantity.is_some() {
                return Err(ExchangeError::FilterViolation {
                    field: "quantity".to_owned(),
                    message: "quantity cannot be sent when close_position=true".to_owned(),
                });
            }
            if dual_side_position
                && matches!(
                    (validated.position_side, validated.side),
                    (Some(PositionSide::Long), OrderSide::Buy) | (Some(PositionSide::Short), OrderSide::Sell)
                )
            {
                return Err(ExchangeError::FilterViolation {
                    field: "close_position".to_owned(),
                    message: "close_position=true in Hedge mode cannot BUY LONG or SELL SHORT".to_owned(),
                });
            }
            validated.reduce_only = false;
            return Ok(validated);
        }

        let raw_qty = validated.quantity.ok_or_else(|| ExchangeError::FilterViolation {
            field: "quantity".to_owned(),
            message: "Order quantity is required unless close_position=true".to_owned(),
        })?;
        let qty = Self::floor_to_step(raw_qty, rules.step_size)?;

        if qty < rules.min_qty {
            return Err(ExchangeError::FilterViolation {
                field: "quantity".to_owned(),
                message: format!("Floored quantity `{qty}` is below min_qty `{}`", rules.min_qty),
            });
        }
        if rules.max_qty > Decimal::ZERO && qty > rules.max_qty {
            return Err(ExchangeError::FilterViolation {
                field: "quantity".to_owned(),
                message: format!("Floored quantity `{qty}` exceeds max_qty `{}`", rules.max_qty),
            });
        }
        validated.quantity = Some(qty);

        if !validated.reduce_only && rules.min_notional > Decimal::ZERO {
            let effective_price = validated
                .price
                .or(validated.trigger_price)
                .or(validated.activate_price)
                .or(validated.reference_price)
                .or(reference_price);

            if let Some(eff_price) = effective_price {
                if eff_price <= Decimal::ZERO {
                    return Err(ExchangeError::FilterViolation {
                        field: "price".to_owned(),
                        message: "Effective price for min_notional validation must be positive".to_owned(),
                    });
                }
                let notional = qty * eff_price;
                if notional < rules.min_notional {
                    return Err(ExchangeError::FilterViolation {
                        field: "min_notional".to_owned(),
                        message: format!(
                            "Order notional `{notional}` is below min_notional `{}`",
                            rules.min_notional
                        ),
                    });
                }
            }
        }

        Ok(validated)
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).expect("valid decimal")
    }

    fn btc_rules() -> SymbolRules {
        SymbolRules {
            symbol: "BTCUSDT".to_owned(),
            base_asset: "BTC".to_owned(),
            quote_asset: "USDT".to_owned(),
            margin_asset: "USDT".to_owned(),
            status: "TRADING".to_owned(),
            contract_type: "PERPETUAL".to_owned(),
            tick_size: dec("0.10"),
            step_size: dec("0.001"),
            min_qty: dec("0.001"),
            max_qty: dec("1000"),
            min_notional: dec("5"),
            price_precision: 2,
            quantity_precision: 3,
            trigger_protect: Some(dec("0.15")),
            max_leverage: 125,
            leverage_brackets: vec![],
        }
    }

    #[test]
    fn rounds_price_to_tick_and_floors_qty_to_step() {
        assert_eq!(
            BinanceValidator::round_to_tick(dec("64050.36"), dec("0.10")).unwrap(),
            dec("64050.4")
        );
        assert_eq!(
            BinanceValidator::round_to_tick(dec("64050.34"), dec("0.10")).unwrap(),
            dec("64050.3")
        );
        assert_eq!(
            BinanceValidator::floor_to_step(dec("0.1239"), dec("0.001")).unwrap(),
            dec("0.123")
        );
    }

    #[test]
    fn validates_limit_stop_and_trailing_orders_with_cm_um_dual_side_guard() {
        let rules = btc_rules();

        // One-way forces BOTH even if caller omitted or passed LONG
        let mut limit = PlaceOrderRequest::limit("btcusdt", OrderSide::Buy, dec("0.0159"), dec("64000.17"));
        limit.position_side = Some(PositionSide::Long);
        let validated_limit = BinanceValidator::validate_order(&limit, &rules, false, None).unwrap();
        assert_eq!(validated_limit.position_side, Some(PositionSide::Both));
        assert_eq!(validated_limit.price, Some(dec("64000.2")));
        assert_eq!(validated_limit.quantity, Some(dec("0.015")));

        // Hedge mode rejects missing/BOTH positionSide
        let hedge_missing = PlaceOrderRequest::limit("BTCUSDT", OrderSide::Buy, dec("0.01"), dec("64000"));
        assert!(matches!(
            BinanceValidator::validate_order(&hedge_missing, &rules, true, None),
            Err(ExchangeError::PositionModeConflict { .. })
        ));

        // Hedge mode accepts explicit LONG and rounds STOP_MARKET triggerPrice
        let stop_market = PlaceOrderRequest {
            symbol: "BTCUSDT".to_owned(),
            side: OrderSide::Sell,
            position_side: Some(PositionSide::Long),
            order_type: OrderType::StopMarket,
            time_in_force: None,
            quantity: Some(dec("0.0109")),
            price: None,
            trigger_price: Some(dec("63000.16")),
            activate_price: None,
            callback_rate: None,
            working_type: None,
            reduce_only: true,
            close_position: false,
            price_protect: false,
            client_order_id: None,
            reference_price: None,
        };
        let validated_stop = BinanceValidator::validate_order(&stop_market, &rules, true, None).unwrap();
        assert_eq!(validated_stop.trigger_price, Some(dec("63000.2")));
        assert_eq!(validated_stop.working_type, Some(WorkingType::MarkPrice));

        // Trailing stop validates callbackRate 0.1..=10.0 and rounds activatePrice
        let mut trailing = stop_market.clone();
        trailing.order_type = OrderType::TrailingStopMarket;
        trailing.trigger_price = None;
        trailing.activate_price = Some(dec("65000.14"));
        trailing.callback_rate = Some(dec("12.0"));
        assert!(matches!(
            BinanceValidator::validate_order(&trailing, &rules, true, None),
            Err(ExchangeError::FilterViolation { field, .. }) if field == "callback_rate"
        ));

        trailing.callback_rate = Some(dec("1.5"));
        let validated_trail = BinanceValidator::validate_order(&trailing, &rules, true, None).unwrap();
        assert_eq!(validated_trail.activate_price, Some(dec("65000.1")));
    }

    #[test]
    fn enforces_min_notional_except_reduce_only() {
        let rules = btc_rules();
        let tiny = PlaceOrderRequest::limit("BTCUSDT", OrderSide::Buy, dec("0.001"), dec("1000"));
        // notional = 1.0 < 5.0
        assert!(matches!(
            BinanceValidator::validate_order(&tiny, &rules, false, None),
            Err(ExchangeError::FilterViolation { field, .. }) if field == "min_notional"
        ));

        let mut tiny_reduce = tiny;
        tiny_reduce.reduce_only = true;
        assert!(BinanceValidator::validate_order(&tiny_reduce, &rules, false, None).is_ok());
    }
}
