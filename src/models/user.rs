use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, HasMany, HasOne, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{ExchangeAccount, UserTelegramIdentity, UserTradingProfile};

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: u64,
    pub name: String,
    pub email: Option<String>,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: Option<PasswordHash>,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[default]
    pub is_active: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_one]
    pub trading_profile: HasOne<Option<UserTradingProfile>>,
    #[has_one]
    pub telegram_identity: HasOne<Option<UserTelegramIdentity>>,
    #[has_many]
    pub exchange_accounts: HasMany<ExchangeAccount>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SafeUser {
    pub id: u64,
    pub name: String,
    pub email: Option<String>,
    pub is_active: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl From<&User> for SafeUser {
    fn from(user: &User) -> Self {
        Self {
            id: user.id,
            name: user.name.clone(),
            email: user.email.clone(),
            is_active: user.is_active,
            created_at: user.created_at,
            updated_at: user.updated_at,
        }
    }
}

impl From<User> for SafeUser {
    fn from(user: User) -> Self {
        Self::from(&user)
    }
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.name(),
            email: fake.unique().email(),
            email_verified_at: laravel::now(),
            password: "password",
            is_active: true,
        })
    }

    pub fn unverified(self) -> Self {
        self.state(|user, _| user.email_verified_at(None::<Timestamp>))
    }

    pub fn inactive(self) -> Self {
        self.state(|user, _| user.is_active(false))
    }

    pub fn telegram_only(self) -> Self {
        self.state(|user, _| {
            user.email(None::<String>)
                .password(None::<PasswordHash>)
                .email_verified_at(None::<Timestamp>)
        })
    }
}
