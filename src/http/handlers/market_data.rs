use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::task;
use serde_json::json;

use crate::actions::{instruments, market_data};
use crate::models::User;

#[laravel::query]
pub struct MarketDataQuery {
    pub instrument_id: Option<i32>,
    #[validate(max_length(64))]
    pub symbol: Option<String>,
    pub limit: Option<i64>,
}

pub async fn index(_auth: Authenticated<User>, Query(query): Query<MarketDataQuery>) -> laravel::Result<Page> {
    let normalized_symbol = query
        .symbol
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_uppercase);

    let instruments = instruments::list_active(None).await?;

    let effective_instrument_id = query.instrument_id.or_else(|| {
        normalized_symbol.as_deref().and_then(|sym| {
            instruments
                .iter()
                .find(|inst| inst.ticker.eq_ignore_ascii_case(sym))
                .map(|inst| inst.id)
        })
    });

    let (funding_rates, open_interest, issues) = task::try_join!(
        market_data::list_funding_rates(query.instrument_id, normalized_symbol.as_deref(), query.limit),
        market_data::list_open_interest(query.instrument_id, normalized_symbol.as_deref(), query.limit),
        market_data::list_issues(effective_instrument_id, query.limit),
    )?;

    Ok(inertia::render(
        "MarketData/Index",
        props! {
            instruments => instruments,
            funding_rates => funding_rates,
            open_interest => open_interest,
            issues => issues,
            filters => json!({
                "instrument_id": query.instrument_id,
                "symbol": normalized_symbol,
            }),
        },
    ))
}
