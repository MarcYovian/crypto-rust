use laravel::db;
use laravel::errors::Status;
use laravel::model::update;
use laravel::prelude::*;
use laravel::redis;
use laravel::time::Timestamp;
use rand::RngCore;
use rand::rngs::OsRng;
use serde::Serialize;
use serde_json::json;

use crate::actions::risk::record_audit_event;
use crate::models::{User, UserTelegramIdentity, UserTelegramIdentityPolicy};
use crate::services::redis_ns;

pub const LINK_TOKEN_TTL_SECS: u64 = 600;
const LINK_TOKEN_BYTES: usize = 16;
const MAX_TELEGRAM_USERNAME_CHARS: usize = 64;

#[derive(Clone, Debug, Serialize)]
pub struct TelegramIdentitySummaryDto {
    pub user_id: u64,
    pub telegram_user_id: i64,
    pub telegram_username: Option<String>,
    pub is_active: bool,
    pub linked_at: Timestamp,
}

impl From<&UserTelegramIdentity> for TelegramIdentitySummaryDto {
    fn from(identity: &UserTelegramIdentity) -> Self {
        Self {
            user_id: identity.user_id,
            telegram_user_id: identity.telegram_user_id,
            telegram_username: identity.telegram_username.clone(),
            is_active: identity.is_active,
            linked_at: identity.linked_at,
        }
    }
}

impl From<UserTelegramIdentity> for TelegramIdentitySummaryDto {
    fn from(identity: UserTelegramIdentity) -> Self {
        Self::from(&identity)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct LinkingTokenDto {
    pub token: String,
    pub expires_in_secs: u64,
}

#[derive(Debug, thiserror::Error, Status)]
pub enum TelegramActionError {
    #[error("Telegram linking token is invalid or has expired.")]
    #[status(422)]
    InvalidOrExpiredToken,

    #[error("Telegram user ID must be a positive integer.")]
    #[status(422)]
    InvalidTelegramUserId,

    #[error("This Telegram account is already linked to another user.")]
    #[status(409)]
    TelegramAlreadyBoundToAnotherUser,

    #[error("Target user account was not found or is inactive.")]
    #[status(404)]
    UserNotFoundOrInactive,
}

pub fn link_token_key(token: &str) -> String {
    redis_ns::key(&format!("tg:link:{token}"))
}

pub async fn get_identity_summary_for_user(user_id: u64) -> laravel::Result<Option<TelegramIdentitySummaryDto>> {
    Ok(UserTelegramIdentity::find(user_id)
        .await?
        .map(TelegramIdentitySummaryDto::from))
}

pub async fn generate_linking_token(user_id: u64) -> laravel::Result<LinkingTokenDto> {
    let mut bytes = [0u8; LINK_TOKEN_BYTES];
    OsRng.fill_bytes(&mut bytes);
    let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let key = link_token_key(&token);

    let () = redis::default_connection()?
        .command("SET")
        .arg(&key)
        .arg(user_id.to_string())
        .arg("EX")
        .arg(LINK_TOKEN_TTL_SECS)
        .await?;

    Ok(LinkingTokenDto {
        token,
        expires_in_secs: LINK_TOKEN_TTL_SECS,
    })
}

pub async fn consume_linking_token(
    token: &str,
    tg_user_id: i64,
    tg_chat_id: i64,
    tg_username: Option<&str>,
) -> laravel::Result<TelegramIdentitySummaryDto> {
    if tg_user_id <= 0 {
        return Err(TelegramActionError::InvalidTelegramUserId.into());
    }

    let clean_token = token.trim();
    if !is_valid_token_format(clean_token) {
        return Err(TelegramActionError::InvalidOrExpiredToken.into());
    }

    let key = link_token_key(clean_token);
    let user_id_raw: Option<String> = redis::default_connection()?
        .eval(
            r#"
            local val = redis.call("GET", KEYS[1])
            if val then
                redis.call("DEL", KEYS[1])
            end
            return val
            "#,
        )
        .key(&key)
        .await?;

    let Some(user_id_str) = user_id_raw else {
        return Err(TelegramActionError::InvalidOrExpiredToken.into());
    };
    let user_id = user_id_str
        .parse::<u64>()
        .map_err(|_| TelegramActionError::InvalidOrExpiredToken)?;

    let uid = i64::try_from(user_id).map_err(|_| laravel::Error::msg("invalid user_id"))?;
    let clean_username = normalize_username(tg_username);
    let now = laravel::now().timestamp();

    let identity = db::transaction(async |tx| {
        db::query!(tx, "SELECT id FROM users WHERE id = {uid} FOR UPDATE")
            .select_one()
            .await?;

        let Some(user) = User::find(user_id).await? else {
            return Err(TelegramActionError::UserNotFoundOrInactive.into());
        };
        if !user.is_active {
            return Err(TelegramActionError::UserNotFoundOrInactive.into());
        }

        db::query!(tx, "SELECT pg_advisory_xact_lock({tg_user_id})")
            .statement()
            .await?;

        if let Some(existing_by_tg) = UserTelegramIdentity::query()
            .filter(UserTelegramIdentity::telegram_user_id.eq(tg_user_id))
            .first()
            .await?
            && existing_by_tg.user_id != user_id
        {
            return Err(TelegramActionError::TelegramAlreadyBoundToAnotherUser.into());
        }

        let write_result = if let Some(mut current) = UserTelegramIdentity::find(user_id).await? {
            update!(current {
                telegram_user_id: tg_user_id,
                telegram_chat_id: tg_chat_id,
                telegram_username: clean_username.clone(),
                is_active: true,
                linked_at: now,
            })
            .await
            .map(|_| current)
        } else {
            UserTelegramIdentity::create()
                .user_id(user_id)
                .telegram_user_id(tg_user_id)
                .telegram_chat_id(tg_chat_id)
                .telegram_username(clean_username.clone())
                .is_active(true)
                .linked_at(now)
                .await
        };

        let saved_identity = match write_result {
            Ok(identity) => identity,
            Err(err) if db::is_unique_violation(&err) => {
                return Err(TelegramActionError::TelegramAlreadyBoundToAnotherUser.into());
            }
            Err(err) => return Err(err),
        };

        record_audit_event(
            user_id,
            None,
            None,
            "TELEGRAM_LINKED",
            json!({
                "telegram_user_id": tg_user_id,
                "telegram_chat_id": tg_chat_id,
                "telegram_username": clean_username,
                "linked_at": now,
            }),
        )
        .await?;

        Ok::<_, laravel::Error>(saved_identity)
    })
    .await?;

    Ok(TelegramIdentitySummaryDto::from(identity))
}

pub async fn unlink_telegram(user: &User) -> laravel::Result<()> {
    let identity = UserTelegramIdentity::find_or_fail(user.id).await?;
    user.authorize(UserTelegramIdentityPolicy::delete, &identity).await?;

    unlink_identity_by_user_id(user.id).await
}

pub async fn unlink_by_telegram_user_id(telegram_user_id: i64) -> laravel::Result<bool> {
    if telegram_user_id <= 0 {
        return Err(TelegramActionError::InvalidTelegramUserId.into());
    }

    let Some(identity) = UserTelegramIdentity::query()
        .filter(UserTelegramIdentity::telegram_user_id.eq(telegram_user_id))
        .first()
        .await?
    else {
        return Ok(false);
    };

    unlink_identity_by_user_id(identity.user_id).await?;
    Ok(true)
}

async fn unlink_identity_by_user_id(user_id: u64) -> laravel::Result<()> {
    let uid = i64::try_from(user_id).map_err(|_| laravel::Error::msg("invalid user_id"))?;

    db::transaction(async |tx| {
        db::query!(tx, "SELECT id FROM users WHERE id = {uid} FOR UPDATE")
            .select_one()
            .await?;

        let locked_identity = UserTelegramIdentity::find_or_fail(user_id).await?;
        let tg_user_id = locked_identity.telegram_user_id;
        let tg_chat_id = locked_identity.telegram_chat_id;
        let tg_username = locked_identity.telegram_username.clone();

        locked_identity.delete().await?;

        record_audit_event(
            user_id,
            None,
            None,
            "TELEGRAM_UNLINKED",
            json!({
                "telegram_user_id": tg_user_id,
                "telegram_chat_id": tg_chat_id,
                "telegram_username": tg_username,
            }),
        )
        .await?;

        Ok::<_, laravel::Error>(())
    })
    .await
}

fn is_valid_token_format(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 128
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn normalize_username(username: Option<&str>) -> Option<String> {
    username
        .map(str::trim)
        .map(|s| s.strip_prefix('@').unwrap_or(s))
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(s, MAX_TELEGRAM_USERNAME_CHARS))
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    input.chars().take(max_chars).collect()
}
