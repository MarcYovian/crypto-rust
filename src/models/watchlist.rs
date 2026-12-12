use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::{Instrument, User};

#[model(table = "watchlists")]
pub struct Watchlist {
    #[key]
    pub id: Uuid,
    pub user_id: u64,
    pub name: String,
    #[default]
    pub color: String,
    #[default]
    pub is_default: bool,
    #[default]
    pub sort_order: i16,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many(foreign_key = "watchlist_id")]
    pub items: HasMany<WatchlistItem>,
}

pub struct WatchlistPolicy;

#[policy]
impl WatchlistPolicy {
    pub fn view(user: &User, watchlist: &Watchlist) -> Access {
        Self::owns(user, watchlist)
    }

    pub fn update(user: &User, watchlist: &Watchlist) -> Access {
        Self::owns(user, watchlist)
    }

    pub fn delete(user: &User, watchlist: &Watchlist) -> Access {
        Self::owns(user, watchlist)
    }
}

impl WatchlistPolicy {
    fn owns(user: &User, watchlist: &Watchlist) -> Access {
        if watchlist.user_id == user.id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

#[factory(Watchlist)]
pub struct WatchlistFactory;

impl WatchlistFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Watchlist> {
        create!(Watchlist {
            user: User::factory(),
            name: format!("Watchlist {}", fake.unique().number(1000..=9999)),
            color: "violet",
            is_default: false,
            sort_order: 1_i16,
        })
    }

    pub fn default_list(self) -> Self {
        self.state(|watchlist, _| {
            watchlist
                .name("Favorites")
                .color("violet")
                .is_default(true)
                .sort_order(0_i16)
        })
    }
}

#[model(table = "watchlist_items")]
pub struct WatchlistItem {
    #[key]
    pub id: Uuid,
    pub watchlist_id: Uuid,
    pub instrument_id: i32,
    #[default]
    pub sort_order: i32,
    pub created_at: Timestamp,

    #[belongs_to(foreign_key = "watchlist_id")]
    pub watchlist: BelongsTo<Watchlist>,
    #[belongs_to(foreign_key = "instrument_id")]
    pub instrument: BelongsTo<Instrument>,
}

#[factory(WatchlistItem)]
pub struct WatchlistItemFactory;

impl WatchlistItemFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<WatchlistItem> {
        create!(WatchlistItem {
            watchlist: Watchlist::factory(),
            instrument: Instrument::factory(),
            sort_order: 0_i32,
        })
    }
}
