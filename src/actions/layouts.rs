use std::collections::HashMap;

use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::validation::{Field, RuleError, ValidationRule};
use serde::Serialize;
use serde_json::json;

use crate::models::{ChartLayout, Instrument, LayoutIndicator, User};

#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct LayoutIndicatorDto {
    pub id: Uuid,
    pub layout_id: Uuid,
    pub indicator_type: String,
    pub pane_index: i16,
    pub params: serde_json::Value,
    pub style: serde_json::Value,
    pub sort_order: i16,
    pub is_visible: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChartLayoutDto {
    pub id: Uuid,
    pub user_id: u64,
    pub name: String,
    pub instrument_id: i32,
    pub timeframe: String,
    pub settings: serde_json::Value,
    pub indicators: Vec<LayoutIndicatorDto>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Debug, db::FromRow)]
struct ChartLayoutRow {
    id: Uuid,
    user_id: u64,
    name: String,
    instrument_id: i32,
    timeframe: String,
    settings: serde_json::Value,
    created_at: Timestamp,
    updated_at: Timestamp,
}

impl ChartLayoutRow {
    fn into_dto(self, indicators: Vec<LayoutIndicatorDto>) -> ChartLayoutDto {
        ChartLayoutDto {
            id: self.id,
            user_id: self.user_id,
            name: self.name,
            instrument_id: self.instrument_id,
            timeframe: self.timeframe,
            settings: self.settings,
            indicators,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

pub struct JsonObject;

impl ValidationRule for JsonObject {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match field.value {
            Some(value) if value.as_object().is_some() => Ok(()),
            _ => Err(field.reject("The :attribute field must be a JSON object.")),
        }
    }
}

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct SaveLayoutRequest {
    #[validate(required, min_length(1), max_length(100))]
    pub name: String,
    #[validate(
        required,
        exists(Instrument::id, filter = Instrument::is_active.eq(true))
    )]
    pub instrument_id: i32,
    #[validate(required, one_of("1m", "3m", "5m", "15m", "30m", "1h", "2h", "4h", "1d", "1w"))]
    pub timeframe: String,
    #[serde(default = "default_layout_settings")]
    #[validate(JsonObject)]
    pub settings: serde_json::Value,
    #[serde(default)]
    #[validate(max_items(32))]
    pub indicators: Vec<SaveLayoutIndicatorRequest>,
}

#[laravel::input]
#[derive(Debug)]
pub struct SaveLayoutIndicatorRequest {
    #[transform(uppercase)]
    #[validate(
        required,
        one_of("EMA", "SMA", "RSI", "MACD", "BB", "VWAP", "ATR", "STOCH", "SUPERTREND")
    )]
    pub indicator_type: String,
    #[serde(default)]
    #[validate(min_value(0), max_value(10))]
    pub pane_index: i16,
    #[serde(default = "default_empty_object")]
    #[validate(JsonObject)]
    pub params: serde_json::Value,
    #[serde(default = "default_empty_object")]
    #[validate(JsonObject)]
    pub style: serde_json::Value,
    #[serde(default)]
    #[validate(min_value(0))]
    pub sort_order: Option<i16>,
    #[serde(default = "default_true")]
    pub is_visible: bool,
}

fn default_layout_settings() -> serde_json::Value {
    json!({
        "theme": "obsidian",
        "chartType": "candlestick",
        "logScale": false,
    })
}

fn default_empty_object() -> serde_json::Value {
    json!({})
}

const fn default_true() -> bool {
    true
}

pub async fn list_for_user(user_id: u64) -> laravel::Result<Vec<ChartLayoutDto>> {
    let uid = user_id_to_i64(user_id)?;

    let rows = db::query!(
        "SELECT id, user_id, name, instrument_id, timeframe, settings, created_at, updated_at
         FROM chart_layouts
         WHERE user_id = {uid}
         ORDER BY updated_at DESC, id ASC"
    )
    .select_as::<ChartLayoutRow>()
    .await?;

    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let layout_ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();

    let indicators = db::query!(
        "SELECT id, layout_id, indicator_type, pane_index, params, style, sort_order, is_visible, created_at, updated_at
         FROM layout_indicators
         WHERE layout_id IN ({...layout_ids})
         ORDER BY layout_id ASC, sort_order ASC, created_at ASC, id ASC"
    )
    .select_as::<LayoutIndicatorDto>()
    .await?;

    let mut by_layout: HashMap<Uuid, Vec<LayoutIndicatorDto>> = HashMap::new();
    for indicator in indicators {
        by_layout.entry(indicator.layout_id).or_default().push(indicator);
    }

    Ok(rows
        .into_iter()
        .map(|row| {
            let indicators = by_layout.remove(&row.id).unwrap_or_default();
            row.into_dto(indicators)
        })
        .collect())
}

pub async fn find_with_indicators(layout_id: Uuid) -> laravel::Result<Option<ChartLayoutDto>> {
    let Some(row) = db::query!(
        "SELECT id, user_id, name, instrument_id, timeframe, settings, created_at, updated_at
         FROM chart_layouts
         WHERE id = {layout_id}"
    )
    .select_one_as::<ChartLayoutRow>()
    .await?
    else {
        return Ok(None);
    };

    let indicators = db::query!(
        "SELECT id, layout_id, indicator_type, pane_index, params, style, sort_order, is_visible, created_at, updated_at
         FROM layout_indicators
         WHERE layout_id = {layout_id}
         ORDER BY sort_order ASC, created_at ASC, id ASC"
    )
    .select_as::<LayoutIndicatorDto>()
    .await?;

    Ok(Some(row.into_dto(indicators)))
}

pub async fn create(user: &User, input: SaveLayoutRequest) -> laravel::Result<ChartLayoutDto> {
    let name = input.name.trim().to_owned();
    let timeframe = input.timeframe.trim().to_owned();

    let layout_id = db::transaction(async move |_tx| {
        let layout = ChartLayout::create()
            .user_id(user.id)
            .name(name)
            .instrument_id(input.instrument_id)
            .timeframe(timeframe)
            .settings(input.settings)
            .await?;

        insert_indicators(layout.id, user.id, input.indicators).await?;

        Ok::<_, laravel::Error>(layout.id)
    })
    .await?;

    find_with_indicators(layout_id).await?.or_abort(404)
}

pub async fn update(layout: ChartLayout, input: SaveLayoutRequest) -> laravel::Result<ChartLayoutDto> {
    let layout_id = layout.id;
    let user_id = layout.user_id;
    let name = input.name.trim().to_owned();
    let timeframe = input.timeframe.trim().to_owned();

    db::transaction(async move |_tx| {
        let mut current = ChartLayout::find_or_fail(layout_id).await?;

        update!(current {
            name: name,
            instrument_id: input.instrument_id,
            timeframe: timeframe,
            settings: input.settings,
        })
        .await?;

        LayoutIndicator::query()
            .filter(LayoutIndicator::layout_id.eq(layout_id))
            .delete()
            .await?;

        insert_indicators(layout_id, user_id, input.indicators).await?;

        Ok::<_, laravel::Error>(())
    })
    .await?;

    find_with_indicators(layout_id).await?.or_abort(404)
}

pub async fn delete(layout: ChartLayout) -> laravel::Result<()> {
    layout.delete().await?;

    Ok(())
}

async fn insert_indicators(
    layout_id: Uuid,
    user_id: u64,
    indicators: Vec<SaveLayoutIndicatorRequest>,
) -> laravel::Result<()> {
    for (index, indicator) in indicators.into_iter().enumerate() {
        LayoutIndicator::create()
            .layout_id(layout_id)
            .user_id(user_id)
            .indicator_type(indicator.indicator_type)
            .pane_index(indicator.pane_index)
            .params(indicator.params)
            .style(indicator.style)
            .sort_order(indicator.sort_order.unwrap_or(index as i16))
            .is_visible(indicator.is_visible)
            .await?;
    }

    Ok(())
}

fn user_id_to_i64(user_id: u64) -> laravel::Result<i64> {
    i64::try_from(user_id).map_err(|_| laravel::Error::msg("invalid user_id"))
}
