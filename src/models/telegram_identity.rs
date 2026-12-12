use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::User;

#[model(table = "user_telegram_identities")]
pub struct UserTelegramIdentity {
    #[key]
    pub user_id: u64,
    pub telegram_user_id: i64,
    pub telegram_chat_id: i64,
    pub telegram_username: Option<String>,
    #[default]
    pub is_active: bool,
    #[default]
    pub linked_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct UserTelegramIdentityPolicy;

#[policy]
impl UserTelegramIdentityPolicy {
    pub fn view(user: &User, identity: &UserTelegramIdentity) -> Access {
        Self::owns(user, identity)
    }

    pub fn update(user: &User, identity: &UserTelegramIdentity) -> Access {
        Self::owns(user, identity)
    }

    pub fn delete(user: &User, identity: &UserTelegramIdentity) -> Access {
        Self::owns(user, identity)
    }
}

impl UserTelegramIdentityPolicy {
    fn owns(user: &User, identity: &UserTelegramIdentity) -> Access {
        if identity.user_id == user.id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

#[factory(UserTelegramIdentity)]
pub struct UserTelegramIdentityFactory;

impl UserTelegramIdentityFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<UserTelegramIdentity> {
        let tg_id = fake.unique().number(100_000_i64..=999_999_999_i64);

        create!(UserTelegramIdentity {
            user: User::factory(),
            telegram_user_id: tg_id,
            telegram_chat_id: tg_id,
            telegram_username: Some(format!("trader_{tg_id}")),
            is_active: true,
            linked_at: laravel::now(),
        })
    }

    pub fn inactive(self) -> Self {
        self.state(|identity, _| identity.is_active(false))
    }
}
