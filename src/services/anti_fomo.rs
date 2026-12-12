use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::exchange::traits::ExchangeConnector;
use crate::exchange::types::ExchangeProvider;
use crate::services::deviation::{
    DeviationError, compute_adverse_deviation_pct, fetch_live_mark_price, is_within_entry_range,
};
use crate::services::signal_parser::SignalSide;

pub const DEFAULT_MAX_FOMO_DEVIATION_PCT: Decimal = Decimal::from_parts(200, 0, 0, false, 2);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FomoAbortReason {
    Tp1Touched,
    SlBreached,
    DeviationExceeded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AntiFomoResult {
    Passed,
    Aborted {
        reason: FomoAbortReason,
        #[serde(with = "rust_decimal::serde::str")]
        adverse_deviation_pct: Decimal,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AntiFomoInput {
    pub side: SignalSide,
    #[serde(with = "rust_decimal::serde::str")]
    pub entry_target: Decimal,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub entry_min: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub entry_max: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str")]
    pub stop_loss: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub tp1: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub live_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub max_fomo_deviation_pct: Decimal,
}

impl AntiFomoInput {
    #[must_use]
    pub fn new(side: SignalSide, entry_target: Decimal, stop_loss: Decimal, tp1: Decimal, live_price: Decimal) -> Self {
        Self {
            side,
            entry_target,
            entry_min: None,
            entry_max: None,
            stop_loss,
            tp1,
            live_price,
            max_fomo_deviation_pct: DEFAULT_MAX_FOMO_DEVIATION_PCT,
        }
    }

    #[must_use]
    pub fn with_entry_range(mut self, entry_min: Option<Decimal>, entry_max: Option<Decimal>) -> Self {
        self.entry_min = entry_min;
        self.entry_max = entry_max;
        self
    }

    #[must_use]
    pub fn with_max_fomo_deviation_pct(mut self, max_fomo_deviation_pct: Decimal) -> Self {
        self.max_fomo_deviation_pct = max_fomo_deviation_pct;
        self
    }
}

#[derive(Debug, Error)]
pub enum AntiFomoError {
    #[error("invalid anti-FOMO input: {0}")]
    InvalidInput(String),

    #[error(transparent)]
    Deviation(#[from] DeviationError),
}

pub fn evaluate_anti_fomo(input: &AntiFomoInput) -> Result<AntiFomoResult, AntiFomoError> {
    validate_positive("entry_target", input.entry_target)?;
    validate_positive("stop_loss", input.stop_loss)?;
    validate_positive("tp1", input.tp1)?;
    validate_positive("live_price", input.live_price)?;

    if input.max_fomo_deviation_pct < Decimal::ZERO {
        return Err(AntiFomoError::InvalidInput(format!(
            "max_fomo_deviation_pct must be non-negative, got {}",
            input.max_fomo_deviation_pct
        )));
    }

    let within_entry_range = is_within_entry_range(input.live_price, input.entry_min, input.entry_max)?;
    let adverse_deviation_pct = compute_adverse_deviation_pct(input.side, input.entry_target, input.live_price)?;

    let tp1_touched = match input.side {
        SignalSide::Long => input.live_price >= input.tp1,
        SignalSide::Short => input.live_price <= input.tp1,
    };
    if tp1_touched {
        return Ok(AntiFomoResult::Aborted {
            reason: FomoAbortReason::Tp1Touched,
            adverse_deviation_pct,
        });
    }

    let sl_breached = match input.side {
        SignalSide::Long => input.live_price <= input.stop_loss,
        SignalSide::Short => input.live_price >= input.stop_loss,
    };
    if sl_breached {
        return Ok(AntiFomoResult::Aborted {
            reason: FomoAbortReason::SlBreached,
            adverse_deviation_pct,
        });
    }

    if !within_entry_range && adverse_deviation_pct > input.max_fomo_deviation_pct {
        return Ok(AntiFomoResult::Aborted {
            reason: FomoAbortReason::DeviationExceeded,
            adverse_deviation_pct,
        });
    }

    Ok(AntiFomoResult::Passed)
}

#[allow(clippy::too_many_arguments)]
pub async fn check_pre_flight_anti_fomo(
    provider: ExchangeProvider,
    symbol: &str,
    connector: &dyn ExchangeConnector,
    side: SignalSide,
    entry_target: Decimal,
    entry_min: Option<Decimal>,
    entry_max: Option<Decimal>,
    stop_loss: Decimal,
    tp1: Decimal,
    max_fomo_deviation_pct: Option<Decimal>,
) -> Result<AntiFomoResult, AntiFomoError> {
    let live = fetch_live_mark_price(provider, symbol, connector).await?;
    let mut input =
        AntiFomoInput::new(side, entry_target, stop_loss, tp1, live.mark_price).with_entry_range(entry_min, entry_max);
    if let Some(max_dev) = max_fomo_deviation_pct {
        input = input.with_max_fomo_deviation_pct(max_dev);
    }
    evaluate_anti_fomo(&input)
}

fn validate_positive(field: &str, value: Decimal) -> Result<(), AntiFomoError> {
    if value <= Decimal::ZERO {
        return Err(AntiFomoError::InvalidInput(format!(
            "{field} must be positive, got {value}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exchange::connectors::mock::MockConnector;

    fn dec(val: i64, scale: u32) -> Decimal {
        Decimal::new(val, scale)
    }

    #[test]
    fn long_abort_conditions_including_exact_equality() {
        // TP1 touched: exact equality & above
        for live in [dec(105, 0), dec(106, 0)] {
            let res = evaluate_anti_fomo(&AntiFomoInput::new(
                SignalSide::Long,
                dec(100, 0),
                dec(95, 0),
                dec(105, 0),
                live,
            ))
            .unwrap();
            assert!(matches!(
                res,
                AntiFomoResult::Aborted {
                    reason: FomoAbortReason::Tp1Touched,
                    ..
                }
            ));
        }

        // SL breached: exact equality & below
        for live in [dec(95, 0), dec(94, 0)] {
            let res = evaluate_anti_fomo(&AntiFomoInput::new(
                SignalSide::Long,
                dec(100, 0),
                dec(95, 0),
                dec(105, 0),
                live,
            ))
            .unwrap();
            assert!(matches!(
                res,
                AntiFomoResult::Aborted {
                    reason: FomoAbortReason::SlBreached,
                    ..
                }
            ));
        }

        // Deviation exceeded: > 2.00%
        let res = evaluate_anti_fomo(&AntiFomoInput::new(
            SignalSide::Long,
            dec(100, 0),
            dec(95, 0),
            dec(110, 0),
            dec(10201, 2), // +2.01%
        ))
        .unwrap();
        assert_eq!(
            res,
            AntiFomoResult::Aborted {
                reason: FomoAbortReason::DeviationExceeded,
                adverse_deviation_pct: dec(201, 2),
            }
        );
    }

    #[test]
    fn short_abort_conditions_including_exact_equality() {
        // TP1 touched: exact equality & below
        for live in [dec(95, 0), dec(94, 0)] {
            let res = evaluate_anti_fomo(&AntiFomoInput::new(
                SignalSide::Short,
                dec(100, 0),
                dec(105, 0),
                dec(95, 0),
                live,
            ))
            .unwrap();
            assert!(matches!(
                res,
                AntiFomoResult::Aborted {
                    reason: FomoAbortReason::Tp1Touched,
                    ..
                }
            ));
        }

        // SL breached: exact equality & above
        for live in [dec(105, 0), dec(106, 0)] {
            let res = evaluate_anti_fomo(&AntiFomoInput::new(
                SignalSide::Short,
                dec(100, 0),
                dec(105, 0),
                dec(95, 0),
                live,
            ))
            .unwrap();
            assert!(matches!(
                res,
                AntiFomoResult::Aborted {
                    reason: FomoAbortReason::SlBreached,
                    ..
                }
            ));
        }

        // Deviation exceeded: > 2.00%
        let res = evaluate_anti_fomo(&AntiFomoInput::new(
            SignalSide::Short,
            dec(100, 0),
            dec(105, 0),
            dec(90, 0),
            dec(9799, 2), // +2.01% adverse for SHORT
        ))
        .unwrap();
        assert_eq!(
            res,
            AntiFomoResult::Aborted {
                reason: FomoAbortReason::DeviationExceeded,
                adverse_deviation_pct: dec(201, 2),
            }
        );
    }

    #[test]
    fn boundary_passes_and_favorable_deviation_passes() {
        // Exact 2.00% passes
        let exact_pass = evaluate_anti_fomo(&AntiFomoInput::new(
            SignalSide::Long,
            dec(100, 0),
            dec(95, 0),
            dec(110, 0),
            dec(102, 0),
        ))
        .unwrap();
        assert_eq!(exact_pass, AntiFomoResult::Passed);

        // 2.0001% aborts
        let just_over = evaluate_anti_fomo(&AntiFomoInput::new(
            SignalSide::Long,
            dec(100, 0),
            dec(95, 0),
            dec(110, 0),
            dec(1020001, 4),
        ))
        .unwrap();
        assert!(matches!(
            just_over,
            AntiFomoResult::Aborted {
                reason: FomoAbortReason::DeviationExceeded,
                ..
            }
        ));

        // Favorable deviation (-3.00%) passes as long as SL is not breached
        let favorable = evaluate_anti_fomo(&AntiFomoInput::new(
            SignalSide::Long,
            dec(100, 0),
            dec(95, 0),
            dec(110, 0),
            dec(97, 0),
        ))
        .unwrap();
        assert_eq!(favorable, AntiFomoResult::Passed);
    }

    #[test]
    fn within_entry_range_passes_deviation_but_still_checks_tp1_and_sl() {
        // Inside entry range with +3.00% adverse deviation -> passes deviation check
        let in_range = evaluate_anti_fomo(
            &AntiFomoInput::new(SignalSide::Long, dec(100, 0), dec(95, 0), dec(110, 0), dec(103, 0))
                .with_entry_range(Some(dec(99, 0)), Some(dec(104, 0))),
        )
        .unwrap();
        assert_eq!(in_range, AntiFomoResult::Passed);

        // Inside entry range, but TP1 touched -> still aborts Tp1Touched
        let tp1_hit = evaluate_anti_fomo(
            &AntiFomoInput::new(SignalSide::Long, dec(100, 0), dec(95, 0), dec(103, 0), dec(103, 0))
                .with_entry_range(Some(dec(99, 0)), Some(dec(104, 0))),
        )
        .unwrap();
        assert!(matches!(
            tp1_hit,
            AntiFomoResult::Aborted {
                reason: FomoAbortReason::Tp1Touched,
                ..
            }
        ));

        // Inside entry range, but SL breached -> still aborts SlBreached
        let sl_hit = evaluate_anti_fomo(
            &AntiFomoInput::new(SignalSide::Long, dec(100, 0), dec(99, 0), dec(110, 0), dec(99, 0))
                .with_entry_range(Some(dec(98, 0)), Some(dec(104, 0))),
        )
        .unwrap();
        assert!(matches!(
            sl_hit,
            AntiFomoResult::Aborted {
                reason: FomoAbortReason::SlBreached,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn pre_flight_anti_fomo_with_mock_connector() {
        let connector = MockConnector::new(false);
        connector.set_mark_price("BTCUSDT", dec(64100, 0));

        let passed = check_pre_flight_anti_fomo(
            ExchangeProvider::Mock,
            "BTCUSDT",
            &connector,
            SignalSide::Long,
            dec(64000, 0),
            None,
            None,
            dec(62000, 0),
            dec(68000, 0),
            None,
        )
        .await
        .unwrap();
        assert_eq!(passed, AntiFomoResult::Passed);

        connector.set_mark_price("BTCUSDT", dec(68000, 0));
        let aborted = check_pre_flight_anti_fomo(
            ExchangeProvider::Mock,
            "BTCUSDT",
            &connector,
            SignalSide::Long,
            dec(64000, 0),
            None,
            None,
            dec(62000, 0),
            dec(68000, 0),
            None,
        )
        .await
        .unwrap();
        assert!(matches!(
            aborted,
            AntiFomoResult::Aborted {
                reason: FomoAbortReason::Tp1Touched,
                ..
            }
        ));
    }
}
