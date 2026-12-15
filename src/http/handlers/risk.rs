use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::{Field, InputValue, RuleError, Valid, ValidationRule};

use crate::actions::credentials;
use crate::actions::risk;
use crate::actions::settings::{self, TradingSettingsInput};
use crate::models::{User, UserTradingProfile, UserTradingProfilePolicy};

struct DecimalRange {
    min: &'static str,
    max: &'static str,
}

impl DecimalRange {
    const fn new(min: &'static str, max: &'static str) -> Self {
        Self { min, max }
    }
}

impl ValidationRule for DecimalRange {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let text = match field.value {
            Some(InputValue::String(s)) => s.trim(),
            Some(InputValue::Number(n)) => n.as_str(),
            _ => return Ok(()),
        };
        let Ok(val) = text.parse::<Decimal>() else {
            return Ok(());
        };
        let min = self.min.parse::<Decimal>().expect("valid min bound");
        let max = self.max.parse::<Decimal>().expect("valid max bound");

        if val < min || val > max {
            return Err(field.reject(format!(
                "The :attribute field must be between {} and {}.",
                self.min, self.max
            )));
        }

        Ok(())
    }
}

struct ValidTpAllocations;

impl ValidationRule for ValidTpAllocations {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let Some(items) = field.value.and_then(InputValue::as_array) else {
            return Ok(());
        };
        if items.is_empty() {
            return Err(field.reject("The :attribute field must contain at least 1 allocation."));
        }

        let zero = Decimal::from(0);
        let hundred = Decimal::from(100);
        let mut sum = Decimal::from(0);

        for item in items {
            let text = match item {
                InputValue::String(s) => s.trim(),
                InputValue::Number(n) => n.as_str(),
                _ => return Ok(()),
            };
            let Ok(val) = text.parse::<Decimal>() else {
                return Ok(());
            };
            if val <= zero {
                return Err(field.reject("Each take-profit allocation must be greater than 0."));
            }
            sum += val;
        }

        if sum != hundred {
            return Err(field.reject("The :attribute allocations must sum to 100.00%."));
        }

        Ok(())
    }
}

#[laravel::input]
#[derive(Debug)]
#[validate(authenticated)]
pub struct UpdateTradingSettingsRequest {
    #[validate(bail, required, DecimalRange::new("0.10", "10.00"), lt(daily_loss_limit_pct))]
    pub risk_per_trade_pct: Decimal,

    #[transform(uppercase)]
    #[validate(one_of("PERCENT", "STEP"))]
    pub risk_sizing_mode: Option<String>,

    #[validate(bail, required_if(risk_sizing_mode, "STEP"), DecimalRange::new("1.00", "1000000.00"))]
    pub risk_balance_step: Option<Decimal>,

    #[validate(bail, required, DecimalRange::new("0.50", "50.00"))]
    pub daily_loss_limit_pct: Decimal,

    #[validate(required, between(1, 125))]
    pub default_leverage: i32,

    #[validate(required, between(1, 20))]
    pub max_concurrent_trades: i32,

    #[validate(bail, required, DecimalRange::new("0.10", "5.00"))]
    pub max_fomo_deviation_pct: Decimal,

    #[validate(bail, required, min_items(1), max_items(20), ValidTpAllocations)]
    pub default_tp_allocations: Vec<Decimal>,

    #[validate(required)]
    pub is_bot_paused: bool,
}

impl From<UpdateTradingSettingsRequest> for TradingSettingsInput {
    fn from(form: UpdateTradingSettingsRequest) -> Self {
        Self {
            risk_per_trade_pct: form.risk_per_trade_pct,
            risk_sizing_mode: form.risk_sizing_mode.unwrap_or_else(|| "PERCENT".to_owned()),
            risk_balance_step: form.risk_balance_step,
            daily_loss_limit_pct: form.daily_loss_limit_pct,
            default_leverage: form.default_leverage,
            max_concurrent_trades: form.max_concurrent_trades,
            max_fomo_deviation_pct: form.max_fomo_deviation_pct,
            default_tp_allocations: form.default_tp_allocations,
            is_bot_paused: form.is_bot_paused,
        }
    }
}

#[laravel::input]
#[derive(Debug)]
#[validate(authenticated)]
pub struct ResetCircuitBreakerRequest {
    #[validate(required)]
    pub exchange_account_id: Uuid,
    #[validate(accepted)]
    pub confirm: bool,
    #[validate(max_length(500))]
    pub reason: Option<String>,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let trading_profile = UserTradingProfile::find(user.id).await?;
    if let Some(ref profile) = trading_profile {
        user.authorize(UserTradingProfilePolicy::view, profile).await?;
    }
    let exchange_accounts = credentials::list_for_user(user.id).await?;
    let risk_statuses = risk::get_risk_status_for_user(user.id, None).await?;
    let audit_logs = risk::list_audit_logs_for_user(user.id, 50).await?;
    let zero = Decimal::from(0);
    let effective_risk_previews: Vec<risk::AccountEffectiveRiskPreview> = match trading_profile.as_ref() {
        Some(profile) => risk_statuses
            .iter()
            .map(|status| {
                let snapshot = if status.starting_equity > zero {
                    Some(&status.starting_equity)
                } else {
                    None
                };
                risk::AccountEffectiveRiskPreview {
                    exchange_account_id: status.exchange_account_id,
                    exchange_code: status.exchange_code.clone(),
                    label: status.label.clone(),
                    preview: risk::effective_risk_preview(profile, snapshot),
                }
            })
            .collect(),
        None => Vec::new(),
    };

    Ok(inertia::render(
        "Risk/Index",
        props! {
            trading_profile => trading_profile,
            exchange_accounts => exchange_accounts,
            risk_statuses => risk_statuses,
            effective_risk_previews => effective_risk_previews,
            audit_logs => audit_logs,
        },
    ))
}

pub async fn update_settings(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<UpdateTradingSettingsRequest>,
) -> laravel::Result<Redirect> {
    settings::update_trading_profile(&user, form.into()).await?;

    Ok(Redirect::back().with("success", "Trading settings updated successfully."))
}
