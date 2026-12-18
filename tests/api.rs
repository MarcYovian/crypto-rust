use app::models::User;
use app::services::redis_ns;
use app::testing::TEST_TELEGRAM_WEBHOOK_SECRET;
use laravel::redis;
use laravel::testing::prelude::*;

#[laravel::test]
async fn public_api_version_endpoint_is_not_exposed(app: Application) {
    app.get("/api/version").await.assert_status(404);
}

#[laravel::test]
async fn telegram_link_token_route_is_throttled(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for _ in 0..10 {
        app.post("/api/v1/users/telegram/link-token")
            .acting_as(&user)
            .await
            .assert_ok();
    }

    app.post("/api/v1/users/telegram/link-token")
        .acting_as(&user)
        .await
        .assert_status(429);

    Ok(())
}

#[tokio::test]
async fn telegram_webhook_releases_inflight_replay_key_on_dispatch_error() -> laravel::Result<()> {
    let update_id = 918_273_645_i64;
    let replay_key = redis_ns::key(&format!("telegram:webhook:update:{update_id}"));
    let payload = json!({
        "update_id": update_id,
        "message": {
            "message_id": 1,
            "chat": { "id": 1001, "type": "private" },
            "from": { "id": 1001, "is_bot": false, "first_name": "RetryTest" },
            "text": "/help"
        }
    });

    // Force CryptoVault::from_env() to fail with a short master key.
    let failing_app = app::testing::configure()
        .with_env("VAULT_MASTER_KEY", "too-short")
        .create();

    failing_app
        .scope(async || {
            let _: i64 = redis::default_connection()?
                .command("DEL")
                .arg(&replay_key)
                .await?;

            failing_app
                .post("/api/v1/webhooks/telegram")
                .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
                .json(&payload)
                .await
                .assert_status(500);

            let ttl: i64 = redis::default_connection()?
                .command("TTL")
                .arg(&replay_key)
                .await?;
            assert_eq!(ttl, -2, "in-flight replay key must be deleted after transient error");

            Ok::<_, laravel::Error>(())
        })
        .await
}

#[laravel::test]
async fn telegram_webhook_promotes_replay_key_ttl_on_success(app: Application) -> laravel::Result<()> {
    let update_id = 918_273_646_i64;
    let replay_key = redis_ns::key(&format!("telegram:webhook:update:{update_id}"));
    let payload = json!({
        "update_id": update_id,
        "message": {
            "message_id": 2,
            "chat": { "id": 1002, "type": "private" },
            "from": { "id": 1002, "is_bot": false, "first_name": "SuccessTest" },
            "text": "/help"
        }
    });

    let _: i64 = redis::default_connection()?
        .command("DEL")
        .arg(&replay_key)
        .await?;

    app.post("/api/v1/webhooks/telegram")
        .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
        .json(&payload)
        .await
        .assert_ok()
        .assert_json_path("data.status", "QUEUED");

    let ttl: i64 = redis::default_connection()?
        .command("TTL")
        .arg(&replay_key)
        .await?;
    assert!(
        ttl > 60,
        "successful webhook dispatch must promote replay TTL to 24h (got {ttl})"
    );

    // Duplicate after success must be ignored.
    app.post("/api/v1/webhooks/telegram")
        .header("x-telegram-bot-api-secret-token", TEST_TELEGRAM_WEBHOOK_SECRET)
        .json(&payload)
        .await
        .assert_ok()
        .assert_json_path("data.status", "DUPLICATE_IGNORED");

    let _: i64 = redis::default_connection()?
        .command("DEL")
        .arg(&replay_key)
        .await?;

    Ok(())
}
