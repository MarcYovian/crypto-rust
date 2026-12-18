use app::actions::telegram_bot;
use app::config::services::Telegram as TelegramConfig;
use app::jobs::ProcessTelegramUpdate;
use app::models::{
    ExchangeAccount, ExchangeCredentialSecret, Signal, Trade, TradeEvent, User, UserTelegramIdentity,
    UserTelegramIdentityPolicy, UserTradingProfile,
};
use app::services::redis_ns;
use app::services::telegram as telegram_service;
use app::testing::TEST_TELEGRAM_WEBHOOK_SECRET;
use laravel::auth::Access;
use laravel::db;
use laravel::redis;
use laravel::testing::prelude::*;
use rand::RngCore;
use rand::rngs::OsRng;

fn unique_update_id() -> i64 {
    let mut bytes = [0u8; 8];
    OsRng.fill_bytes(&mut bytes);
    let raw = i64::from_le_bytes(bytes) & i64::MAX;
    raw.max(1)
}

fn unique_tg_id() -> i64 {
    let mut bytes = [0u8; 4];
    OsRng.fill_bytes(&mut bytes);
    i64::from(u32::from_le_bytes(bytes) | 0x0100_0000)
}

fn telegram_message_payload(
    update_id: i64,
    tg_user_id: i64,
    chat_id: i64,
    username: Option<&str>,
    first_name: Option<&str>,
    text: &str,
) -> serde_json::Value {
    json!({
        "update_id": update_id,
        "message": {
            "message_id": 1,
            "from": {
                "id": tg_user_id,
                "is_bot": false,
                "first_name": first_name,
                "username": username,
            },
            "chat": {
                "id": chat_id,
                "type": "private",
            },
            "date": 1_764_880_000,
            "text": text,
        }
    })
}

fn telegram_callback_payload(
    update_id: i64,
    callback_id: &str,
    tg_user_id: i64,
    chat_id: i64,
    data: &str,
) -> serde_json::Value {
    json!({
        "update_id": update_id,
        "callback_query": {
            "id": callback_id,
            "from": { "id": tg_user_id, "is_bot": false, "username": "callback_user" },
            "message": { "message_id": 77, "chat": { "id": chat_id, "type": "private" } },
            "data": data,
        }
    })
}

fn empty_webhook_secret_app() -> Application {
    app::testing::configure()
        .with_env("TELEGRAM_WEBHOOK_SECRET", "")
        .create()
}

#[laravel::test]
async fn telegram_linking_routes_require_authentication(app: Application) -> laravel::Result<()> {
    app.post("/api/v1/users/telegram/link-token").await.assert_status(401);
    app.delete("/api/v1/users/telegram").await.assert_status(401);

    app.post("/profile/telegram/link-token")
        .await
        .assert_redirect_to("/login");
    app.delete("/profile/telegram").await.assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn webhook_rejects_missing_or_invalid_secret_with_401(app: Application) -> laravel::Result<()> {
    let tg_id = unique_tg_id();
    let payload = telegram_message_payload(
        unique_update_id(),
        tg_id,
        tg_id,
        Some("unauthorized_user"),
        Some("Eve"),
        "/start",
    );

    app.post("/api/v1/webhooks/telegram")
        .header("x-trace-id", "trace-tg-missing-secret")
        .json(payload.clone())
        .await
        .assert_status(401)
        .assert_header("x-trace-id", "trace-tg-missing-secret")
        .assert_json_path("success", false)
        .assert_json_path("error.code", "UNAUTHORIZED");

    app.post("/api/v1/webhooks/telegram")
        .header("x-telegram-bot-api-secret-token", "wrong-secret-value")
        .header("x-trace-id", "trace-tg-wrong-secret")
        .json(payload)
        .await
        .assert_status(401)
        .assert_header("x-trace-id", "trace-tg-wrong-secret")
        .assert_json_path("success", false)
        .assert_json_path("error.code", "UNAUTHORIZED");

    assert_eq!(User::query().count().await?, 0);
    assert_eq!(UserTelegramIdentity::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = empty_webhook_secret_app)]
async fn webhook_fails_closed_when_secret_is_unconfigured(app: Application) -> laravel::Result<()> {
    let tg_id = unique_tg_id();
    let payload = telegram_message_payload(unique_update_id(), tg_id, tg_id, Some("eve"), Some("Eve"), "/start");

    app.post("/api/v1/webhooks/telegram")
        .header("x-telegram-bot-api-secret-token", "")
        .json(payload)
        .await
        .assert_status(401)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "UNAUTHORIZED");

    Ok(())
}

#[laravel::test]
async fn webhook_acks_fast_queues_update_and_ignores_replays(app: Application) -> laravel::Result<()> {
    let update_id = unique_update_id();
    let tg_user_id = unique_tg_id();
    let chat_id = tg_user_id + 1000;

    app.post("/api/v1/webhooks/telegram")
        .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
        .header("x-trace-id", "trace-tg-queued")
        .json(telegram_message_payload(
            update_id,
            tg_user_id,
            chat_id,
            Some("zero_slash"),
            Some("Zero"),
            "/start",
        ))
        .await
        .assert_status(200)
        .assert_header("x-trace-id", "trace-tg-queued")
        .assert_json_path("success", true)
        .assert_json_path("data.status", "QUEUED");

    // The zero-slash /start auto-provisions a tenant (sync queue runs the job inline in tests).
    let identity = UserTelegramIdentity::query()
        .filter(UserTelegramIdentity::telegram_user_id.eq(tg_user_id))
        .first()
        .await?
        .expect("identity provisioned");
    assert_eq!(identity.telegram_chat_id, chat_id);
    assert_eq!(
        UserTradingProfile::query()
            .filter(UserTradingProfile::user_id.eq(identity.user_id))
            .count()
            .await?,
        1
    );

    // Replaying the same update_id is acknowledged but not processed.
    app.post("/api/v1/webhooks/telegram")
        .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
        .header("x-trace-id", "trace-tg-replay")
        .json(telegram_message_payload(
            update_id,
            tg_user_id,
            chat_id,
            Some("zero_slash"),
            Some("Zero"),
            "/start",
        ))
        .await
        .assert_status(200)
        .assert_json_path("data.status", "DUPLICATE_IGNORED");

    assert_eq!(
        UserTelegramIdentity::query()
            .filter(UserTelegramIdentity::telegram_user_id.eq(tg_user_id))
            .count()
            .await?,
        1
    );

    Ok(())
}

#[laravel::test]
async fn api_link_token_links_web_user_once(app: Application) -> laravel::Result<()> {
    let user = User::factory()
        .create()
        .name("Alice Web")
        .email("alice.web@example.com")
        .password("SecretPass123!")
        .await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let token_res = app
        .post("/api/v1/users/telegram/link-token")
        .acting_as(&user)
        .header("x-trace-id", "trace-link-token-1")
        .await;

    token_res
        .assert_status(200)
        .assert_header("x-trace-id", "trace-link-token-1")
        .assert_json_path("success", true)
        .assert_json_path("data.expires_in_secs", 600);

    let token = token_res.json()["data"]["token"]
        .as_str()
        .expect("token should be string")
        .to_owned();
    assert_eq!(token.len(), 32);
    assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));

    let stored_user_id = redis::get(redis_ns::key(&format!("tg:link:{token}"))).await?;
    assert_eq!(stored_user_id.as_deref(), Some(user.id.to_string().as_str()));

    let tg_user_id = unique_tg_id();
    let chat_id = tg_user_id + 50;

    app.post("/api/v1/webhooks/telegram")
        .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
        .json(telegram_message_payload(
            unique_update_id(),
            tg_user_id,
            chat_id,
            Some("alice_trader"),
            Some("Alice"),
            &format!("/start {token}"),
        ))
        .await
        .assert_status(200)
        .assert_json_path("data.status", "QUEUED");

    assert!(redis::get(redis_ns::key(&format!("tg:link:{token}"))).await?.is_none());

    let identity = UserTelegramIdentity::find_or_fail(user.id).await?;
    assert_eq!(identity.telegram_user_id, tg_user_id);
    assert_eq!(identity.telegram_chat_id, chat_id);
    assert_eq!(identity.telegram_username.as_deref(), Some("alice_trader"));

    app.get("/api/v1/users/me")
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_json_path("data.telegram_identity.user_id", user.id)
        .assert_json_path("data.telegram_identity.telegram_user_id", tg_user_id)
        .assert_json_path("data.telegram_identity.is_active", true);

    let linked_events = TradeEvent::query()
        .filter(TradeEvent::user_id.eq(user.id) & TradeEvent::event_type.eq("TELEGRAM_LINKED"))
        .get()
        .await?;
    assert_eq!(linked_events.len(), 1);

    Ok(())
}

#[laravel::test]
async fn start_with_extra_arguments_fails_token_consumption_without_linking(app: Application) -> laravel::Result<()> {
    let tg_id = unique_tg_id();

    app.post("/api/v1/webhooks/telegram")
        .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
        .json(telegram_message_payload(
            unique_update_id(),
            tg_id,
            tg_id,
            Some("extra_args_user"),
            Some("Extra"),
            "/start some_token unexpected_extra",
        ))
        .await
        .assert_status(200);

    assert_eq!(User::query().count().await?, 0);
    assert_eq!(UserTelegramIdentity::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn linking_rejects_telegram_account_already_bound_to_another_user(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other_user = User::factory().create().await?;
    let tg_user_id = unique_tg_id();

    UserTelegramIdentity::factory()
        .for_(UserTelegramIdentity::user, &owner)
        .state(move |identity, _| identity.telegram_user_id(tg_user_id).telegram_chat_id(tg_user_id))
        .create()
        .await?;

    let token_res = app
        .post("/api/v1/users/telegram/link-token")
        .acting_as(&other_user)
        .await;
    token_res.assert_status(200);
    let token = token_res.json()["data"]["token"].as_str().expect("token").to_owned();

    app.post("/api/v1/webhooks/telegram")
        .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
        .json(telegram_message_payload(
            unique_update_id(),
            tg_user_id,
            tg_user_id,
            Some("stolen_tg"),
            Some("Owner"),
            &format!("/start {token}"),
        ))
        .await
        .assert_status(200);

    assert_eq!(
        UserTelegramIdentity::find_or_fail(owner.id).await?.telegram_user_id,
        tg_user_id
    );
    assert!(UserTelegramIdentity::find(other_user.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn webhook_telegram_unlink_deletes_identity_records_audit(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let tg_user_id = unique_tg_id();
    let chat_id = tg_user_id + 10;

    UserTelegramIdentity::factory()
        .for_(UserTelegramIdentity::user, &owner)
        .state(move |identity, _| {
            identity
                .telegram_user_id(tg_user_id)
                .telegram_chat_id(chat_id)
                .telegram_username(Some("linked_trader".to_owned()))
        })
        .create()
        .await?;

    app.post("/api/v1/webhooks/telegram")
        .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
        .header("x-trace-id", "trace-tg-unlink-1")
        .json(telegram_message_payload(
            unique_update_id(),
            tg_user_id,
            chat_id,
            Some("linked_trader"),
            Some("Linked"),
            "/unlink",
        ))
        .await
        .assert_status(200)
        .assert_header("x-trace-id", "trace-tg-unlink-1")
        .assert_json_path("data.status", "QUEUED");

    assert!(UserTelegramIdentity::find(owner.id).await?.is_none());

    let unlinked_events = TradeEvent::query()
        .filter(TradeEvent::user_id.eq(owner.id) & TradeEvent::event_type.eq("TELEGRAM_UNLINKED"))
        .get()
        .await?;
    assert_eq!(unlinked_events.len(), 1);
    assert_eq!(unlinked_events[0].payload["telegram_user_id"], tg_user_id);

    Ok(())
}

#[laravel::test]
async fn callback_queries_are_acknowledged_without_errors(app: Application) -> laravel::Result<()> {
    let tg_user_id = unique_tg_id();
    let chat_id = tg_user_id + 5;

    // Unknown user callback should be ignored gracefully.
    app.post("/api/v1/webhooks/telegram")
        .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
        .json(telegram_callback_payload(
            unique_update_id(),
            "cb-unknown",
            tg_user_id,
            chat_id,
            "nav:menu",
        ))
        .await
        .assert_status(200)
        .assert_json_path("data.status", "QUEUED");

    Ok(())
}

#[laravel::test]
async fn telegram_identity_policy_enforces_tenant_isolation_with_404(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let owner = User::factory().create().await?;
    let intruder = User::factory().create().await?;
    let identity = UserTelegramIdentity::factory()
        .for_(UserTelegramIdentity::user, &owner)
        .create()
        .await?;

    assert_eq!(UserTelegramIdentityPolicy::view(&owner, &identity), Access::allow());
    assert_eq!(UserTelegramIdentityPolicy::update(&owner, &identity), Access::allow());
    assert_eq!(UserTelegramIdentityPolicy::delete(&owner, &identity), Access::allow());

    assert_eq!(
        UserTelegramIdentityPolicy::view(&intruder, &identity),
        Access::deny_as_not_found()
    );
    assert_eq!(
        UserTelegramIdentityPolicy::update(&intruder, &identity),
        Access::deny_as_not_found()
    );
    assert_eq!(
        UserTelegramIdentityPolicy::delete(&intruder, &identity),
        Access::deny_as_not_found()
    );

    Ok(())
}

#[laravel::test]
async fn testing_mode_disables_bot_token_and_send_message_is_noop(app: Application) -> laravel::Result<()> {
    let token = app.config().section::<TelegramConfig>().bot_token.clone();
    assert!(
        token.as_deref().unwrap_or("").is_empty(),
        "TELEGRAM_BOT_TOKEN must remain empty in tests"
    );

    telegram_service::send_message(123_456_789, "test no-op message").await?;

    Ok(())
}

#[derive(Debug, db::FromRow)]
struct QueuedJobRow {
    id: i64,
    payload: String,
}

#[tokio::test]
async fn webhook_seals_onboarding_api_key_and_secret_in_database_queue() -> laravel::Result<()> {
    let app = app::testing::configure()
        .with_env("QUEUE_CONNECTION", "database")
        .create();

    app.scope(async || {
        let user = User::factory().create().await?;
        UserTradingProfile::factory()
            .for_(UserTradingProfile::user, &user)
            .create()
            .await?;
        let tg_user_id = unique_tg_id();
        let chat_id = tg_user_id + 100;
        UserTelegramIdentity::factory()
            .for_(UserTelegramIdentity::user, &user)
            .state(move |identity, _| identity.telegram_user_id(tg_user_id).telegram_chat_id(chat_id))
            .create()
            .await?;

        let api_key_plain = "BINANCE_PLAIN_API_KEY_TEST_987654";
        let api_secret_plain = "BINANCE_PLAIN_API_SECRET_TEST_123456";

        // Step 1: start onboarding wizard
        app.post("/api/v1/webhooks/telegram")
            .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
            .json(telegram_message_payload(
                unique_update_id(),
                tg_user_id,
                chat_id,
                Some("onboard_tester"),
                Some("Onboard"),
                "🔑 Setup Exchange API",
            ))
            .await
            .assert_status(200)
            .assert_json_path("data.status", "QUEUED");

        let rows = db::query!("SELECT id, payload::text AS payload FROM jobs ORDER BY id ASC")
            .select_as::<QueuedJobRow>()
            .await?;
        assert_eq!(rows.len(), 1);
        let setup_payload: serde_json::Value = serde_json::from_str(&rows[0].payload)?;
        let setup_sealed = setup_payload["data"]["sealed_update"]
            .as_str()
            .expect("sealed_update string")
            .to_owned();
        app.job(ProcessTelegramUpdate {
            sealed_update: setup_sealed,
        })
        .await
        .assert_succeeded();
        let setup_id = rows[0].id;
        db::query!("DELETE FROM jobs WHERE id = {setup_id}").delete().await?;

        // Step 2: submit API key -> must not land in plaintext in `jobs`
        app.post("/api/v1/webhooks/telegram")
            .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
            .json(telegram_message_payload(
                unique_update_id(),
                tg_user_id,
                chat_id,
                Some("onboard_tester"),
                Some("Onboard"),
                api_key_plain,
            ))
            .await
            .assert_status(200)
            .assert_json_path("data.status", "QUEUED");

        let key_rows = db::query!("SELECT id, payload::text AS payload FROM jobs ORDER BY id ASC")
            .select_as::<QueuedJobRow>()
            .await?;
        assert_eq!(key_rows.len(), 1);
        assert!(
            !key_rows[0].payload.contains(api_key_plain),
            "plaintext api_key must never appear in jobs.payload"
        );
        let key_payload: serde_json::Value = serde_json::from_str(&key_rows[0].payload)?;
        let key_sealed = key_payload["data"]["sealed_update"]
            .as_str()
            .expect("sealed_update string")
            .to_owned();
        app.job(ProcessTelegramUpdate {
            sealed_update: key_sealed,
        })
        .await
        .assert_succeeded();
        let key_id = key_rows[0].id;
        db::query!("DELETE FROM jobs WHERE id = {key_id}").delete().await?;

        // Step 3: submit API secret -> must not land in plaintext in `jobs`
        app.post("/api/v1/webhooks/telegram")
            .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
            .json(telegram_message_payload(
                unique_update_id(),
                tg_user_id,
                chat_id,
                Some("onboard_tester"),
                Some("Onboard"),
                api_secret_plain,
            ))
            .await
            .assert_status(200)
            .assert_json_path("data.status", "QUEUED");

        let secret_rows = db::query!("SELECT id, payload::text AS payload FROM jobs ORDER BY id ASC")
            .select_as::<QueuedJobRow>()
            .await?;
        assert_eq!(secret_rows.len(), 1);
        assert!(
            !secret_rows[0].payload.contains(api_secret_plain),
            "plaintext api_secret must never appear in jobs.payload"
        );
        let secret_payload: serde_json::Value = serde_json::from_str(&secret_rows[0].payload)?;
        let secret_sealed = secret_payload["data"]["sealed_update"]
            .as_str()
            .expect("sealed_update string")
            .to_owned();
        app.job(ProcessTelegramUpdate {
            sealed_update: secret_sealed,
        })
        .await
        .assert_succeeded();

        let account = ExchangeAccount::query()
            .filter(ExchangeAccount::user_id.eq(user.id))
            .first_or_fail()
            .await?;
        let cred = ExchangeCredentialSecret::find_or_fail(account.id).await?;
        assert_eq!(cred.api_key_masked, "BINA...7654");

        Ok::<_, laravel::Error>(())
    })
    .await
}

#[laravel::test]
async fn webhook_rate_limits_above_60_requests_per_minute(app: Application) -> laravel::Result<()> {
    let tg_id = unique_tg_id();
    let payload = telegram_message_payload(unique_update_id(), tg_id, tg_id, Some("flood"), Some("Flood"), "ping");

    for _ in 0..60 {
        app.post("/api/v1/webhooks/telegram")
            .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
            .json(payload.clone())
            .await
            .assert_status(200);
    }

    app.post("/api/v1/webhooks/telegram")
        .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
        .json(payload)
        .await
        .assert_status(429);

    Ok(())
}

#[laravel::test]
async fn web_profile_telegram_link_token_and_unlink_parity_work(app: Application) -> laravel::Result<()> {
    let user = User::factory()
        .create()
        .email("tg-web@example.com")
        .password("SecretPass123!")
        .await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let login_res = app
        .post("/login")
        .form(json!({
            "email": "tg-web@example.com",
            "password": "SecretPass123!",
        }))
        .await;
    login_res.assert_redirect_to("/dashboard");

    // 1. POST /profile/telegram/link-token -> 302 to /profile with flash.telegram_link_token + Redis key
    let link_res = app
        .post("/profile/telegram/link-token")
        .with_cookies_from(&login_res)
        .from("/profile")
        .await;
    link_res
        .assert_status(302)
        .assert_redirect_to("/profile")
        .assert_session_has(
            "success",
            "Telegram linking token generated. Send /start <token> to the bot within 10 minutes.",
        );

    let profile_page = app.get("/profile").with_cookies_from(&link_res).await;
    let inertia_page = profile_page.assert_status(200).assert_inertia();
    assert_eq!(inertia_page.page().component, "Profile/Index");

    let token = inertia_page.page().props["flash"]["telegram_link_token"]
        .as_str()
        .expect("flash.telegram_link_token must be present")
        .to_owned();
    assert_eq!(token.len(), 32);
    assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));

    let stored_user_id = redis::get(redis_ns::key(&format!("tg:link:{token}"))).await?;
    assert_eq!(stored_user_id.as_deref(), Some(user.id.to_string().as_str()));

    // Link identity via webhook /start <token>
    let tg_user_id = unique_tg_id();
    let chat_id = tg_user_id + 77;
    app.post("/api/v1/webhooks/telegram")
        .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
        .json(telegram_message_payload(
            unique_update_id(),
            tg_user_id,
            chat_id,
            Some("web_parity_trader"),
            Some("WebParity"),
            &format!("/start {token}"),
        ))
        .await
        .assert_status(200)
        .assert_json_path("data.status", "QUEUED");

    assert!(UserTelegramIdentity::find(user.id).await?.is_some());

    // 2. DELETE /profile/telegram -> 302 to /profile + DB deletion + TELEGRAM_UNLINKED audit log
    let unlink_res = app
        .delete("/profile/telegram")
        .with_cookies_from(&login_res)
        .from("/profile")
        .await;
    unlink_res
        .assert_status(302)
        .assert_redirect_to("/profile")
        .assert_session_has("success", "Telegram account unlinked successfully.");

    assert!(UserTelegramIdentity::find(user.id).await?.is_none());

    let unlinked_events = TradeEvent::query()
        .filter(TradeEvent::user_id.eq(user.id) & TradeEvent::event_type.eq("TELEGRAM_UNLINKED"))
        .get()
        .await?;
    assert_eq!(unlinked_events.len(), 1);
    assert_eq!(unlinked_events[0].payload["telegram_user_id"], tg_user_id);

    Ok(())
}

#[laravel::test]
async fn api_delete_telegram_unlinks_identity_and_records_audit(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let tg_user_id = unique_tg_id();
    let chat_id = tg_user_id + 88;

    UserTelegramIdentity::factory()
        .for_(UserTelegramIdentity::user, &user)
        .state(move |identity, _| {
            identity
                .telegram_user_id(tg_user_id)
                .telegram_chat_id(chat_id)
                .telegram_username(Some("api_unlink_user".to_owned()))
        })
        .create()
        .await?;

    app.delete("/api/v1/users/telegram")
        .acting_as(&user)
        .header("x-trace-id", "trace-tg-api-unlink-1")
        .await
        .assert_status(200)
        .assert_header("x-trace-id", "trace-tg-api-unlink-1")
        .assert_json_path("success", true)
        .assert_json_path("data.unlinked", true);

    assert!(UserTelegramIdentity::find(user.id).await?.is_none());

    let unlinked_events = TradeEvent::query()
        .filter(TradeEvent::user_id.eq(user.id) & TradeEvent::event_type.eq("TELEGRAM_UNLINKED"))
        .get()
        .await?;
    assert_eq!(unlinked_events.len(), 1);
    assert_eq!(unlinked_events[0].payload["telegram_user_id"], tg_user_id);

    // Unlinking again when no identity exists returns 404
    app.delete("/api/v1/users/telegram")
        .acting_as(&user)
        .await
        .assert_status(404);

    Ok(())
}

#[laravel::test]
async fn telegram_bot_ingests_valid_and_forwarded_caption_signals(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;
    ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .default_account()
        .create()
        .await?;

    let tg_user_id = unique_tg_id();
    let chat_id = tg_user_id + 101;
    UserTelegramIdentity::factory()
        .for_(UserTelegramIdentity::user, &user)
        .state(move |identity, _| identity.telegram_user_id(tg_user_id).telegram_chat_id(chat_id))
        .create()
        .await?;

    let direct_update = telegram_message_payload(
        unique_update_id(),
        tg_user_id,
        chat_id,
        Some("sig_trader"),
        Some("Trader"),
        "BTCUSDT LONG\nEntry: 95000\nSL: 93000\nTP1: 97000\nTP2: 99000\nTP3: 101000\nLeverage: 10x",
    );
    telegram_bot::handle_update(direct_update).await?;

    let signals = Signal::query()
        .filter(Signal::user_id.eq(user.id))
        .order_by(Signal::created_at.asc())
        .get()
        .await?;
    assert_eq!(signals.len(), 1);
    assert_eq!(signals[0].validation_status, "VALID");
    assert_eq!(signals[0].channel_source.as_deref(), Some("telegram"));
    assert_eq!(signals[0].side, "LONG");

    let trades = Trade::query().filter(Trade::user_id.eq(user.id)).get().await?;
    assert_eq!(trades.len(), 1);
    assert_eq!(trades[0].status, "PENDING_APPROVAL");
    assert_eq!(trades[0].signal_id, signals[0].id);

    let forwarded_caption_update = json!({
        "update_id": unique_update_id(),
        "message": {
            "message_id": 2,
            "from": {
                "id": tg_user_id,
                "is_bot": false,
                "first_name": "Trader",
                "username": "sig_trader",
            },
            "chat": {
                "id": chat_id,
                "type": "private",
            },
            "date": 1_764_880_100,
            "caption": "ETHUSDT SHORT\nEntry: 3500\nSL: 3650\nTP1: 3300\nTP2: 3150\nTP3: 3000\nLeverage: 5x",
            "forward_from_chat": {
                "title": "Alpha VIP Channel",
                "username": "AlphaVipChannel",
            }
        }
    });
    telegram_bot::handle_update(forwarded_caption_update).await?;

    let all_signals = Signal::query()
        .filter(Signal::user_id.eq(user.id))
        .order_by(Signal::created_at.asc())
        .get()
        .await?;
    assert_eq!(all_signals.len(), 2);
    assert_eq!(all_signals[1].validation_status, "VALID");
    assert_eq!(
        all_signals[1].channel_source.as_deref(),
        Some("telegram:AlphaVipChannel")
    );
    assert_eq!(all_signals[1].side, "SHORT");

    Ok(())
}

#[laravel::test]
async fn telegram_bot_persists_rejected_row_for_malformed_signal(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;
    let tg_user_id = unique_tg_id();
    let chat_id = tg_user_id + 102;
    UserTelegramIdentity::factory()
        .for_(UserTelegramIdentity::user, &user)
        .state(move |identity, _| identity.telegram_user_id(tg_user_id).telegram_chat_id(chat_id))
        .create()
        .await?;

    // Inverted SL/TP for LONG (SL above Entry)
    let malformed_update = telegram_message_payload(
        unique_update_id(),
        tg_user_id,
        chat_id,
        Some("bad_sig_user"),
        Some("BadSig"),
        "BTCUSDT LONG\nEntry: 95000\nSL: 97000\nTP1: 99000",
    );
    telegram_bot::handle_update(malformed_update).await?;

    let signals = Signal::query().filter(Signal::user_id.eq(user.id)).get().await?;
    assert_eq!(signals.len(), 1);
    assert_eq!(signals[0].validation_status, "REJECTED");
    assert!(signals[0].rejection_reason.is_some());
    assert_eq!(Trade::query().filter(Trade::user_id.eq(user.id)).count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn telegram_bot_ignores_casual_chat_without_creating_signal(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;
    let tg_user_id = unique_tg_id();
    let chat_id = tg_user_id + 103;
    UserTelegramIdentity::factory()
        .for_(UserTelegramIdentity::user, &user)
        .state(move |identity, _| identity.telegram_user_id(tg_user_id).telegram_chat_id(chat_id))
        .create()
        .await?;

    let casual_update = telegram_message_payload(
        unique_update_id(),
        tg_user_id,
        chat_id,
        Some("casual_user"),
        Some("Casual"),
        "halo",
    );
    telegram_bot::handle_update(casual_update).await?;

    assert_eq!(Signal::query().filter(Signal::user_id.eq(user.id)).count().await?, 0);
    assert_eq!(Trade::query().filter(Trade::user_id.eq(user.id)).count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn telegram_risk_step_and_mode_callbacks_preserve_other_settings(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;
    let tg_user_id = unique_tg_id();
    let chat_id = tg_user_id + 104;
    UserTelegramIdentity::factory()
        .for_(UserTelegramIdentity::user, &user)
        .state(move |identity, _| identity.telegram_user_id(tg_user_id).telegram_chat_id(chat_id))
        .create()
        .await?;

    // 1. risk:step:100 sets mode STEP + step 100
    let cb_step = telegram_callback_payload(unique_update_id(), "cb-step-100", tg_user_id, chat_id, "risk:step:100");
    telegram_bot::handle_update(cb_step).await?;

    let profile = UserTradingProfile::find_or_fail(user.id).await?;
    assert_eq!(profile.risk_sizing_mode, "STEP");
    assert_eq!(
        profile.risk_balance_step,
        Some("100.00".parse::<laravel::numeric::Decimal>()?)
    );

    // 2. risk:set:3 updates pct to 3% without resetting mode or step
    let cb_pct = telegram_callback_payload(unique_update_id(), "cb-risk-3", tg_user_id, chat_id, "risk:set:3");
    telegram_bot::handle_update(cb_pct).await?;

    let profile = UserTradingProfile::find_or_fail(user.id).await?;
    assert_eq!(profile.risk_per_trade_pct, "3.00".parse::<laravel::numeric::Decimal>()?);
    assert_eq!(profile.risk_sizing_mode, "STEP");
    assert_eq!(
        profile.risk_balance_step,
        Some("100.00".parse::<laravel::numeric::Decimal>()?)
    );

    // 3. risk:mode:PERCENT switches back to PERCENT while preserving step
    let cb_pct_mode = telegram_callback_payload(
        unique_update_id(),
        "cb-mode-pct",
        tg_user_id,
        chat_id,
        "risk:mode:PERCENT",
    );
    telegram_bot::handle_update(cb_pct_mode).await?;

    let profile = UserTradingProfile::find_or_fail(user.id).await?;
    assert_eq!(profile.risk_sizing_mode, "PERCENT");
    assert_eq!(
        profile.risk_balance_step,
        Some("100.00".parse::<laravel::numeric::Decimal>()?)
    );

    // 4. risk:step:custom wizard accepts numeric message "250"
    let cb_custom = telegram_callback_payload(
        unique_update_id(),
        "cb-step-custom",
        tg_user_id,
        chat_id,
        "risk:step:custom",
    );
    telegram_bot::handle_update(cb_custom).await?;
    let msg_custom = telegram_message_payload(
        unique_update_id(),
        tg_user_id,
        chat_id,
        Some("step_user"),
        Some("Step"),
        "250",
    );
    telegram_bot::handle_update(msg_custom).await?;

    let profile = UserTradingProfile::find_or_fail(user.id).await?;
    assert_eq!(profile.risk_sizing_mode, "STEP");
    assert_eq!(
        profile.risk_balance_step,
        Some("250.00".parse::<laravel::numeric::Decimal>()?)
    );

    Ok(())
}

// Production default (unset flag => closed) is covered by the parse_open_registration unit test;
// refresh_database refuses APP_ENV=production, so this exercises the closed gate end-to-end.
#[tokio::test]
async fn closed_registration_blocks_unauthenticated_start_auto_provisioning() -> laravel::Result<()> {
    let app = app::testing::configure()
        .with_env("TELEGRAM_OPEN_REGISTRATION", "false")
        .create();

    app.scope(async || {
        let tg_user_id = unique_tg_id();
        let update = telegram_message_payload(
            unique_update_id(),
            tg_user_id,
            tg_user_id,
            Some("prod_stranger"),
            Some("Stranger"),
            "/start",
        );

        telegram_bot::handle_update(update).await?;

        assert_eq!(User::query().count().await?, 0);
        assert_eq!(UserTelegramIdentity::query().count().await?, 0);
        Ok::<_, laravel::Error>(())
    })
    .await
}

#[laravel::test]
async fn unlink_then_start_rebinds_existing_user_without_multiplying_rows(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let tg_user_id = unique_tg_id();
    let chat_id = tg_user_id + 150;

    telegram_bot::handle_update(telegram_message_payload(
        unique_update_id(),
        tg_user_id,
        chat_id,
        Some("repeat_starter"),
        Some("Repeat"),
        "/start",
    ))
    .await?;

    let first_identity = UserTelegramIdentity::query()
        .filter(UserTelegramIdentity::telegram_user_id.eq(tg_user_id))
        .first_or_fail()
        .await?;
    let original_user_id = first_identity.user_id;
    assert_eq!(User::query().count().await?, 1);

    telegram_bot::handle_update(telegram_message_payload(
        unique_update_id(),
        tg_user_id,
        chat_id,
        Some("repeat_starter"),
        Some("Repeat"),
        "/unlink",
    ))
    .await?;
    assert!(UserTelegramIdentity::find(original_user_id).await?.is_none());

    telegram_bot::handle_update(telegram_message_payload(
        unique_update_id(),
        tg_user_id,
        chat_id,
        Some("repeat_starter"),
        Some("Repeat"),
        "/start",
    ))
    .await?;

    assert_eq!(User::query().count().await?, 1);
    let rebound = UserTelegramIdentity::query()
        .filter(UserTelegramIdentity::telegram_user_id.eq(tg_user_id))
        .first_or_fail()
        .await?;
    assert_eq!(rebound.user_id, original_user_id);

    Ok(())
}

#[laravel::test]
async fn inactive_telegram_identity_is_rejected_by_bot(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;
    let tg_user_id = unique_tg_id();
    let chat_id = tg_user_id + 160;
    UserTelegramIdentity::factory()
        .for_(UserTelegramIdentity::user, &user)
        .inactive()
        .state(move |identity, _| identity.telegram_user_id(tg_user_id).telegram_chat_id(chat_id))
        .create()
        .await?;

    // Sending a signal from an inactive identity must not parse or persist any signal.
    telegram_bot::handle_update(telegram_message_payload(
        unique_update_id(),
        tg_user_id,
        chat_id,
        Some("inactive_user"),
        Some("Inactive"),
        "BTCUSDT LONG\nEntry: 95000\nSL: 93000\nTP1: 97000\nLeverage: 10x",
    ))
    .await?;
    assert_eq!(Signal::query().filter(Signal::user_id.eq(user.id)).count().await?, 0);

    // Sending /start from an inactive identity must not reactivate it or mint a second user.
    telegram_bot::handle_update(telegram_message_payload(
        unique_update_id(),
        tg_user_id,
        chat_id,
        Some("inactive_user"),
        Some("Inactive"),
        "/start",
    ))
    .await?;
    assert_eq!(User::query().count().await?, 1);
    let identity = UserTelegramIdentity::find_or_fail(user.id).await?;
    assert!(!identity.is_active);

    Ok(())
}

#[tokio::test]
async fn telegram_onboarding_aborts_when_delete_message_fails() -> laravel::Result<()> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let delete_calls = Arc::new(AtomicUsize::new(0));
    let warning_sent = Arc::new(AtomicUsize::new(0));
    let delete_calls_srv = Arc::clone(&delete_calls);
    let warning_sent_srv = Arc::clone(&warning_sent);

    let server = tokio::spawn(async move {
        for _ in 0..3 {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let mut raw = vec![0u8; 4096];
            let n = socket.read(&mut raw).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&raw[..n]).to_string();

            let (status, body) = if req.contains("/deleteMessage") {
                delete_calls_srv.fetch_add(1, Ordering::SeqCst);
                (
                    "400 Bad Request",
                    r#"{"ok":false,"description":"Bad Request: message can't be deleted"}"#,
                )
            } else {
                if req.contains("Peringatan Keamanan") {
                    warning_sent_srv.fetch_add(1, Ordering::SeqCst);
                }
                ("200 OK", r#"{"ok":true,"result":{"message_id":99}}"#)
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(resp.as_bytes()).await;
        }
    });

    let app = app::testing::configure()
        .with_env("TELEGRAM_BOT_TOKEN", "12345:TEST_TOKEN_FOR_DELETE_FAIL")
        .with_env("TELEGRAM_API_BASE_URL", format!("http://{addr}"))
        .create();

    app.scope(async || {
        let user = User::factory().create().await?;
        UserTradingProfile::factory()
            .for_(UserTradingProfile::user, &user)
            .create()
            .await?;
        let tg_user_id = unique_tg_id();
        let chat_id = tg_user_id + 170;
        UserTelegramIdentity::factory()
            .for_(UserTelegramIdentity::user, &user)
            .state(move |identity, _| identity.telegram_user_id(tg_user_id).telegram_chat_id(chat_id))
            .create()
            .await?;

        telegram_bot::handle_update(telegram_message_payload(
            unique_update_id(),
            tg_user_id,
            chat_id,
            Some("purge_fail"),
            Some("PurgeFail"),
            "🔑 Setup Exchange API",
        ))
        .await?;

        telegram_bot::handle_update(telegram_message_payload(
            unique_update_id(),
            tg_user_id,
            chat_id,
            Some("purge_fail"),
            Some("PurgeFail"),
            "PLAIN_KEY_THAT_FAILED_DELETE_123456",
        ))
        .await?;

        assert_eq!(delete_calls.load(Ordering::SeqCst), 1);
        assert_eq!(warning_sent.load(Ordering::SeqCst), 1);
        assert!(
            redis::get(redis_ns::key(&format!("tg:state:{}", user.id)))
                .await?
                .is_none()
        );
        assert!(
            redis::get(redis_ns::key(&format!("onboarding:key:{}", user.id)))
                .await?
                .is_none()
        );
        assert_eq!(
            ExchangeAccount::query()
                .filter(ExchangeAccount::user_id.eq(user.id))
                .count()
                .await?,
            0
        );

        Ok::<_, laravel::Error>(())
    })
    .await?;

    let _ = server.await;
    Ok(())
}

#[laravel::test]
async fn telegram_onboarding_preserves_existing_default_and_supports_testnet(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;
    let existing = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .default_account()
        .create()
        .await?;

    let tg_user_id = unique_tg_id();
    let chat_id = tg_user_id + 180;
    UserTelegramIdentity::factory()
        .for_(UserTelegramIdentity::user, &user)
        .state(move |identity, _| identity.telegram_user_id(tg_user_id).telegram_chat_id(chat_id))
        .create()
        .await?;

    telegram_bot::handle_update(telegram_message_payload(
        unique_update_id(),
        tg_user_id,
        chat_id,
        Some("testnet_user"),
        Some("Testnet"),
        "🔑 Setup Exchange API",
    ))
    .await?;

    telegram_bot::handle_update(telegram_callback_payload(
        unique_update_id(),
        "cb-net-testnet",
        tg_user_id,
        chat_id,
        "onboard:network:testnet",
    ))
    .await?;

    telegram_bot::handle_update(telegram_message_payload(
        unique_update_id(),
        tg_user_id,
        chat_id,
        Some("testnet_user"),
        Some("Testnet"),
        "TESTNET_API_KEY_1234567890",
    ))
    .await?;

    telegram_bot::handle_update(telegram_message_payload(
        unique_update_id(),
        tg_user_id,
        chat_id,
        Some("testnet_user"),
        Some("Testnet"),
        "TESTNET_API_SECRET_1234567890",
    ))
    .await?;

    let accounts = ExchangeAccount::query()
        .filter(ExchangeAccount::user_id.eq(user.id))
        .order_by(ExchangeAccount::created_at.asc())
        .get()
        .await?;
    assert_eq!(accounts.len(), 2);

    let reloaded_existing = ExchangeAccount::find_or_fail(existing.id).await?;
    assert!(
        reloaded_existing.is_default,
        "existing default account must remain default"
    );

    let added = accounts
        .into_iter()
        .find(|acc| acc.id != existing.id)
        .expect("new telegram account");
    assert!(added.is_testnet, "selected testnet flag must be stored");
    assert!(!added.is_default, "new account must not override existing default");
    assert_eq!(added.label, "Telegram (Binance Testnet)");

    Ok(())
}

#[laravel::test]
async fn telegram_risk_set_rejects_value_gte_daily_loss_limit(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;
    let tg_user_id = unique_tg_id();
    let chat_id = tg_user_id + 190;
    UserTelegramIdentity::factory()
        .for_(UserTelegramIdentity::user, &user)
        .state(move |identity, _| identity.telegram_user_id(tg_user_id).telegram_chat_id(chat_id))
        .create()
        .await?;

    // Default daily_loss_limit_pct is 5.00; risk:set:5 violates risk_per_trade_pct < daily_loss_limit_pct.
    telegram_bot::handle_update(telegram_callback_payload(
        unique_update_id(),
        "cb-risk-5",
        tg_user_id,
        chat_id,
        "risk:set:5",
    ))
    .await?;

    let profile = UserTradingProfile::find_or_fail(user.id).await?;
    assert_eq!(profile.risk_per_trade_pct, "2.00".parse::<laravel::numeric::Decimal>()?);

    Ok(())
}

#[tokio::test]
async fn signal_parse_without_exchange_account_skips_live_rest_fallback() -> laravel::Result<()> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let rest_hits = Arc::new(AtomicUsize::new(0));
    let rest_hits_srv = Arc::clone(&rest_hits);

    let server = tokio::spawn(async move {
        if let Ok((_socket, _)) = listener.accept().await {
            rest_hits_srv.fetch_add(1, Ordering::SeqCst);
        }
    });

    let app = app::testing::configure()
        .with_env("EXCHANGE_CONNECTOR_DRIVER", "binance")
        .with_env("BINANCE_FAPI_URL", format!("http://{addr}"))
        .create();

    app.scope(async || {
        let user = User::factory().create().await?;
        UserTradingProfile::factory()
            .for_(UserTradingProfile::user, &user)
            .create()
            .await?;
        let tg_user_id = unique_tg_id();
        let chat_id = tg_user_id + 200;
        UserTelegramIdentity::factory()
            .for_(UserTelegramIdentity::user, &user)
            .state(move |identity, _| identity.telegram_user_id(tg_user_id).telegram_chat_id(chat_id))
            .create()
            .await?;

        telegram_bot::handle_update(telegram_message_payload(
            unique_update_id(),
            tg_user_id,
            chat_id,
            Some("no_cred_user"),
            Some("NoCred"),
            "BTCUSDT LONG\nEntry: 95000\nSL: 93000\nTP1: 97000\nTP2: 99000\nTP3: 101000\nLeverage: 10x",
        ))
        .await?;

        let signals = Signal::query().filter(Signal::user_id.eq(user.id)).get().await?;
        assert_eq!(signals.len(), 1);
        assert_eq!(
            signals[0].validation_status, "VALID",
            "rejection_reason: {:?}",
            signals[0].rejection_reason
        );
        assert!(signals[0].live_price_at_parse.is_none());
        assert_eq!(rest_hits.load(Ordering::SeqCst), 0);

        Ok::<_, laravel::Error>(())
    })
    .await?;

    server.abort();
    Ok(())
}
