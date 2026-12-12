use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::{ChartLayout, Instrument, User};

#[model(table = "chart_drawings")]
pub struct ChartDrawing {
    #[key]
    pub id: Uuid,
    pub user_id: u64,
    pub layout_id: Option<Uuid>,
    pub instrument_id: i32,
    pub tool_type: String,
    pub points: serde_json::Value,
    #[default]
    pub style: serde_json::Value,
    pub is_locked: bool,
    pub is_visible: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "layout_id")]
    pub layout: BelongsTo<Option<ChartLayout>>,
    #[belongs_to]
    pub instrument: BelongsTo<Instrument>,
}

pub struct ChartDrawingPolicy;

#[policy]
impl ChartDrawingPolicy {
    pub fn view(user: &User, drawing: &ChartDrawing) -> Access {
        Self::owns(user, drawing)
    }

    pub fn update(user: &User, drawing: &ChartDrawing) -> Access {
        Self::owns(user, drawing)
    }

    pub fn delete(user: &User, drawing: &ChartDrawing) -> Access {
        Self::owns(user, drawing)
    }
}

impl ChartDrawingPolicy {
    fn owns(user: &User, drawing: &ChartDrawing) -> Access {
        if drawing.user_id == user.id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

#[factory(ChartDrawing)]
pub struct ChartDrawingFactory;

impl ChartDrawingFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<ChartDrawing> {
        create!(ChartDrawing {
            user: User::factory(),
            layout_id: None::<Uuid>,
            instrument: Instrument::factory(),
            tool_type: "trendline",
            points: json!([
                { "time": 1_700_000_000_i64, "price": 95000.0 },
                { "time": 1_700_003_600_i64, "price": 96000.0 }
            ]),
            style: json!({ "color": "#38bdf8", "lineWidth": 2 }),
            is_locked: false,
            is_visible: true,
        })
    }
}
