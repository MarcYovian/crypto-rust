use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::Valid;
use serde_json::json;

use crate::actions::watchlists::{
    self, AddWatchlistItemRequest, CreateWatchlistRequest, UpdateWatchlistRequest, WatchlistActionError,
};
use crate::http::envelope::ApiResponse;
use crate::http::middleware::TraceId;
use crate::models::{User, Watchlist, WatchlistPolicy};

pub async fn index(Authenticated(user): Authenticated<User>, trace_id: TraceId) -> laravel::Result<Response> {
    let watchlists = watchlists::list_for_user(user.id).await?;

    Ok(ApiResponse::ok(
        json!({
            "watchlists": watchlists,
        }),
        trace_id.0,
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    trace_id: TraceId,
    Valid(form): Valid<CreateWatchlistRequest>,
) -> laravel::Result<Response> {
    let watchlist = watchlists::create_watchlist(&user, form).await?;

    Ok(ApiResponse::created(
        json!({
            "watchlist": watchlist,
        }),
        trace_id.0,
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
    Valid(form): Valid<UpdateWatchlistRequest>,
) -> laravel::Result<Response> {
    let watchlist = Watchlist::find_or_fail(id).await?;
    user.authorize(WatchlistPolicy::update, &watchlist).await?;

    let watchlist = watchlists::update_watchlist(watchlist, form).await?;

    Ok(ApiResponse::ok(
        json!({
            "watchlist": watchlist,
        }),
        trace_id.0,
    ))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    let watchlist = Watchlist::find_or_fail(id).await?;
    user.authorize(WatchlistPolicy::delete, &watchlist).await?;

    match watchlists::delete_watchlist(watchlist).await? {
        Ok(()) => Ok(ApiResponse::ok(
            json!({
                "deleted": true,
                "id": id,
            }),
            trace_id.0,
        )),
        Err(WatchlistActionError::CannotDeleteDefault) => Ok(ApiResponse::error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "CANNOT_DELETE_DEFAULT_WATCHLIST",
            "The default watchlist cannot be deleted.",
            vec![],
            trace_id.0,
        )),
        Err(WatchlistActionError::ItemNotFound) => unreachable!(),
    }
}

pub async fn store_item(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<Uuid>,
    trace_id: TraceId,
    Valid(form): Valid<AddWatchlistItemRequest>,
) -> laravel::Result<Response> {
    let watchlist = Watchlist::find_or_fail(id).await?;
    user.authorize(WatchlistPolicy::update, &watchlist).await?;

    let watchlist = watchlists::add_item(watchlist, form.instrument_id).await?;

    Ok(ApiResponse::created(
        json!({
            "watchlist": watchlist,
        }),
        trace_id.0,
    ))
}

pub async fn destroy_item(
    Authenticated(user): Authenticated<User>,
    Params((id, instrument_id)): Params<(Uuid, i32)>,
    trace_id: TraceId,
) -> laravel::Result<Response> {
    let watchlist = Watchlist::find_or_fail(id).await?;
    user.authorize(WatchlistPolicy::update, &watchlist).await?;

    match watchlists::remove_item(watchlist, instrument_id).await? {
        Ok(watchlist) => Ok(ApiResponse::ok(
            json!({
                "deleted": true,
                "watchlist_id": id,
                "instrument_id": instrument_id,
                "watchlist": watchlist,
            }),
            trace_id.0,
        )),
        Err(WatchlistActionError::ItemNotFound) => Ok(ApiResponse::error(
            StatusCode::NOT_FOUND,
            "WATCHLIST_ITEM_NOT_FOUND",
            "Instrument is not in this watchlist.",
            vec![],
            trace_id.0,
        )),
        Err(WatchlistActionError::CannotDeleteDefault) => unreachable!(),
    }
}
