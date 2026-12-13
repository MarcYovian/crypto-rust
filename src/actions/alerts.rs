use std::str::FromStr;

use laravel::db;
use laravel::model::update;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::redis;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::validation::{Field, InputValue, RuleError, Sometimes, ValidationRule};
use rust_decimal::Decimal as RustDecimal;
use serde::Serialize;

use crate::models::{Instrument, PriceAlert, User};
use crate::services::redis_ns;

pub const ALLOWED_CONDITIONS: [&str; 3] = ["crossing_up", "crossing_down", "crossing"];
pub const ALERTS_RELOAD_CHANNEL: &str = "alerts:reload";

#[derive(Clone, Debug, Serialize)]
pub struct PriceAlertDto {
    pub id: Uuid,
    pub user_id: u64,
    pub instrument_id: i32,
    pub ticker: String,
    pub condition: String,
    pub target_price: String,
    pub message: String,
    pub is_active: bool,
    pub is_repeating: bool,
    pub notify_telegram: bool,
    pub triggered_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Debug, db::FromRow)]
struct PriceAlertRow {
    id: Uuid,
    user_id: u64,
    instrument_id: i32,
    ticker: String,
    condition: String,
    target_price: Decimal,
    message: String,
    is_active: bool,
    is_repeating: bool,
    notify_telegram: bool,
    triggered_at: Option<Timestamp>,
    created_at: Timestamp,
    updated_at: Timestamp,
}

impl PriceAlertRow {
    fn into_dto(self) -> PriceAlertDto {
        PriceAlertDto {
            id: self.id,
            user_id: self.user_id,
            instrument_id: self.instrument_id,
            ticker: self.ticker,
            condition: self.condition,
            target_price: self.target_price.normalized().to_string(),
            message: self.message,
            is_active: self.is_active,
            is_repeating: self.is_repeating,
            notify_telegram: self.notify_telegram,
            triggered_at: self.triggered_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

pub struct PositiveFiniteDecimal;

impl ValidationRule for PositiveFiniteDecimal {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let raw = match field.value {
            Some(InputValue::Number(number)) => number.as_str(),
            Some(InputValue::String(text)) => text.as_str(),
            _ => return Err(field.reject("The :attribute field must be a positive finite decimal.")),
        };

        let value = raw.parse::<Decimal>().ok();
        let rust_value = RustDecimal::from_str(raw).ok();
        let max = Decimal::from_str("99999999999999.9999999999").expect("valid maximum decimal");

        match (value, rust_value) {
            (Some(value), Some(_)) if value > Decimal::from(0) && value <= max => Ok(()),
            _ => Err(field.reject("The :attribute field must be a positive finite decimal.")),
        }
    }
}

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct CreatePriceAlertRequest {
    #[validate(
        required,
        exists(Instrument::id, filter = Instrument::is_active.eq(true))
    )]
    pub instrument_id: i32,
    #[transform(lowercase)]
    #[validate(required, one_of("crossing_up", "crossing_down", "crossing"))]
    pub condition: String,
    #[validate(bail, required, PositiveFiniteDecimal)]
    pub target_price: Decimal,
    #[validate(max_length(240))]
    pub message: Option<String>,
    pub is_active: Option<bool>,
    pub is_repeating: Option<bool>,
    pub notify_telegram: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct UpdatePriceAlertRequest {
    #[transform(lowercase)]
    #[validate(required, one_of("crossing_up", "crossing_down", "crossing"))]
    pub condition: Sometimes<String>,
    #[validate(bail, required, PositiveFiniteDecimal)]
    pub target_price: Sometimes<Decimal>,
    #[validate(max_length(240))]
    pub message: Sometimes<Option<String>>,
    #[validate(required)]
    pub is_active: Sometimes<bool>,
    #[validate(required)]
    pub is_repeating: Sometimes<bool>,
    #[validate(required)]
    pub notify_telegram: Sometimes<bool>,
}

pub async fn list_alerts(user_id: u64, instrument_id: Option<i32>) -> laravel::Result<Vec<PriceAlertDto>> {
    let uid = user_id_to_i64(user_id)?;

    let rows = match instrument_id {
        Some(instrument_id) => {
            db::query!(
                "SELECT pa.id, pa.user_id, pa.instrument_id, i.ticker, pa.condition, pa.target_price,
                        pa.message, pa.is_active, pa.is_repeating, pa.notify_telegram, pa.triggered_at,
                        pa.created_at, pa.updated_at
                 FROM price_alerts pa
                 JOIN instruments i ON i.id = pa.instrument_id
                 WHERE pa.user_id = {uid} AND pa.instrument_id = {instrument_id}
                 ORDER BY pa.created_at DESC, pa.id ASC"
            )
            .select_as::<PriceAlertRow>()
            .await?
        }
        None => {
            db::query!(
                "SELECT pa.id, pa.user_id, pa.instrument_id, i.ticker, pa.condition, pa.target_price,
                        pa.message, pa.is_active, pa.is_repeating, pa.notify_telegram, pa.triggered_at,
                        pa.created_at, pa.updated_at
                 FROM price_alerts pa
                 JOIN instruments i ON i.id = pa.instrument_id
                 WHERE pa.user_id = {uid}
                 ORDER BY pa.created_at DESC, pa.id ASC"
            )
            .select_as::<PriceAlertRow>()
            .await?
        }
    };

    Ok(rows.into_iter().map(PriceAlertRow::into_dto).collect())
}

pub async fn create_alert(user: &User, input: CreatePriceAlertRequest) -> laravel::Result<PriceAlertDto> {
    let alert = PriceAlert::create()
        .user_id(user.id)
        .instrument_id(input.instrument_id)
        .condition(input.condition)
        .target_price(input.target_price)
        .message(input.message.unwrap_or_default().trim().to_owned())
        .is_active(input.is_active.unwrap_or(true))
        .is_repeating(input.is_repeating.unwrap_or(false))
        .notify_telegram(input.notify_telegram.unwrap_or(true))
        .await?;

    publish_alerts_reload().await;

    find_dto(alert.id).await?.or_abort(404)
}

pub async fn update_alert(alert: PriceAlert, input: UpdatePriceAlertRequest) -> laravel::Result<PriceAlertDto> {
    let mut current = PriceAlert::find_or_fail(alert.id).await?;

    let condition = match input.condition {
        Sometimes::Missing => current.condition.clone(),
        Sometimes::Present(condition) => condition,
    };
    let target_price = match input.target_price {
        Sometimes::Missing => current.target_price.clone(),
        Sometimes::Present(target_price) => target_price,
    };
    let message = match input.message {
        Sometimes::Missing => current.message.clone(),
        Sometimes::Present(None) => String::new(),
        Sometimes::Present(Some(message)) => message.trim().to_owned(),
    };
    let is_active = match input.is_active {
        Sometimes::Missing => current.is_active,
        Sometimes::Present(is_active) => is_active,
    };
    let is_repeating = match input.is_repeating {
        Sometimes::Missing => current.is_repeating,
        Sometimes::Present(is_repeating) => is_repeating,
    };
    let notify_telegram = match input.notify_telegram {
        Sometimes::Missing => current.notify_telegram,
        Sometimes::Present(notify_telegram) => notify_telegram,
    };

    update!(current {
        condition: condition,
        target_price: target_price,
        message: message,
        is_active: is_active,
        is_repeating: is_repeating,
        notify_telegram: notify_telegram,
    })
    .await?;

    publish_alerts_reload().await;

    find_dto(current.id).await?.or_abort(404)
}

pub async fn delete_alert(alert: PriceAlert) -> laravel::Result<()> {
    alert.delete().await?;

    publish_alerts_reload().await;

    Ok(())
}

async fn find_dto(alert_id: Uuid) -> laravel::Result<Option<PriceAlertDto>> {
    let row = db::query!(
        "SELECT pa.id, pa.user_id, pa.instrument_id, i.ticker, pa.condition, pa.target_price,
                pa.message, pa.is_active, pa.is_repeating, pa.notify_telegram, pa.triggered_at,
                pa.created_at, pa.updated_at
         FROM price_alerts pa
         JOIN instruments i ON i.id = pa.instrument_id
         WHERE pa.id = {alert_id}"
    )
    .select_one_as::<PriceAlertRow>()
    .await?;

    Ok(row.map(PriceAlertRow::into_dto))
}

async fn publish_alerts_reload() {
    let result = match redis::default_connection() {
        Ok(connection) => {
            connection
                .publish(&redis_ns::channel(ALERTS_RELOAD_CHANNEL), "reload")
                .await
        }
        Err(err) => Err(err),
    };

    if let Err(err) = result {
        tracing::warn!(error = %err, "Failed to publish alerts reload notification");
    }
}

fn user_id_to_i64(user_id: u64) -> laravel::Result<i64> {
    i64::try_from(user_id).map_err(|_| laravel::Error::msg("invalid user_id"))
}
