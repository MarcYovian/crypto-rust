use std::sync::Arc;

use app::console::vault_rotate::rotate_vault_secrets;
use app::console::verify_permissions::verify_mainnet_permissions;
use app::exchange::registry::ConnectorRegistry;
use app::models::{Exchange, ExchangeAccount, ExchangeCredentialSecret, TradeEvent, User};
use app::services::crypto_vault::{CryptoVault, EncryptedCredentials, SecretString};
use laravel::testing::prelude::*;

async fn seed_binance_exchange() -> laravel::Result<i16> {
    if let Some(exchange) = Exchange::first_where(Exchange::code.eq("BINANCE_FUTURES")).await? {
        return Ok(exchange.id);
    }
    if let Some(exchange) = Exchange::first_where(Exchange::code.eq("BINANCE")).await? {
        return Ok(exchange.id);
    }

    let exchange = Exchange::create()
        .id(1_i16)
        .code("BINANCE_FUTURES")
        .name("Binance USD-M Futures")
        .market_type("PERPETUAL_FUTURES")
        .requires_passphrase(false)
        .is_active(true)
        .await?;
    Ok(exchange.id)
}

async fn store_secret(account_id: laravel::str::Uuid, enc: &EncryptedCredentials) -> laravel::Result<()> {
    let mut create = ExchangeCredentialSecret::create()
        .exchange_account_id(account_id)
        .api_key_masked(enc.api_key_masked.clone())
        .encrypted_api_key(enc.encrypted_api_key.clone())
        .encrypted_api_secret(enc.encrypted_api_secret.clone())
        .api_key_iv(enc.api_key_iv.clone())
        .api_secret_iv(enc.api_secret_iv.clone())
        .api_key_auth_tag(enc.api_key_auth_tag.clone())
        .api_secret_auth_tag(enc.api_secret_auth_tag.clone())
        .key_salt(enc.key_salt.clone())
        .encryption_version(enc.encryption_version);

    if let (Some(ct), Some(iv), Some(tag)) = (
        enc.encrypted_passphrase.as_ref(),
        enc.passphrase_iv.as_ref(),
        enc.passphrase_auth_tag.as_ref(),
    ) {
        create = create
            .encrypted_passphrase(ct.clone())
            .passphrase_iv(iv.clone())
            .passphrase_auth_tag(tag.clone());
    }

    create.await?;
    Ok(())
}

#[laravel::test]
async fn vault_rotate_reencrypts_previous_key_rows_and_is_idempotent(_app: Application) -> laravel::Result<()> {
    seed_binance_exchange().await?;
    let user = User::factory().create().await?;

    let old_key = b"old-master-key-for-rotation-test-32b!".to_vec();
    let new_key = b"new-master-key-for-rotation-test-32b!".to_vec();

    let old_vault = CryptoVault::new(old_key.clone(), 600_000).unwrap();
    let rotating_vault =
        Arc::new(CryptoVault::with_previous_master_key(new_key.clone(), Some(old_key), 600_000).unwrap());
    let new_only_vault = CryptoVault::new(new_key, 600_000).unwrap();

    let account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .create()
        .await?;

    let api_key = SecretString::new("xK9pRotateKey12345678908mQz");
    let api_secret = SecretString::new("rotate-secret-value-99999999");
    let old_enc = old_vault
        .encrypt_for_user(user.id, &api_key, &api_secret, None)
        .unwrap();
    store_secret(account.id, &old_enc).await?;

    let first_run = rotate_vault_secrets(Arc::clone(&rotating_vault), 10).await?;
    assert_eq!(first_run.rotated, 1);
    assert_eq!(first_run.already_current, 0);
    assert_eq!(first_run.failed, 0);

    let stored = ExchangeCredentialSecret::find_or_fail(account.id).await?;
    assert_ne!(stored.key_salt, old_enc.key_salt);
    assert_ne!(stored.encrypted_api_key, old_enc.encrypted_api_key);

    let rotated_enc = EncryptedCredentials {
        api_key_masked: stored.api_key_masked,
        encrypted_api_key: stored.encrypted_api_key,
        encrypted_api_secret: stored.encrypted_api_secret,
        encrypted_passphrase: stored.encrypted_passphrase,
        api_key_iv: stored.api_key_iv,
        api_secret_iv: stored.api_secret_iv,
        passphrase_iv: stored.passphrase_iv,
        api_key_auth_tag: stored.api_key_auth_tag,
        api_secret_auth_tag: stored.api_secret_auth_tag,
        passphrase_auth_tag: stored.passphrase_auth_tag,
        key_salt: stored.key_salt,
        encryption_version: stored.encryption_version,
    };

    let decrypted = new_only_vault
        .decrypt_for_user(user.id, &rotated_enc)
        .expect("rotated secret must decrypt with new key alone");
    assert_eq!(decrypted.api_key.expose_secret(), api_key.expose_secret());
    assert_eq!(decrypted.api_secret.expose_secret(), api_secret.expose_secret());

    let second_run = rotate_vault_secrets(rotating_vault, 10).await?;
    assert_eq!(second_run.rotated, 0);
    assert_eq!(second_run.already_current, 1);
    assert_eq!(second_run.failed, 0);

    Ok(())
}

fn mock_driver_app() -> Application {
    app::testing::configure()
        .with_env("EXCHANGE_CONNECTOR_DRIVER", "mock")
        .create()
}

#[laravel::test(app = mock_driver_app)]
async fn verify_mainnet_permissions_revokes_withdrawal_drift_and_skips_testnet(
    _app: Application,
) -> laravel::Result<()> {
    seed_binance_exchange().await?;
    let user = User::factory().create().await?;

    let healthy_account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .create()
        .await?;
    let healthy_enc = CryptoVault::encrypt_credentials(
        user.id,
        &SecretString::new("VALID_MAINNET_KEY_123456"),
        &SecretString::new("VALID_MAINNET_SECRET_123456"),
        None,
    )
    .unwrap();
    store_secret(healthy_account.id, &healthy_enc).await?;

    let drifted_account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .create()
        .await?;
    let drifted_enc = CryptoVault::encrypt_credentials(
        user.id,
        &SecretString::new("WITHDRAW_DRIFTED_KEY_123456"),
        &SecretString::new("VALID_MAINNET_SECRET_123456"),
        None,
    )
    .unwrap();
    store_secret(drifted_account.id, &drifted_enc).await?;

    let testnet_account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .testnet()
        .create()
        .await?;
    let testnet_enc = CryptoVault::encrypt_credentials(
        user.id,
        &SecretString::new("WITHDRAW_TESTNET_IGNORED_123"),
        &SecretString::new("VALID_TESTNET_SECRET_123456"),
        None,
    )
    .unwrap();
    store_secret(testnet_account.id, &testnet_enc).await?;

    let report = verify_mainnet_permissions(&ConnectorRegistry::new()).await?;
    assert_eq!(report.checked, 2);
    assert_eq!(report.verified, 1);
    assert_eq!(report.revoked_withdrawal, 1);
    assert_eq!(report.failed, 0);

    let healthy_after = ExchangeAccount::find_or_fail(healthy_account.id).await?;
    assert!(healthy_after.permissions_verified);
    assert!(healthy_after.can_trade);
    assert!(healthy_after.is_active);
    assert!(healthy_after.last_verified_at.is_some());

    let drifted_after = ExchangeAccount::find_or_fail(drifted_account.id).await?;
    assert!(!drifted_after.permissions_verified);
    assert!(!drifted_after.can_trade);
    assert!(!drifted_after.can_withdraw);
    // Keep account active so open-position SL & emergency-close flows are NEVER blocked (RSK-SC-03).
    assert!(drifted_after.is_active);

    let audit = TradeEvent::query()
        .filter(
            TradeEvent::exchange_account_id.eq(drifted_account.id)
                & TradeEvent::event_type.eq("CREDENTIAL_WITHDRAWAL_DRIFT_DETECTED"),
        )
        .first()
        .await?;
    assert!(audit.is_some(), "expected withdrawal drift audit event");

    let testnet_after = ExchangeAccount::find_or_fail(testnet_account.id).await?;
    assert!(testnet_after.permissions_verified);
    assert!(testnet_after.can_trade);

    Ok(())
}
