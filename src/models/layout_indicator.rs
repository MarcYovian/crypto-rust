use laravel::model::{BelongsTo, Draft, Faker, Hooks, IntoCreate, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::{ChartLayout, User};

#[model(table = "layout_indicators", hooks)]
pub struct LayoutIndicator {
    #[key]
    pub id: Uuid,
    pub layout_id: Uuid,
    pub user_id: u64,
    pub indicator_type: String,
    #[default]
    pub pane_index: i16,
    #[default]
    pub params: serde_json::Value,
    #[default]
    pub style: serde_json::Value,
    #[default]
    pub sort_order: i16,
    #[default]
    pub is_visible: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "layout_id")]
    pub layout: BelongsTo<ChartLayout>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl Hooks for LayoutIndicator {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        if draft.get(LayoutIndicator::user_id).copied().unwrap_or(0) == 0
            && let Some(&layout_id) = draft.get(LayoutIndicator::layout_id)
            && let Some(layout) = ChartLayout::find(layout_id).await?
        {
            draft.set(LayoutIndicator::user_id, layout.user_id);
        }

        Ok(())
    }
}

#[factory(LayoutIndicator)]
pub struct LayoutIndicatorFactory;

impl LayoutIndicatorFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<LayoutIndicator> {
        create!(LayoutIndicator {
            layout: ChartLayout::factory(),
            user_id: 0_u64,
            indicator_type: "EMA",
            pane_index: 0_i16,
            params: json!({"period": 21}),
            style: json!({"color": "#f59e0b"}),
            sort_order: 0_i16,
            is_visible: true,
        })
    }

    pub fn for_layout(self, layout: &ChartLayout) -> Self {
        let layout_id = layout.id;
        let user_id = layout.user_id;

        self.state(move |indicator, _| indicator.layout_id(layout_id).user_id(user_id))
    }
}
