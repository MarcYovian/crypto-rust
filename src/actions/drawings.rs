use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::validation::{Field, InputValue, RuleError, Sometimes, ValidationRule};
use serde::Serialize;
use serde_json::json;

use crate::actions::layouts::JsonObject;
use crate::models::{ChartDrawing, ChartLayout, ChartLayoutPolicy, Instrument, User};

pub const ALLOWED_TOOL_TYPES: [&str; 9] = [
    "trendline",
    "ray",
    "hline",
    "vline",
    "fib_retracement",
    "rectangle",
    "long_position",
    "short_position",
    "text",
];

#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct ChartDrawingDto {
    pub id: Uuid,
    pub user_id: u64,
    pub layout_id: Option<Uuid>,
    pub instrument_id: i32,
    pub tool_type: String,
    pub points: serde_json::Value,
    pub style: serde_json::Value,
    pub is_locked: bool,
    pub is_visible: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl From<ChartDrawing> for ChartDrawingDto {
    fn from(drawing: ChartDrawing) -> Self {
        Self {
            id: drawing.id,
            user_id: drawing.user_id,
            layout_id: drawing.layout_id,
            instrument_id: drawing.instrument_id,
            tool_type: drawing.tool_type,
            points: drawing.points,
            style: drawing.style,
            is_locked: drawing.is_locked,
            is_visible: drawing.is_visible,
            created_at: drawing.created_at,
            updated_at: drawing.updated_at,
        }
    }
}

#[laravel::input]
#[derive(Clone, Debug, Serialize)]
pub struct DrawingPointInput {
    #[validate(required, min_value(1))]
    pub time: i64,
    #[validate(required, FiniteNumber)]
    pub price: f64,
}

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct CreateDrawingRequest {
    #[validate(
        required,
        exists(Instrument::id, filter = Instrument::is_active.eq(true))
    )]
    pub instrument_id: i32,
    pub layout_id: Option<Uuid>,
    #[validate(required, AllowedToolType)]
    pub tool_type: String,
    #[validate(required, min_items(1), max_items(10))]
    pub points: Vec<DrawingPointInput>,
    #[validate(JsonObject)]
    pub style: Option<serde_json::Value>,
    pub is_locked: Option<bool>,
    pub is_visible: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct UpdateDrawingRequest {
    #[validate(min_items(1), max_items(10))]
    pub points: Sometimes<Vec<DrawingPointInput>>,
    #[validate(JsonObject)]
    pub style: Sometimes<serde_json::Value>,
    pub is_locked: Sometimes<bool>,
    pub is_visible: Sometimes<bool>,
}

pub struct FiniteNumber;

impl ValidationRule for FiniteNumber {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let is_finite = match field.value {
            Some(InputValue::Number(number)) => number.as_f64().is_some_and(f64::is_finite),
            Some(InputValue::String(text)) => text.parse::<f64>().is_ok_and(f64::is_finite),
            _ => false,
        };

        if is_finite {
            Ok(())
        } else {
            Err(field.reject("The :attribute field must be a finite number."))
        }
    }
}

pub struct AllowedToolType;

impl ValidationRule for AllowedToolType {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match field.value.and_then(InputValue::as_str) {
            Some(value) if ALLOWED_TOOL_TYPES.contains(&value) => Ok(()),
            _ => Err(field.reject("The :attribute field must be a supported drawing tool.")),
        }
    }
}

pub async fn list_drawings(
    user_id: u64,
    instrument_id: i32,
    layout_id: Option<Uuid>,
) -> laravel::Result<Vec<ChartDrawingDto>> {
    let uid = user_id_to_i64(user_id)?;

    let drawings = match layout_id {
        Some(lid) => {
            db::query!(
                "SELECT id, user_id, layout_id, instrument_id, tool_type, points, style, is_locked, is_visible, created_at, updated_at
                 FROM chart_drawings
                 WHERE user_id = {uid} AND instrument_id = {instrument_id} AND layout_id = {lid}
                 ORDER BY created_at ASC, id ASC"
            )
            .select_as::<ChartDrawingDto>()
            .await?
        }
        None => {
            db::query!(
                "SELECT id, user_id, layout_id, instrument_id, tool_type, points, style, is_locked, is_visible, created_at, updated_at
                 FROM chart_drawings
                 WHERE user_id = {uid} AND instrument_id = {instrument_id} AND layout_id IS NULL
                 ORDER BY created_at ASC, id ASC"
            )
            .select_as::<ChartDrawingDto>()
            .await?
        }
    };

    Ok(drawings)
}

pub async fn create_drawing(user: &User, input: CreateDrawingRequest) -> laravel::Result<ChartDrawingDto> {
    if let Some(layout_id) = input.layout_id {
        let layout = ChartLayout::find_or_fail(layout_id).await?;
        user.authorize(ChartLayoutPolicy::view, &layout).await?;
    }

    let points = serde_json::to_value(&input.points)?;
    let style = input.style.unwrap_or_else(|| json!({}));

    let drawing = ChartDrawing::create()
        .user_id(user.id)
        .layout_id(input.layout_id)
        .instrument_id(input.instrument_id)
        .tool_type(input.tool_type)
        .points(points)
        .style(style)
        .is_locked(input.is_locked.unwrap_or(false))
        .is_visible(input.is_visible.unwrap_or(true))
        .await?;

    Ok(ChartDrawingDto::from(drawing))
}

pub async fn update_drawing(drawing: ChartDrawing, input: UpdateDrawingRequest) -> laravel::Result<ChartDrawingDto> {
    let mut current = ChartDrawing::find_or_fail(drawing.id).await?;

    let points = match input.points {
        Sometimes::Present(points) => Some(serde_json::to_value(&points)?),
        Sometimes::Missing => None,
    };
    let style = match input.style {
        Sometimes::Present(style) => Some(style),
        Sometimes::Missing => None,
    };
    let is_locked = match input.is_locked {
        Sometimes::Present(is_locked) => Some(is_locked),
        Sometimes::Missing => None,
    };
    let is_visible = match input.is_visible {
        Sometimes::Present(is_visible) => Some(is_visible),
        Sometimes::Missing => None,
    };

    let points = points.unwrap_or_else(|| current.points.clone());
    let style = style.unwrap_or_else(|| current.style.clone());
    let is_locked = is_locked.unwrap_or(current.is_locked);
    let is_visible = is_visible.unwrap_or(current.is_visible);

    update!(current {
        points: points,
        style: style,
        is_locked: is_locked,
        is_visible: is_visible,
    })
    .await?;

    Ok(ChartDrawingDto::from(current))
}

pub async fn delete_drawing(drawing: ChartDrawing) -> laravel::Result<()> {
    drawing.delete().await?;

    Ok(())
}

pub async fn clear_drawings(user_id: u64, instrument_id: i32, layout_id: Option<Uuid>) -> laravel::Result<u64> {
    let uid = user_id_to_i64(user_id)?;

    match layout_id {
        Some(lid) => {
            db::query!(
                "DELETE FROM chart_drawings
                 WHERE user_id = {uid} AND instrument_id = {instrument_id} AND layout_id = {lid}"
            )
            .delete()
            .await
        }
        None => {
            db::query!(
                "DELETE FROM chart_drawings
                 WHERE user_id = {uid} AND instrument_id = {instrument_id} AND layout_id IS NULL"
            )
            .delete()
            .await
        }
    }
}

fn user_id_to_i64(user_id: u64) -> laravel::Result<i64> {
    i64::try_from(user_id).map_err(|_| laravel::Error::msg("invalid user_id"))
}
