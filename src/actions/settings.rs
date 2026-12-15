use laravel::db;
use laravel::model::update;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions::risk::record_audit_event;
use crate::models::{User, UserTradingProfile, UserTradingProfilePolicy};

pub struct TradingSettingsInput {
    pub risk_per_trade_pct: Decimal,
    pub risk_sizing_mode: String,
    pub risk_balance_step: Option<Decimal>,
    pub daily_loss_limit_pct: Decimal,
    pub default_leverage: i32,
    pub max_concurrent_trades: i32,
    pub max_fomo_deviation_pct: Decimal,
    pub default_tp_allocations: Vec<Decimal>,
    pub is_bot_paused: bool,
}

pub async fn update_trading_profile(user: &User, input: TradingSettingsInput) -> laravel::Result<UserTradingProfile> {
    let mut profile = UserTradingProfile::find_or_fail(user.id).await?;
    user.authorize(UserTradingProfilePolicy::update, &profile).await?;

    let mode = input.risk_sizing_mode.trim().to_ascii_uppercase();
    if mode != "PERCENT" && mode != "STEP" {
        invalid!(risk_sizing_mode => "The risk sizing mode must be PERCENT or STEP.");
    }

    let min_step = Decimal::from(1);
    let max_step = Decimal::from(1_000_000);
    if let Some(ref step) = input.risk_balance_step
        && (step < &min_step || step > &max_step)
    {
        invalid!(risk_balance_step => "The risk balance step field must be between 1.00 and 1000000.00.");
    }

    if mode == "STEP" && input.risk_balance_step.is_none() {
        invalid!(risk_balance_step => "The risk balance step field is required when risk sizing mode is STEP.");
    }

    let default_tp_allocations = serde_json::to_value(&input.default_tp_allocations)?;
    let uid = i64::try_from(user.id).map_err(|_| laravel::Error::msg("invalid user_id"))?;

    db::transaction(async |tx| {
        db::query!(tx, "SELECT id FROM users WHERE id = {uid} FOR UPDATE")
            .select_one()
            .await?;

        update!(profile {
            risk_per_trade_pct: input.risk_per_trade_pct.clone(),
            risk_sizing_mode: mode.clone(),
            risk_balance_step: input.risk_balance_step.clone(),
            daily_loss_limit_pct: input.daily_loss_limit_pct.clone(),
            default_leverage: input.default_leverage,
            max_concurrent_trades: input.max_concurrent_trades,
            max_fomo_deviation_pct: input.max_fomo_deviation_pct.clone(),
            default_tp_allocations: default_tp_allocations.clone(),
            is_bot_paused: input.is_bot_paused,
        })
        .await?;

        record_audit_event(
            user.id,
            None,
            None,
            "SETTINGS_UPDATED",
            json!({
                "risk_per_trade_pct": input.risk_per_trade_pct,
                "risk_sizing_mode": mode,
                "risk_balance_step": input.risk_balance_step,
                "daily_loss_limit_pct": input.daily_loss_limit_pct,
                "default_leverage": input.default_leverage,
                "max_concurrent_trades": input.max_concurrent_trades,
                "max_fomo_deviation_pct": input.max_fomo_deviation_pct,
                "default_tp_allocations": default_tp_allocations,
                "is_bot_paused": input.is_bot_paused,
            }),
        )
        .await?;

        Ok::<_, laravel::Error>(())
    })
    .await?;

    Ok(profile)
}

pub async fn update_user_profile(mut user: User, name: String, email: String) -> laravel::Result<User> {
    let clean_name = name.trim().to_owned();
    let clean_email = email.trim().to_lowercase();

    match update!(user {
        name: clean_name,
        email: Some(clean_email),
    })
    .await
    {
        Ok(_) => Ok(user),
        Err(err) if db::is_unique_violation(&err) => {
            invalid!(email => "The email has already been taken.");
        }
        Err(err) => Err(err),
    }
}
