use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::{Instrument, LayoutIndicator, User};

#[model(table = "chart_layouts")]
pub struct ChartLayout {
    #[key]
    pub id: Uuid,
    pub user_id: u64,
    pub name: String,
    pub instrument_id: i32,
    pub timeframe: String,
    #[default]
    pub settings: serde_json::Value,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub instrument: BelongsTo<Instrument>,
    #[has_many(foreign_key = "layout_id")]
    pub indicators: HasMany<LayoutIndicator>,
}

pub struct ChartLayoutPolicy;

#[policy]
impl ChartLayoutPolicy {
    pub fn view(user: &User, layout: &ChartLayout) -> Access {
        Self::owns(user, layout)
    }

    pub fn update(user: &User, layout: &ChartLayout) -> Access {
        Self::owns(user, layout)
    }

    pub fn delete(user: &User, layout: &ChartLayout) -> Access {
        Self::owns(user, layout)
    }
}

impl ChartLayoutPolicy {
    fn owns(user: &User, layout: &ChartLayout) -> Access {
        if layout.user_id == user.id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

#[factory(ChartLayout)]
pub struct ChartLayoutFactory;

impl ChartLayoutFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<ChartLayout> {
        create!(ChartLayout {
            user: User::factory(),
            instrument: Instrument::factory(),
            name: format!("Layout {}", fake.unique().number(1000..=9999)),
            timeframe: "15m",
            settings: json!({
                "theme": "obsidian",
                "chartType": "candlestick",
                "logScale": false,
            }),
        })
    }
}
