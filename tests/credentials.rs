use app::models::{Exchange, ExchangeAccount, ExchangeAccountPolicy, ExchangeCredentialSecret, User};
use app::services::crypto_vault::{CryptoVault, EncryptedCredentials, VaultError};
use laravel::auth::Access;
use laravel::testing::prelude::*;

fn encrypted_from_model(secret: &ExchangeCredentialSecret) -> EncryptedCredentials {
    EncryptedCredentials {
        api_key_masked: secret.api_key_masked.clone(),
        encrypted_api_key: secret.encrypted_api_key.clone(),
        encrypted_api_secret: secret.encrypted_api_secret.clone(),
        encrypted_passphrase: secret.encrypted_passphrase.clone(),
        api_key_iv: secret.api_key_iv.clone(),
        api_secret_iv: secret.api_secret_iv.clone(),
        passphrase_iv: secret.passphrase_iv.clone(),
        api_key_auth_tag: secret.api_key_auth_tag.clone(),
        api_secret_auth_tag: secret.api_secret_auth_tag.clone(),
        passphrase_auth_tag: secret.passphrase_auth_tag.clone(),
        key_salt: secret.key_salt.clone(),
        encryption_version: secret.encryption_version,
    }
}

#[laravel::test]
async fn credential_routes_require_authentication(app: Application) -> laravel::Result<()> {
    let random_id = laravel::str::uuid();

    app.get("/credentials").await.assert_redirect_to("/login");
    app.post("/credentials")
        .form(json!({
            "exchange_code": "MOCK",
            "label": "Test",
            "api_key": "validKey12345678",
            "api_secret": "validSecret12345678",
        }))
        .await
        .assert_redirect_to("/login");
    app.post(format!("/credentials/{random_id}/default"))
        .await
        .assert_redirect_to("/login");
    app.delete(format!("/credentials/{random_id}"))
        .await
        .assert_redirect_to("/login");

    app.get("/api/v1/users/credentials").await.assert_status(401);
    app.post("/api/v1/users/credentials")
        .json(json!({
            "exchange_code": "MOCK",
            "label": "Test",
            "api_key": "validKey12345678",
            "api_secret": "validSecret12345678",
        }))
        .await
        .assert_status(401);
    app.post(format!("/api/v1/users/credentials/{random_id}/default"))
        .await
        .assert_status(401);
    app.delete(format!("/api/v1/users/credentials/{random_id}"))
        .await
        .assert_status(401);

    Ok(())
}

#[laravel::test]
async fn api_create_credential_rejects_withdraw_key_and_saves_zero_rows(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let res = app
        .post("/api/v1/users/credentials")
        .acting_as(&user)
        .header("x-trace-id", "trace-cred-withdraw-001")
        .json(json!({
            "exchange_code": "MOCK",
            "label": "Unsafe Key",
            "is_testnet": true,
            "api_key": "WITHDRAW_unsafe_key_1234",
            "api_secret": "super-secret-value-1234",
        }))
        .await;

    res.assert_status(403)
        .assert_header("x-trace-id", "trace-cred-withdraw-001")
        .assert_json_path("success", false)
        .assert_json_path("error.code", "WITHDRAWAL_PERMISSION_NOT_ALLOWED")
        .assert_json_path("error.trace_id", "trace-cred-withdraw-001");

    assert_eq!(ExchangeAccount::query().count().await?, 0);
    assert_eq!(ExchangeCredentialSecret::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn api_create_credential_rejects_notrade_invalid_and_unsupported_providers(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    // Missing trading permission
    app.post("/api/v1/users/credentials")
        .acting_as(&user)
        .json(json!({
            "exchange_code": "MOCK",
            "label": "No Trade",
            "api_key": "NOTRADE_readonly_key_1234",
            "api_secret": "secret-123456",
        }))
        .await
        .assert_status(422)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "TRADING_PERMISSION_MISSING");

    // Invalid exchange authentication
    app.post("/api/v1/users/credentials")
        .acting_as(&user)
        .json(json!({
            "exchange_code": "BINANCE_FUTURES",
            "label": "Invalid Key",
            "api_key": "INVALID_key_123456",
            "api_secret": "secret-123456",
        }))
        .await
        .assert_status(422)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "EXCHANGE_AUTHENTICATION_FAILED");

    // Inactive exchange in DB (BYBIT_LINEAR is seeded inactive)
    app.post("/api/v1/users/credentials")
        .acting_as(&user)
        .json(json!({
            "exchange_code": "BYBIT_LINEAR",
            "label": "Inactive Exchange",
            "api_key": "valid_key_123456",
            "api_secret": "secret-123456",
        }))
        .await
        .assert_status(400)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "EXCHANGE_PROVIDER_UNSUPPORTED");

    // Unknown exchange code
    app.post("/api/v1/users/credentials")
        .acting_as(&user)
        .json(json!({
            "exchange_code": "UNKNOWN_EXCHANGE",
            "label": "Unknown Exchange",
            "api_key": "valid_key_123456",
            "api_secret": "secret-123456",
        }))
        .await
        .assert_status(400)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "EXCHANGE_PROVIDER_UNSUPPORTED");

    assert_eq!(ExchangeAccount::query().count().await?, 0);
    assert_eq!(ExchangeCredentialSecret::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn api_create_credential_succeeds_masks_key_encrypts_secret_and_never_leaks_plaintext(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let raw_key = "xK9pValidBinanceApiKey0008mQz";
    let raw_secret = "TopSecretBinanceSigningKey99999";

    let create_res = app
        .post("/api/v1/users/credentials")
        .acting_as(&user)
        .header("x-trace-id", "trace-cred-create-001")
        .json(json!({
            "exchange_code": "binance_futures",
            "label": "Mainnet Primary",
            "is_testnet": false,
            "api_key": raw_key,
            "api_secret": raw_secret,
        }))
        .await;

    create_res
        .assert_status(201)
        .assert_header("x-trace-id", "trace-cred-create-001")
        .assert_json_path("success", true)
        .assert_json_path("data.exchange_account.exchange_code", "BINANCE_FUTURES")
        .assert_json_path("data.exchange_account.label", "Mainnet Primary")
        .assert_json_path("data.exchange_account.is_default", true)
        .assert_json_path("data.exchange_account.permissions_verified", true)
        .assert_json_path("data.exchange_account.can_trade", true)
        .assert_json_path("data.exchange_account.can_withdraw", false)
        .assert_json_path("data.exchange_account.api_key_masked", "xK9p...8mQz")
        .assert_json_missing_path("data.exchange_account.encrypted_api_key")
        .assert_json_missing_path("data.exchange_account.encrypted_api_secret")
        .assert_json_missing_path("data.exchange_account.api_key_iv")
        .assert_json_missing_path("data.exchange_account.api_secret_iv")
        .assert_json_missing_path("data.exchange_account.key_salt");

    let create_body = create_res.text();
    assert!(!create_body.contains(raw_key));
    assert!(!create_body.contains(raw_secret));

    // Verify encrypted DB record decrypts inside application context and fails for wrong user_id
    let account = ExchangeAccount::query()
        .filter(ExchangeAccount::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    let secret = ExchangeCredentialSecret::find_or_fail(account.id).await?;

    assert_eq!(secret.api_key_masked, "xK9p...8mQz");
    assert_eq!(secret.encryption_version, 2);
    assert_ne!(secret.api_key_iv, secret.api_secret_iv);
    assert_ne!(secret.encrypted_api_key, raw_key);
    assert_ne!(secret.encrypted_api_secret, raw_secret);

    let encrypted_payload = encrypted_from_model(&secret);
    let decrypted = app
        .scope(async || CryptoVault::decrypt_credentials(user.id, &encrypted_payload))
        .await
        .expect("vault decrypts stored credential inside app scope");
    assert_eq!(decrypted.api_key.expose_secret(), raw_key);
    assert_eq!(decrypted.api_secret.expose_secret(), raw_secret);

    let wrong_user_decrypt = app
        .scope(async || CryptoVault::decrypt_credentials(user.id + 999, &encrypted_payload))
        .await;
    assert!(wrong_user_decrypt.is_err());

    // Verify GET /api/v1/users/credentials and GET /api/v1/users/me never leak secrets
    let list_res = app.get("/api/v1/users/credentials").acting_as(&user).await;
    list_res
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.exchange_accounts.0.api_key_masked", "xK9p...8mQz")
        .assert_json_missing_path("data.exchange_accounts.0.encrypted_api_key")
        .assert_json_missing_path("data.exchange_accounts.0.encrypted_api_secret");
    assert!(!list_res.text().contains(raw_key));
    assert!(!list_res.text().contains(raw_secret));

    let me_res = app.get("/api/v1/users/me").acting_as(&user).await;
    me_res
        .assert_status(200)
        .assert_json_path("data.exchange_accounts.0.api_key_masked", "xK9p...8mQz");
    assert!(!me_res.text().contains(raw_key));
    assert!(!me_res.text().contains(raw_secret));

    // Verify Inertia props on /credentials, /dashboard, and /risk never leak secrets
    for page_path in ["/credentials", "/dashboard", "/risk"] {
        let page_res = app.get(page_path).acting_as(&user).await;
        page_res.assert_status(200);
        let page_body = page_res.text();
        assert!(!page_body.contains(raw_key), "plaintext api_key leaked on {page_path}");
        assert!(
            !page_body.contains(raw_secret),
            "plaintext api_secret leaked on {page_path}"
        );
        assert!(
            !page_body.contains(&secret.encrypted_api_key),
            "encrypted ciphertext leaked on {page_path}"
        );
    }

    Ok(())
}

#[laravel::test]
async fn api_delete_credential_enforces_cross_tenant_404_and_shreds_own_secret(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let intruder = User::factory().create().await?;

    let create_res = app
        .post("/api/v1/users/credentials")
        .acting_as(&owner)
        .json(json!({
            "exchange_code": "MOCK",
            "label": "Owner Mock Account",
            "is_testnet": true,
            "api_key": "mockOwnerKey12345678",
            "api_secret": "mockOwnerSecret12345678",
        }))
        .await;
    create_res.assert_status(201);

    let account = ExchangeAccount::query()
        .filter(ExchangeAccount::user_id.eq(owner.id))
        .first_or_fail()
        .await?;

    assert_eq!(ExchangeAccountPolicy::delete(&owner, &account), Access::allow());
    assert_eq!(
        ExchangeAccountPolicy::delete(&intruder, &account),
        Access::deny_as_not_found()
    );

    // Cross-tenant set default and delete both return 404 without mutating owner's data
    app.post(format!("/api/v1/users/credentials/{}/default", account.id))
        .acting_as(&intruder)
        .await
        .assert_status(404);

    app.delete(format!("/api/v1/users/credentials/{}", account.id))
        .acting_as(&intruder)
        .await
        .assert_status(404);

    assert!(ExchangeAccount::find(account.id).await?.is_some());
    assert!(ExchangeCredentialSecret::find(account.id).await?.is_some());

    // Owner shreds credential cleanly
    app.delete(format!("/api/v1/users/credentials/{}", account.id))
        .acting_as(&owner)
        .header("x-trace-id", "trace-cred-delete-001")
        .await
        .assert_status(200)
        .assert_header("x-trace-id", "trace-cred-delete-001")
        .assert_json_path("success", true)
        .assert_json_path("data.deleted", true)
        .assert_json_path("data.id", account.id.to_string());

    assert!(ExchangeAccount::find(account.id).await?.is_none());
    assert!(ExchangeCredentialSecret::find(account.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn api_set_default_switches_default_account_atomically(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/api/v1/users/credentials")
        .acting_as(&user)
        .json(json!({
            "exchange_code": "MOCK",
            "label": "First Account",
            "is_testnet": false,
            "is_default": false,
            "api_key": "firstValidKey123456",
            "api_secret": "firstValidSecret123456",
        }))
        .await
        .assert_status(201)
        .assert_json_path("data.exchange_account.is_default", true);

    let second_res = app
        .post("/api/v1/users/credentials")
        .acting_as(&user)
        .json(json!({
            "exchange_code": "BINANCE_FUTURES",
            "label": "Second Account",
            "is_testnet": true,
            "is_default": false,
            "api_key": "secondValidKey123456",
            "api_secret": "secondValidSecret123456",
        }))
        .await;
    second_res
        .assert_status(201)
        .assert_json_path("data.exchange_account.is_default", false);

    let second_id = second_res.json()["data"]["exchange_account"]["id"]
        .as_str()
        .expect("second account id string")
        .to_owned();

    app.post(format!("/api/v1/users/credentials/{second_id}/default"))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_json_path("data.exchange_account.is_default", true);

    let defaults = ExchangeAccount::query()
        .filter(ExchangeAccount::user_id.eq(user.id) & ExchangeAccount::is_default.eq(true))
        .get()
        .await?;
    assert_eq!(defaults.len(), 1);
    assert_eq!(defaults[0].id.to_string(), second_id);

    Ok(())
}

#[laravel::test]
async fn web_credentials_inertia_page_creates_sets_default_and_shreds_with_flash(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory()
        .create()
        .email("creds@example.com")
        .password("SecretPass123!")
        .await?;

    let login_res = app
        .post("/login")
        .form(json!({
            "email": "creds@example.com",
            "password": "SecretPass123!",
        }))
        .await;
    login_res.assert_redirect_to("/dashboard");

    let active_exchanges_count = Exchange::query().filter(Exchange::is_active.eq(true)).count().await?;

    app.get("/credentials")
        .with_cookies_from(&login_res)
        .await
        .assert_status(200)
        .assert_inertia()
        .component("Credentials/Index")
        .has_count("accounts", 0)
        .has_count("exchanges", usize::try_from(active_exchanges_count).unwrap_or(2));

    // Reject WITHDRAW key via Inertia XHR post without flashing secrets
    let withdraw_res = app
        .post("/credentials")
        .with_cookies_from(&login_res)
        .from("/credentials")
        .header("x-inertia", "true")
        .header("content-type", "application/json")
        .body(
            json!({
                "exchange_code": "MOCK",
                "label": "Bad Withdraw Key",
                "is_testnet": true,
                "is_default": true,
                "api_key": "WITHDRAW_bad_key_1234",
                "api_secret": "bad-secret-value-1234",
                "passphrase": "",
            })
            .to_string(),
        )
        .await;

    withdraw_res
        .assert_status(302)
        .assert_redirect_back_with_errors(&["api_key", "error"]);

    let page_after_withdraw = app.get("/credentials").with_cookies_from(&withdraw_res).await;
    page_after_withdraw.assert_status(200);
    assert!(
        !page_after_withdraw.text().contains("bad-secret-value-1234"),
        "api_secret must never be flashed in session old input"
    );
    assert!(
        !page_after_withdraw.text().contains("WITHDRAW_bad_key_1234"),
        "api_key must never be flashed in session old input"
    );

    assert_eq!(ExchangeAccount::query().count().await?, 0);

    // Valid web credential creation
    let store_res = app
        .post("/credentials")
        .with_cookies_from(&login_res)
        .from("/credentials")
        .header("x-inertia", "true")
        .header("content-type", "application/json")
        .body(
            json!({
                "exchange_code": "MOCK",
                "label": "Paper Sandbox",
                "is_testnet": true,
                "is_default": false,
                "api_key": "aB12MockPaperKey99zZ",
                "api_secret": "MockPaperSecretValue123456",
                "passphrase": "",
            })
            .to_string(),
        )
        .await;

    store_res
        .assert_status(302)
        .assert_redirect_to("/credentials")
        .assert_session_has(
            "success",
            "Exchange API credentials verified and stored in encrypted vault.",
        );

    let page_after_create = app.get("/credentials").with_cookies_from(&store_res).await;
    page_after_create
        .assert_status(200)
        .assert_inertia()
        .component("Credentials/Index")
        .has_count("accounts", 1)
        .equals("accounts.0.label", "Paper Sandbox")
        .equals("accounts.0.api_key_masked", "aB12...99zZ")
        .equals("accounts.0.is_default", true)
        .equals(
            "flash.success",
            "Exchange API credentials verified and stored in encrypted vault.",
        );

    let page_body = page_after_create.text();
    assert!(!page_body.contains("aB12MockPaperKey99zZ"));
    assert!(!page_body.contains("MockPaperSecretValue123456"));

    // Create second account via web and promote it to default
    let store_second = app
        .post("/credentials")
        .with_cookies_from(&login_res)
        .from("/credentials")
        .form(json!({
            "exchange_code": "BINANCE_FUTURES",
            "label": "Binance Main",
            "is_testnet": false,
            "is_default": false,
            "api_key": "bN99BinanceKey88xX",
            "api_secret": "BinanceSecretValue987654",
        }))
        .await;
    store_second.assert_redirect_to("/credentials");

    let second_account = ExchangeAccount::query()
        .filter(ExchangeAccount::user_id.eq(user.id) & ExchangeAccount::label.eq("Binance Main"))
        .first_or_fail()
        .await?;

    let default_res = app
        .post(format!("/credentials/{}/default", second_account.id))
        .with_cookies_from(&login_res)
        .from("/credentials")
        .await;
    default_res
        .assert_redirect_to("/credentials")
        .assert_session_has("success", "Default exchange account updated.");

    // Shred first account via web
    let first_account = ExchangeAccount::query()
        .filter(ExchangeAccount::user_id.eq(user.id) & ExchangeAccount::label.eq("Paper Sandbox"))
        .first_or_fail()
        .await?;

    let delete_res = app
        .delete(format!("/credentials/{}", first_account.id))
        .with_cookies_from(&login_res)
        .from("/credentials")
        .await;
    delete_res
        .assert_redirect_to("/credentials")
        .assert_session_has("success", "Exchange API credentials permanently shredded.");

    assert!(ExchangeAccount::find(first_account.id).await?.is_none());
    assert!(ExchangeCredentialSecret::find(first_account.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn requires_passphrase_is_enforced_and_exchange_account_factory_works(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    // Activate OKX_SWAP (requires_passphrase = true) in test transaction to verify passphrase guard
    let mut okx = Exchange::first_where(Exchange::code.eq("OKX_SWAP"))
        .await?
        .expect("OKX_SWAP exchange seeded by migration");
    laravel::model::update!(okx { is_active: true }).await?;

    app.post("/api/v1/users/credentials")
        .acting_as(&user)
        .json(json!({
            "exchange_code": "OKX_SWAP",
            "label": "OKX Missing Passphrase",
            "api_key": "okxValidKey123456",
            "api_secret": "okxValidSecret123456",
        }))
        .await
        .assert_status(422)
        .assert_invalid(&["passphrase"]);

    // Verify ExchangeAccountFactory creates valid default/testnet records
    let factory_account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .testnet()
        .default_account()
        .create()
        .await?;
    assert_eq!(factory_account.user_id, user.id);
    assert!(factory_account.is_testnet);
    assert!(factory_account.is_default);
    assert!(!factory_account.can_withdraw);

    Ok(())
}

#[laravel::test]
async fn credential_creation_rate_limits_repeated_attempts_with_429(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for _ in 0..5 {
        app.post("/api/v1/users/credentials")
            .acting_as(&user)
            .json(json!({
                "exchange_code": "UNKNOWN_EXCHANGE",
                "label": "Throttle Probe",
                "api_key": "valid_key_123456",
                "api_secret": "secret-123456",
            }))
            .await
            .assert_status(400);
    }

    app.post("/api/v1/users/credentials")
        .acting_as(&user)
        .json(json!({
            "exchange_code": "MOCK",
            "label": "Blocked 6th",
            "api_key": "valid_key_123456",
            "api_secret": "secret-123456",
        }))
        .await
        .assert_status(429);

    for _ in 0..5 {
        app.post("/credentials")
            .acting_as(&user)
            .from("/credentials")
            .form(json!({
                "exchange_code": "UNKNOWN_EXCHANGE",
                "label": "Web Throttle Probe",
                "api_key": "valid_key_123456",
                "api_secret": "secret-123456",
            }))
            .await
            .assert_status(302);
    }

    app.post("/credentials")
        .acting_as(&user)
        .header("accept", "application/json")
        .form(json!({
            "exchange_code": "MOCK",
            "label": "Blocked Web 6th",
            "api_key": "valid_key_123456",
            "api_secret": "secret-123456",
        }))
        .await
        .assert_status(429);

    Ok(())
}

#[tokio::test]
async fn crypto_vault_fails_closed_when_master_key_missing_or_iterations_too_low() -> laravel::Result<()> {
    let missing_key_app = app::testing::configure()
        .with_envs([
            ("VAULT_MASTER_KEY", ""),
            ("APP_KEY", "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="),
        ])
        .create();

    let missing_res = missing_key_app.scope(async || CryptoVault::from_env()).await;
    assert!(
        matches!(missing_res, Err(VaultError::MissingMasterKey)),
        "CryptoVault::from_env must fail closed without APP_KEY or test fallback, got: {missing_res:?}"
    );

    let low_iter_app = app::testing::configure()
        .with_env("VAULT_PBKDF2_ITERATIONS", "10000")
        .create();

    let iter_res = low_iter_app.scope(async || CryptoVault::from_env()).await;
    assert!(
        matches!(iter_res, Err(VaultError::InvalidIterations)),
        "CryptoVault::from_env must reject iterations below DEFAULT_PBKDF2_ITERATIONS outside #[cfg(test)], got: {iter_res:?}"
    );

    Ok(())
}

#[laravel::test]
async fn web_credentials_enforce_cross_user_404_without_mutating_target(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let intruder = User::factory().create().await?;

    let first_res = app
        .post("/api/v1/users/credentials")
        .acting_as(&owner)
        .json(json!({
            "exchange_code": "MOCK",
            "label": "Owner Default Key",
            "is_testnet": true,
            "is_default": true,
            "api_key": "mockOwnerFirstKey12345",
            "api_secret": "mockOwnerFirstSecret12345",
        }))
        .await;
    first_res.assert_status(201);
    let first_id: laravel::str::Uuid = first_res.json()["data"]["exchange_account"]["id"]
        .as_str()
        .expect("first account id")
        .parse()
        .expect("valid uuid");

    let second_res = app
        .post("/api/v1/users/credentials")
        .acting_as(&owner)
        .json(json!({
            "exchange_code": "MOCK",
            "label": "Owner Secondary Key",
            "is_testnet": true,
            "is_default": false,
            "api_key": "mockOwnerSecondKey12345",
            "api_secret": "mockOwnerSecondSecret12345",
        }))
        .await;
    second_res.assert_status(201);
    let second_id: laravel::str::Uuid = second_res.json()["data"]["exchange_account"]["id"]
        .as_str()
        .expect("second account id")
        .parse()
        .expect("valid uuid");

    app.post(format!("/credentials/{second_id}/default"))
        .acting_as(&intruder)
        .from("/credentials")
        .await
        .assert_status(404);

    app.delete(format!("/credentials/{first_id}"))
        .acting_as(&intruder)
        .from("/credentials")
        .await
        .assert_status(404);

    let first_after = ExchangeAccount::find_or_fail(first_id).await?;
    let second_after = ExchangeAccount::find_or_fail(second_id).await?;
    assert!(first_after.is_default, "owner default account must remain default");
    assert!(
        !second_after.is_default,
        "owner secondary account must stay non-default"
    );
    assert!(ExchangeCredentialSecret::find(first_id).await?.is_some());
    assert!(ExchangeCredentialSecret::find(second_id).await?.is_some());

    Ok(())
}
