use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::instruments::{self, InstrumentDto};
use crate::actions::layouts;
use crate::models::User;

#[laravel::query]
pub struct ChartQuery {
    #[validate(max_length(64))]
    pub symbol: Option<String>,
    pub instrument_id: Option<i32>,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<ChartQuery>,
) -> laravel::Result<Page> {
    let mut instruments = instruments::list_active(None).await?;
    let layouts = layouts::list_for_user(user.id).await?;

    let requested = resolve_requested_instrument(&query).await?;
    let initial_instrument_id = requested.as_ref().map(|inst| inst.id);

    if let Some(inst) = requested
        && !instruments.iter().any(|existing| existing.id == inst.id)
    {
        instruments.push(inst);
    }

    Ok(inertia::render(
        "Chart/Index",
        props! {
            instruments,
            layouts,
            initial_instrument_id,
        },
    ))
}

async fn resolve_requested_instrument(query: &ChartQuery) -> laravel::Result<Option<InstrumentDto>> {
    if let Some(id) = query.instrument_id {
        return instruments::find_active_by_id(id).await;
    }

    let Some(symbol) = query.symbol.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };

    if let Some(found) = instruments::find_active_by_ticker(symbol).await? {
        return Ok(Some(found));
    }

    if instruments::ensure_binance_instruments_synced(false).await? {
        return instruments::find_active_by_ticker(symbol).await;
    }

    Ok(None)
}
