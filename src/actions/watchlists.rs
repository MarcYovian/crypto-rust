use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::model::update;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::redis;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::validation::{Sometimes, invalid};
use serde::Serialize;

use crate::actions::candles;
use crate::actions::instruments::InstrumentDto;
use crate::models::{Instrument, User, Watchlist, WatchlistItem};
use crate::services::binance_market_stream::TickerSnapshot;
use crate::services::redis_ns;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchlistActionError {
    CannotDeleteDefault,
    ItemNotFound,
}

#[derive(Clone, Debug, Serialize)]
pub struct WatchlistItemDto {
    pub id: Uuid,
    pub watchlist_id: Uuid,
    pub instrument_id: i32,
    pub sort_order: i32,
    pub created_at: Timestamp,
    pub instrument: InstrumentDto,
    pub ticker_snapshot: Option<TickerSnapshot>,
}

#[derive(Clone, Debug, Serialize)]
pub struct WatchlistDto {
    pub id: Uuid,
    pub user_id: u64,
    pub name: String,
    pub color: String,
    pub is_default: bool,
    pub sort_order: i16,
    pub items: Vec<WatchlistItemDto>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Debug, db::FromRow)]
struct IdRow {
    id: i32,
}

#[derive(Debug, db::FromRow)]
struct WatchlistRow {
    id: Uuid,
    user_id: u64,
    name: String,
    color: String,
    is_default: bool,
    sort_order: i16,
    created_at: Timestamp,
    updated_at: Timestamp,
}

#[derive(Debug, db::FromRow)]
struct WatchlistItemJoinRow {
    id: Uuid,
    watchlist_id: Uuid,
    instrument_id: i32,
    sort_order: i32,
    created_at: Timestamp,
    exchange_id: i16,
    exchange_code: String,
    timezone: String,
    is_24_7: bool,
    ticker: String,
    name: String,
    asset_type: String,
    base_currency: String,
    quote_currency: String,
    price_scale: i16,
    volume_scale: i16,
    tick_size: Option<Decimal>,
    is_active: bool,
    is_streaming: bool,
    onboard_date: Option<Timestamp>,
}

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct CreateWatchlistRequest {
    #[validate(required, min_length(1), max_length(80))]
    pub name: String,
    #[serde(default = "default_watchlist_color")]
    #[validate(required, min_length(1), max_length(20))]
    pub color: String,
    #[serde(default)]
    #[validate(max_items(200))]
    pub instrument_ids: Vec<i32>,
}

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct UpdateWatchlistRequest {
    #[validate(required, min_length(1), max_length(80))]
    pub name: Sometimes<String>,
    #[validate(required, min_length(1), max_length(20))]
    pub color: Sometimes<String>,
    #[serde(default)]
    #[validate(max_items(500))]
    pub item_ids: Option<Vec<Uuid>>,
}

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct AddWatchlistItemRequest {
    #[validate(
        required,
        exists(Instrument::id, filter = Instrument::is_active.eq(true))
    )]
    pub instrument_id: i32,
}

fn default_watchlist_color() -> String {
    "violet".to_owned()
}

pub async fn list_for_user(user_id: u64) -> laravel::Result<Vec<WatchlistDto>> {
    ensure_default_watchlist(user_id).await?;

    let rows = db::query!(
        "SELECT id, user_id, name, color, is_default, sort_order, created_at, updated_at
         FROM watchlists
         WHERE user_id = {user_id}
         ORDER BY is_default DESC, sort_order ASC, created_at ASC, id ASC"
    )
    .select_as::<WatchlistRow>()
    .await?;

    hydrate_watchlists(rows).await
}

pub async fn create_watchlist(user: &User, input: CreateWatchlistRequest) -> laravel::Result<WatchlistDto> {
    let name = input.name.trim().to_owned();
    let color = input.color.trim().to_owned();
    let user_id = user.id;

    let mut seen = HashSet::new();
    let unique_ids: Vec<i32> = input.instrument_ids.into_iter().filter(|id| seen.insert(*id)).collect();

    if !unique_ids.is_empty() {
        let found: Vec<IdRow> =
            db::query!("SELECT id FROM instruments WHERE id IN ({...unique_ids}) AND is_active = TRUE")
                .select_as::<IdRow>()
                .await?;

        if found.len() != unique_ids.len() {
            invalid!(instrument_ids => "One or more selected instruments are invalid or inactive.");
        }
    }

    let watchlist_id = db::transaction(async move |_tx| {
        if !unique_ids.is_empty() {
            let cap = candles::max_streaming_instruments();
            let active = candles::active_streaming_count().await?;
            let remaining_slots = (cap - active).max(0) as usize;
            if remaining_slots > 0 {
                let non_streaming: Vec<IdRow> = db::query!(
                    "SELECT id FROM instruments
                     WHERE id IN ({...unique_ids}) AND is_streaming = FALSE
                     ORDER BY id ASC"
                )
                .select_as::<IdRow>()
                .await?;
                let to_activate: Vec<i32> = non_streaming
                    .into_iter()
                    .take(remaining_slots)
                    .map(|row| row.id)
                    .collect();
                if !to_activate.is_empty() {
                    update!(Instrument::query().filter(
                        Instrument::id.is_in(to_activate) & Instrument::is_streaming.eq(false)
                    ) {
                        is_streaming: true,
                    })
                    .await?;
                }
            } else {
                tracing::warn!(
                    active_streaming = active,
                    cap,
                    "Skipping watchlist is_streaming activation because active stream cap is reached"
                );
            }
        }

        let next_sort: i16 =
            db::query!("SELECT (COALESCE(MAX(sort_order), 0) + 1)::smallint FROM watchlists WHERE user_id = {user_id}")
                .scalar::<i16>()
                .await?
                .unwrap_or(1);

        let watchlist = Watchlist::create()
            .user_id(user_id)
            .name(name)
            .color(color)
            .is_default(false)
            .sort_order(next_sort)
            .await?;

        for (idx, instrument_id) in unique_ids.into_iter().enumerate() {
            WatchlistItem::create()
                .watchlist_id(watchlist.id)
                .instrument_id(instrument_id)
                .sort_order(idx as i32)
                .await?;
        }

        Ok::<_, laravel::Error>(watchlist.id)
    })
    .await?;

    find_hydrated(watchlist_id).await?.or_abort(404)
}

pub async fn update_watchlist(watchlist: Watchlist, input: UpdateWatchlistRequest) -> laravel::Result<WatchlistDto> {
    let watchlist_id = watchlist.id;
    let new_name = match input.name {
        Sometimes::Present(value) => Some(value.trim().to_owned()),
        Sometimes::Missing => None,
    };
    let new_color = match input.color {
        Sometimes::Present(value) => Some(value.trim().to_owned()),
        Sometimes::Missing => None,
    };
    let ordered_item_ids = input.item_ids;

    if let Some(ref ids) = ordered_item_ids {
        let mut seen = HashSet::with_capacity(ids.len());
        if !ids.iter().all(|id| seen.insert(*id)) {
            invalid!(item_ids => "Duplicate item IDs are not allowed.");
        }

        if !ids.is_empty() {
            let owned_count: i64 = db::query!(
                "SELECT COUNT(*)::bigint FROM watchlist_items
                 WHERE watchlist_id = {watchlist_id} AND id IN ({...ids})"
            )
            .scalar::<i64>()
            .await?
            .unwrap_or(0);

            if owned_count as usize != ids.len() {
                invalid!(item_ids => "One or more items do not belong to this watchlist.");
            }
        }
    }

    db::transaction(async move |_tx| {
        let mut current = Watchlist::find_or_fail(watchlist_id).await?;
        let name = new_name.unwrap_or_else(|| current.name.clone());
        let color = new_color.unwrap_or_else(|| current.color.clone());

        update!(current {
            name: name,
            color: color,
        })
        .await?;

        if let Some(ids) = ordered_item_ids {
            for (idx, item_id) in ids.into_iter().enumerate() {
                let sort_order = idx as i32;
                update!(WatchlistItem::query().filter(
                    WatchlistItem::id.eq(item_id) & WatchlistItem::watchlist_id.eq(watchlist_id)
                ) {
                    sort_order: sort_order,
                })
                .await?;
            }
        }

        Ok::<_, laravel::Error>(())
    })
    .await?;

    find_hydrated(watchlist_id).await?.or_abort(404)
}

pub async fn delete_watchlist(watchlist: Watchlist) -> laravel::Result<Result<(), WatchlistActionError>> {
    if watchlist.is_default {
        return Ok(Err(WatchlistActionError::CannotDeleteDefault));
    }

    watchlist.delete().await?;
    Ok(Ok(()))
}

pub async fn add_item(watchlist: Watchlist, instrument_id: i32) -> laravel::Result<WatchlistDto> {
    let watchlist_id = watchlist.id;

    db::transaction(async move |_tx| {
        let cap = candles::max_streaming_instruments();
        let active = candles::active_streaming_count().await?;
        if active < cap {
            update!(Instrument::query().filter(
                Instrument::id.eq(instrument_id) & Instrument::is_streaming.eq(false)
            ) {
                is_streaming: true,
            })
            .await?;
        } else {
            tracing::warn!(
                instrument_id,
                active_streaming = active,
                cap,
                "Skipping watchlist item is_streaming activation because active stream cap is reached"
            );
        }

        let existing: Option<Uuid> = db::query!(
            "SELECT id FROM watchlist_items
             WHERE watchlist_id = {watchlist_id} AND instrument_id = {instrument_id}"
        )
        .scalar::<Uuid>()
        .await?;

        if existing.is_none() {
            let next_sort: i32 = db::query!(
                "SELECT (COALESCE(MAX(sort_order), -1) + 1)::integer
                 FROM watchlist_items
                 WHERE watchlist_id = {watchlist_id}"
            )
            .scalar::<i32>()
            .await?
            .unwrap_or(0);

            WatchlistItem::create()
                .watchlist_id(watchlist_id)
                .instrument_id(instrument_id)
                .sort_order(next_sort)
                .await?;
        }

        Ok::<_, laravel::Error>(())
    })
    .await?;

    find_hydrated(watchlist_id).await?.or_abort(404)
}

pub async fn remove_item(
    watchlist: Watchlist,
    instrument_id: i32,
) -> laravel::Result<Result<WatchlistDto, WatchlistActionError>> {
    let watchlist_id = watchlist.id;

    let deleted = WatchlistItem::query()
        .filter(WatchlistItem::watchlist_id.eq(watchlist_id))
        .filter(WatchlistItem::instrument_id.eq(instrument_id))
        .delete()
        .await?;

    if deleted == 0 {
        return Ok(Err(WatchlistActionError::ItemNotFound));
    }

    let dto = find_hydrated(watchlist_id).await?.or_abort(404)?;
    Ok(Ok(dto))
}

async fn ensure_default_watchlist(user_id: u64) -> laravel::Result<()> {
    let count = Watchlist::query()
        .filter(Watchlist::user_id.eq(user_id))
        .count()
        .await?;

    if count > 0 {
        return Ok(());
    }

    let lock_key = user_id as i64;
    db::transaction(async move |_tx| {
        db::query!("SELECT pg_advisory_xact_lock({lock_key})")
            .select_one()
            .await?;

        let count_in_tx = Watchlist::query()
            .filter(Watchlist::user_id.eq(user_id))
            .count()
            .await?;

        if count_in_tx > 0 {
            return Ok::<_, laravel::Error>(());
        }

        let watchlist = Watchlist::create()
            .user_id(user_id)
            .name("Favorites".to_owned())
            .color("violet".to_owned())
            .is_default(true)
            .sort_order(0_i16)
            .await?;

        let streaming_rows: Vec<IdRow> = db::query!(
            "SELECT id FROM instruments
             WHERE is_active = TRUE AND is_streaming = TRUE
             ORDER BY id ASC"
        )
        .select_as::<IdRow>()
        .await?;

        for (idx, row) in streaming_rows.into_iter().enumerate() {
            WatchlistItem::create()
                .watchlist_id(watchlist.id)
                .instrument_id(row.id)
                .sort_order(idx as i32)
                .await?;
        }

        Ok::<_, laravel::Error>(())
    })
    .await
}

async fn find_hydrated(watchlist_id: Uuid) -> laravel::Result<Option<WatchlistDto>> {
    let Some(row) = db::query!(
        "SELECT id, user_id, name, color, is_default, sort_order, created_at, updated_at
         FROM watchlists
         WHERE id = {watchlist_id}"
    )
    .select_one_as::<WatchlistRow>()
    .await?
    else {
        return Ok(None);
    };

    let mut list = hydrate_watchlists(vec![row]).await?;
    Ok(list.pop())
}

async fn hydrate_watchlists(rows: Vec<WatchlistRow>) -> laravel::Result<Vec<WatchlistDto>> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let watchlist_ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let item_rows = db::query!(
        "SELECT
            wi.id,
            wi.watchlist_id,
            wi.instrument_id,
            wi.sort_order,
            wi.created_at,
            i.exchange_id,
            e.code AS exchange_code,
            e.timezone,
            e.is_24_7,
            i.ticker,
            i.name,
            i.asset_type,
            i.base_currency,
            i.quote_currency,
            i.price_scale,
            i.volume_scale,
            i.tick_size,
            i.is_active,
            i.is_streaming,
            i.onboard_date
         FROM watchlist_items wi
         JOIN instruments i ON i.id = wi.instrument_id
         JOIN exchanges e ON e.id = i.exchange_id
         WHERE wi.watchlist_id IN ({...watchlist_ids})
         ORDER BY wi.watchlist_id ASC, wi.sort_order ASC, wi.created_at ASC, wi.id ASC"
    )
    .select_as::<WatchlistItemJoinRow>()
    .await?;

    let mut unique_tickers: Vec<String> = Vec::new();
    let mut seen_tickers = HashSet::new();
    for item in &item_rows {
        let upper = item.ticker.to_ascii_uppercase();
        if seen_tickers.insert(upper.clone()) {
            unique_tickers.push(upper);
        }
    }

    let snapshots = fetch_ticker_snapshots(&unique_tickers).await?;

    let mut items_by_watchlist: HashMap<Uuid, Vec<WatchlistItemDto>> = HashMap::new();
    for row in item_rows {
        let ticker_upper = row.ticker.to_ascii_uppercase();
        let snapshot = snapshots.get(&ticker_upper).cloned();
        let dto = WatchlistItemDto {
            id: row.id,
            watchlist_id: row.watchlist_id,
            instrument_id: row.instrument_id,
            sort_order: row.sort_order,
            created_at: row.created_at,
            instrument: InstrumentDto {
                id: row.instrument_id,
                exchange_id: row.exchange_id,
                exchange_code: row.exchange_code,
                timezone: row.timezone,
                is_24_7: row.is_24_7,
                ticker: row.ticker,
                name: row.name,
                asset_type: row.asset_type,
                base_currency: row.base_currency,
                quote_currency: row.quote_currency,
                price_scale: row.price_scale,
                volume_scale: row.volume_scale,
                tick_size: row.tick_size,
                is_active: row.is_active,
                is_streaming: row.is_streaming,
                onboard_date: row.onboard_date,
            },
            ticker_snapshot: snapshot,
        };
        items_by_watchlist.entry(row.watchlist_id).or_default().push(dto);
    }

    Ok(rows
        .into_iter()
        .map(|row| WatchlistDto {
            id: row.id,
            user_id: row.user_id,
            name: row.name,
            color: row.color,
            is_default: row.is_default,
            sort_order: row.sort_order,
            items: items_by_watchlist.remove(&row.id).unwrap_or_default(),
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
        .collect())
}

async fn fetch_ticker_snapshots(tickers: &[String]) -> laravel::Result<HashMap<String, TickerSnapshot>> {
    let mut map = HashMap::new();
    if tickers.is_empty() {
        return Ok(map);
    }

    let keys: Vec<String> = tickers.iter().map(|t| redis_ns::key(&format!("ticker:{t}"))).collect();
    let values: Vec<Option<String>> = redis::default_connection()?
        .pipeline(|pipe| {
            for key in &keys {
                pipe.get(key);
            }
        })
        .await?;

    for (ticker, raw) in tickers.iter().zip(values) {
        if let Some(json) = raw
            && let Ok(snapshot) = serde_json::from_str::<TickerSnapshot>(&json)
        {
            map.insert(ticker.clone(), snapshot);
        }
    }

    Ok(map)
}
