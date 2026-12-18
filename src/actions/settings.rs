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

pub fn validate_trading_settings(input: &TradingSettingsInput) -> laravel::Result<String> {
    let min_risk: Decimal = "0.10".parse().expect("valid decimal");
    let max_risk: Decimal = "10.00".parse().expect("valid decimal");
    if input.risk_per_trade_pct < min_risk || input.risk_per_trade_pct > max_risk {
        invalid!(risk_per_trade_pct => "The risk per trade pct field must be between 0.10 and 10.00.");
    }

    let min_daily_loss: Decimal = "0.50".parse().expect("valid decimal");
    let max_daily_loss: Decimal = "50.00".parse().expect("valid decimal");
    if input.daily_loss_limit_pct < min_daily_loss || input.daily_loss_limit_pct > max_daily_loss {
        invalid!(daily_loss_limit_pct => "The daily loss limit pct field must be between 0.50 and 50.00.");
    }

    if input.risk_per_trade_pct >= input.daily_loss_limit_pct {
        invalid!(risk_per_trade_pct => "The risk per trade pct field must be less than daily loss limit pct.");
    }

    if !(1..=125).contains(&input.default_leverage) {
        invalid!(default_leverage => "The default leverage field must be between 1 and 125.");
    }

    if !(1..=20).contains(&input.max_concurrent_trades) {
        invalid!(max_concurrent_trades => "The max concurrent trades field must be between 1 and 20.");
    }

    let min_fomo: Decimal = "0.10".parse().expect("valid decimal");
    let max_fomo: Decimal = "5.00".parse().expect("valid decimal");
    if input.max_fomo_deviation_pct < min_fomo || input.max_fomo_deviation_pct > max_fomo {
        invalid!(max_fomo_deviation_pct => "The max fomo deviation pct field must be between 0.10 and 5.00.");
    }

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

    if input.default_tp_allocations.is_empty() || input.default_tp_allocations.len() > 20 {
        invalid!(default_tp_allocations => "The default tp allocations field must contain between 1 and 20 items.");
    }

    let zero = Decimal::from(0);
    let hundred = Decimal::from(100);
    let mut sum = Decimal::from(0);
    for allocation in &input.default_tp_allocations {
        if allocation <= &zero {
            invalid!(default_tp_allocations => "Each take-profit allocation must be greater than 0.");
        }
        sum += allocation.clone();
    }
    if sum != hundred {
        invalid!(default_tp_allocations => "The default tp allocations must sum to 100.00%.");
    }

    Ok(mode)
}

pub async fn update_trading_profile(user: &User, input: TradingSettingsInput) -> laravel::Result<UserTradingProfile> {
    let mut profile = UserTradingProfile::find_or_fail(user.id).await?;
    user.authorize(UserTradingProfilePolicy::update, &profile).await?;

    let mode = validate_trading_settings(&input)?;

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

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_input() -> TradingSettingsInput {
        TradingSettingsInput {
            risk_per_trade_pct: "2.00".parse().expect("dec"),
            risk_sizing_mode: "PERCENT".to_owned(),
            risk_balance_step: None,
            daily_loss_limit_pct: "5.00".parse().expect("dec"),
            default_leverage: 10,
            max_concurrent_trades: 3,
            max_fomo_deviation_pct: "1.50".parse().expect("dec"),
            default_tp_allocations: vec![
                "50.00".parse().expect("dec"),
                "30.00".parse().expect("dec"),
                "20.00".parse().expect("dec"),
            ],
            is_bot_paused: false,
        }
    }

    #[test]
    fn validate_trading_settings_accepts_valid_input() {
        let mode = validate_trading_settings(&valid_input()).expect("valid input");
        assert_eq!(mode, "PERCENT");
    }

    #[test]
    fn validate_trading_settings_rejects_risk_gte_daily_loss_limit() {
        let mut equal = valid_input();
        equal.risk_per_trade_pct = "5.00".parse().expect("dec");
        assert!(validate_trading_settings(&equal).is_err());

        let mut greater = valid_input();
        greater.risk_per_trade_pct = "6.00".parse().expect("dec");
        assert!(validate_trading_settings(&greater).is_err());
    }

    #[test]
    fn validate_trading_settings_enforces_all_chk_utp_ranges_and_tp_sum() {
        let mut low_risk = valid_input();
        low_risk.risk_per_trade_pct = "0.05".parse().expect("dec");
        assert!(validate_trading_settings(&low_risk).is_err());

        let mut high_risk = valid_input();
        high_risk.daily_loss_limit_pct = "20.00".parse().expect("dec");
        high_risk.risk_per_trade_pct = "10.01".parse().expect("dec");
        assert!(validate_trading_settings(&high_risk).is_err());

        let mut bad_daily = valid_input();
        bad_daily.daily_loss_limit_pct = "50.01".parse().expect("dec");
        assert!(validate_trading_settings(&bad_daily).is_err());

        let mut bad_leverage = valid_input();
        bad_leverage.default_leverage = 126;
        assert!(validate_trading_settings(&bad_leverage).is_err());

        let mut bad_concurrent = valid_input();
        bad_concurrent.max_concurrent_trades = 0;
        assert!(validate_trading_settings(&bad_concurrent).is_err());

        let mut bad_fomo = valid_input();
        bad_fomo.max_fomo_deviation_pct = "5.01".parse().expect("dec");
        assert!(validate_trading_settings(&bad_fomo).is_err());

        let mut bad_tp_sum = valid_input();
        bad_tp_sum.default_tp_allocations = vec!["50.00".parse().expect("dec"), "40.00".parse().expect("dec")];
        assert!(validate_trading_settings(&bad_tp_sum).is_err());

        let mut zero_tp = valid_input();
        zero_tp.default_tp_allocations = vec!["100.00".parse().expect("dec"), "0.00".parse().expect("dec")];
        assert!(validate_trading_settings(&zero_tp).is_err());

        let mut empty_tp = valid_input();
        empty_tp.default_tp_allocations = vec![];
        assert!(validate_trading_settings(&empty_tp).is_err());
    }
}
