use std::str::FromStr;
use std::sync::Arc;

use app::exchange::connectors::binance::client::BinanceClientConfig;
use app::exchange::{
    AccountSnapshot, ConnectorRegistry, ExchangeConnector, ExchangeProvider, IncomeRecord, IncomeType, MockConnector,
    PositionInfo, PositionSide,
};
use app::models::{Exchange, ExchangeAccount, ExchangeCredentialSecret, User};
use app::services::crypto_vault::{CryptoVault, SecretString};
use laravel::testing::prelude::*;
use rust_decimal::Decimal;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn dec(value: &str) -> Decimal {
    Decimal::from_str(value).expect("valid decimal")
}

async fn binance_exchange_id() -> laravel::Result<i16> {
    let exchange = Exchange::first_where(Exchange::code.eq("BINANCE_FUTURES"))
        .await?
        .expect("BINANCE_FUTURES exchange seeded by migration");
    Ok(exchange.id)
}

async fn create_exchange_account(
    user: &User,
    label: &str,
    is_testnet: bool,
    is_default: bool,
    is_active: bool,
) -> laravel::Result<ExchangeAccount> {
    let exchange_id = binance_exchange_id().await?;
    ExchangeAccount::factory()
        .for_(ExchangeAccount::user, user)
        .state({
            let label = label.to_owned();
            move |a, _| {
                a.exchange_id(exchange_id)
                    .label(label.clone())
                    .is_testnet(is_testnet)
                    .is_default(is_default)
                    .is_active(is_active)
            }
        })
        .create()
        .await
}

async fn attach_encrypted_secret(
    account: &ExchangeAccount,
    user_id: u64,
    api_key: &str,
    api_secret: &str,
    passphrase: Option<&str>,
) -> laravel::Result<()> {
    let encrypted = CryptoVault::encrypt_credentials_async(
        user_id,
        SecretString::new(api_key),
        SecretString::new(api_secret),
        passphrase.map(SecretString::new),
    )
    .await
    .map_err(|err| laravel::Error::msg(format!("vault encrypt failed: {err}")))?;

    let mut create_secret = ExchangeCredentialSecret::create()
        .exchange_account_id(account.id)
        .api_key_masked(encrypted.api_key_masked)
        .encrypted_api_key(encrypted.encrypted_api_key)
        .encrypted_api_secret(encrypted.encrypted_api_secret)
        .api_key_iv(encrypted.api_key_iv)
        .api_secret_iv(encrypted.api_secret_iv)
        .api_key_auth_tag(encrypted.api_key_auth_tag)
        .api_secret_auth_tag(encrypted.api_secret_auth_tag)
        .key_salt(encrypted.key_salt)
        .encryption_version(encrypted.encryption_version);

    if let (Some(ct), Some(iv), Some(tag)) = (
        encrypted.encrypted_passphrase,
        encrypted.passphrase_iv,
        encrypted.passphrase_auth_tag,
    ) {
        create_secret = create_secret
            .encrypted_passphrase(ct)
            .passphrase_iv(iv)
            .passphrase_auth_tag(tag);
    }

    create_secret.await?;
    Ok(())
}

fn make_income(
    symbol: &str,
    income_type: IncomeType,
    income: &str,
    asset: &str,
    time_ms: i64,
    tran_id: &str,
) -> IncomeRecord {
    IncomeRecord {
        symbol: symbol.to_owned(),
        income_type,
        income: dec(income),
        asset: asset.to_owned(),
        info: String::new(),
        time_ms,
        tran_id: Some(tran_id.to_owned()),
    }
}

fn make_position(
    symbol: &str,
    position_side: PositionSide,
    position_amt: &str,
    entry_price: &str,
    mark_price: &str,
    unrealized_pnl: &str,
    initial_margin: &str,
) -> PositionInfo {
    let amt = dec(position_amt);
    let mark = dec(mark_price);
    PositionInfo {
        symbol: symbol.to_owned(),
        position_side,
        position_amt: amt,
        entry_price: dec(entry_price),
        break_even_price: dec(entry_price),
        mark_price: mark,
        unrealized_pnl: dec(unrealized_pnl),
        liquidation_price: dec("50000"),
        isolated_margin: Decimal::ZERO,
        notional: amt * mark,
        margin_asset: "USDT".to_owned(),
        initial_margin: dec(initial_margin),
        maint_margin: dec("10"),
        update_time_ms: 1_767_300_000_000,
    }
}

#[laravel::test]
async fn user_without_active_exchange_accounts_gets_zeroed_empty_response(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    // Inactive accounts must be ignored by default resolution.
    create_exchange_account(&user, "Disabled Account", false, true, false).await?;

    let res = app.get("/api/v1/exchanges/balance").acting_as(&user).await;

    res.assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.account", serde_json::Value::Null)
        .assert_json_path("data.period", "24h")
        .assert_json_path("data.currency", "USDT")
        .assert_json_path("data.wallet_balance", "0")
        .assert_json_path("data.available_balance", "0")
        .assert_json_path("data.total_margin_balance", "0")
        .assert_json_path("data.total_initial_margin", "0")
        .assert_json_path("data.total_maint_margin", "0")
        .assert_json_path("data.unrealized_pnl", "0")
        .assert_json_path("data.realized_pnl.gross_realized_pnl", "0")
        .assert_json_path("data.realized_pnl.commission", "0")
        .assert_json_path("data.realized_pnl.funding_fee", "0")
        .assert_json_path("data.realized_pnl.net_realized_pnl", "0")
        .assert_json_path("data.realized_pnl.trade_count", 0)
        .assert_json_path("data.realized_pnl.truncated", false)
        .assert_json_path("data.positions", serde_json::json!([]))
        .assert_json_path("data.cached", false);

    Ok(())
}

#[laravel::test]
async fn active_exchange_balance_computes_gross_net_pnl_non_usdt_assets_and_positions(
    app: Application,
) -> laravel::Result<()> {
    app.freeze_time();
    let user = User::factory().create().await?;
    let account = create_exchange_account(&user, "Binance Main", false, true, true).await?;

    let now_ms = laravel::now().timestamp().as_millisecond();
    let mock = Arc::new(MockConnector::new(false));
    mock.set_account_snapshot(AccountSnapshot {
        total_margin_balance: dec("10626.00"),
        available_balance: dec("9800.10"),
        wallet_balance: dec("10500.25"),
        unrealized_pnl: dec("125.75"),
        total_initial_margin: dec("700.15"),
        total_maint_margin: dec("42.50"),
        can_trade: true,
        multi_assets_margin: false,
        update_time_ms: Some(now_ms),
    });
    mock.set_positions(vec![
        make_position("DOGEUSDT", PositionSide::Both, "0", "0", "0.20", "0", "0"),
        make_position("BTCUSDT", PositionSide::Long, "0.05", "64000", "65000", "50", "500"),
        make_position("ETHUSDT", PositionSide::Both, "-1.5", "3200", "3100", "150", "465"),
    ]);
    mock.set_income_history(vec![
        make_income(
            "BTCUSDT",
            IncomeType::RealizedPnl,
            "150.25",
            "USDT",
            now_ms - 60_000,
            "1",
        ),
        make_income(
            "ETHUSDT",
            IncomeType::RealizedPnl,
            "-30.00",
            "USDT",
            now_ms - 50_000,
            "2",
        ),
        make_income("BTCUSDT", IncomeType::Commission, "-4.50", "USDT", now_ms - 40_000, "3"),
        make_income("ETHUSDT", IncomeType::Commission, "-0.015", "BNB", now_ms - 30_000, "4"),
        make_income("BTCUSDT", IncomeType::FundingFee, "-1.75", "USDT", now_ms - 20_000, "5"),
        make_income("", IncomeType::Transfer, "500.00", "USDT", now_ms - 10_000, "6"),
    ]);

    let mut registry = ConnectorRegistry::new();
    registry.register_for(
        ExchangeProvider::BinanceFutures,
        false,
        Arc::clone(&mock) as Arc<dyn ExchangeConnector>,
    );
    app.swap(registry);

    let res = app
        .get("/api/v1/exchanges/balance")
        .acting_as(&user)
        .header("x-trace-id", "trace-balance-ok-001")
        .await;

    res.assert_status(200)
        .assert_header("x-trace-id", "trace-balance-ok-001")
        .assert_json_path("success", true)
        .assert_json_path("data.account.id", account.id.to_string())
        .assert_json_path("data.account.exchange_code", "BINANCE_FUTURES")
        .assert_json_path("data.account.label", "Binance Main")
        .assert_json_path("data.account.is_testnet", false)
        .assert_json_path("data.account.is_default", true)
        .assert_json_path("data.period", "24h")
        .assert_json_path("data.currency", "USDT")
        .assert_json_path("data.wallet_balance", "10500.25")
        .assert_json_path("data.available_balance", "9800.10")
        .assert_json_path("data.total_margin_balance", "10626.00")
        .assert_json_path("data.total_initial_margin", "700.15")
        .assert_json_path("data.total_maint_margin", "42.50")
        .assert_json_path("data.unrealized_pnl", "125.75")
        .assert_json_path("data.realized_pnl.gross_realized_pnl", "120.25")
        .assert_json_path("data.realized_pnl.commission", "-4.50")
        .assert_json_path("data.realized_pnl.funding_fee", "-1.75")
        .assert_json_path("data.realized_pnl.net_realized_pnl", "114.00")
        .assert_json_path("data.realized_pnl.trade_count", 2)
        .assert_json_path("data.realized_pnl.truncated", false)
        .assert_json_path("data.realized_pnl.non_usdt_fee_assets", serde_json::json!(["BNB"]))
        .assert_json_path("data.positions.0.symbol", "ETHUSDT")
        .assert_json_path("data.positions.0.side_label", "SHORT")
        .assert_json_path("data.positions.0.unrealized_roe_pct", "32.26")
        .assert_json_path("data.positions.1.symbol", "BTCUSDT")
        .assert_json_path("data.positions.1.side_label", "LONG")
        .assert_json_path("data.positions.1.unrealized_roe_pct", "10");

    let body_json = res.json();
    let positions = body_json["data"]["positions"].as_array().expect("positions array");
    assert_eq!(positions.len(), 2);

    Ok(())
}

#[laravel::test]
async fn active_exchange_balance_filters_income_by_period_and_switches_owned_accounts(
    app: Application,
) -> laravel::Result<()> {
    app.freeze_time();
    let user = User::factory().create().await?;
    let primary = create_exchange_account(&user, "Primary Mainnet", false, true, true).await?;
    let secondary = create_exchange_account(&user, "Secondary Testnet", true, false, true).await?;

    let now_ms = laravel::now().timestamp().as_millisecond();
    let hour_ms = 60 * 60 * 1_000_i64;
    let day_ms = 24 * hour_ms;

    let primary_mock = Arc::new(MockConnector::new(false));
    primary_mock.set_account_snapshot(AccountSnapshot {
        total_margin_balance: dec("1000"),
        available_balance: dec("900"),
        wallet_balance: dec("1000"),
        unrealized_pnl: dec("0"),
        total_initial_margin: dec("100"),
        total_maint_margin: dec("10"),
        can_trade: true,
        multi_assets_margin: false,
        update_time_ms: Some(now_ms),
    });
    primary_mock.set_income_history(vec![
        make_income(
            "BTCUSDT",
            IncomeType::RealizedPnl,
            "10.00",
            "USDT",
            now_ms - 2 * hour_ms,
            "t1",
        ),
        make_income(
            "BTCUSDT",
            IncomeType::Commission,
            "-1.00",
            "USDT",
            now_ms - 2 * hour_ms,
            "t2",
        ),
        make_income(
            "ETHUSDT",
            IncomeType::RealizedPnl,
            "25.00",
            "USDT",
            now_ms - 3 * day_ms,
            "t3",
        ),
        make_income(
            "ETHUSDT",
            IncomeType::Commission,
            "-2.00",
            "USDT",
            now_ms - 3 * day_ms,
            "t4",
        ),
        make_income(
            "SOLUSDT",
            IncomeType::RealizedPnl,
            "40.00",
            "USDT",
            now_ms - 15 * day_ms,
            "t5",
        ),
        make_income(
            "SOLUSDT",
            IncomeType::FundingFee,
            "-3.00",
            "USDT",
            now_ms - 15 * day_ms,
            "t6",
        ),
        make_income(
            "BTCUSDT",
            IncomeType::RealizedPnl,
            "999.00",
            "USDT",
            now_ms - 45 * day_ms,
            "t7",
        ),
    ]);

    let secondary_mock = Arc::new(MockConnector::new(true));
    secondary_mock.set_account_snapshot(AccountSnapshot {
        total_margin_balance: dec("5555"),
        available_balance: dec("5000"),
        wallet_balance: dec("5555"),
        unrealized_pnl: dec("0"),
        total_initial_margin: dec("0"),
        total_maint_margin: dec("0"),
        can_trade: true,
        multi_assets_margin: false,
        update_time_ms: Some(now_ms),
    });

    let mut registry = ConnectorRegistry::new();
    registry.register_for(
        ExchangeProvider::BinanceFutures,
        false,
        Arc::clone(&primary_mock) as Arc<dyn ExchangeConnector>,
    );
    registry.register_for(
        ExchangeProvider::BinanceFutures,
        true,
        Arc::clone(&secondary_mock) as Arc<dyn ExchangeConnector>,
    );
    app.swap(registry);

    app.get("/api/v1/exchanges/balance?period=24h")
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_json_path("data.account.id", primary.id.to_string())
        .assert_json_path("data.period", "24h")
        .assert_json_path("data.realized_pnl.gross_realized_pnl", "10.00")
        .assert_json_path("data.realized_pnl.net_realized_pnl", "9.00")
        .assert_json_path("data.realized_pnl.trade_count", 1);

    app.get("/api/v1/exchanges/balance?period=7d")
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_json_path("data.period", "7d")
        .assert_json_path("data.realized_pnl.gross_realized_pnl", "35.00")
        .assert_json_path("data.realized_pnl.net_realized_pnl", "32.00")
        .assert_json_path("data.realized_pnl.trade_count", 2);

    app.get("/api/v1/exchanges/balance?period=30d")
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_json_path("data.period", "30d")
        .assert_json_path("data.realized_pnl.gross_realized_pnl", "75.00")
        .assert_json_path("data.realized_pnl.net_realized_pnl", "69.00")
        .assert_json_path("data.realized_pnl.trade_count", 3);

    app.get(format!(
        "/api/v1/exchanges/balance?exchange_account_id={}&refresh=true",
        secondary.id
    ))
    .acting_as(&user)
    .await
    .assert_status(200)
    .assert_json_path("data.account.id", secondary.id.to_string())
    .assert_json_path("data.account.label", "Secondary Testnet")
    .assert_json_path("data.account.is_testnet", true)
    .assert_json_path("data.wallet_balance", "5555")
    .assert_json_path("data.cached", false);

    Ok(())
}

#[laravel::test]
async fn security_unauthenticated_request_returns_401(app: Application) -> laravel::Result<()> {
    app.get("/api/v1/exchanges/balance").await.assert_status(401);
    Ok(())
}

#[laravel::test]
async fn security_idor_cross_tenant_account_returns_404_with_zero_leakage(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let attacker = User::factory().create().await?;
    let owner_account = create_exchange_account(&owner, "Owner Secret Desk", false, true, true).await?;

    let res = app
        .get(format!(
            "/api/v1/exchanges/balance?exchange_account_id={}",
            owner_account.id
        ))
        .acting_as(&attacker)
        .await;

    res.assert_status(404)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "EXCHANGE_ACCOUNT_NOT_FOUND");
    assert!(!res.text().contains("Owner Secret Desk"));
    assert!(!res.text().contains(&owner_account.id.to_string()));

    Ok(())
}

#[laravel::test]
async fn security_inactive_account_query_returns_404(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let inactive = create_exchange_account(&user, "Revoked Account", false, false, false).await?;

    let res = app
        .get(format!("/api/v1/exchanges/balance?exchange_account_id={}", inactive.id))
        .acting_as(&user)
        .await;

    res.assert_status(404)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "EXCHANGE_ACCOUNT_NOT_FOUND");

    Ok(())
}

#[laravel::test]
async fn security_responses_never_leak_api_keys_secrets_or_signatures_on_success_or_errors(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let account = create_exchange_account(&user, "Vaulted Live Account", false, true, true).await?;
    let canary_key_buf = format!("{}{}", "canary-pub-", 99887766);
    let canary_secret_buf = format!("{}{}", "canary-priv-", 55443322);
    let canary_passphrase_buf = format!("{}{}", "canary-pass-", 112233);
    let canary_key = canary_key_buf.as_str();
    let canary_secret = canary_secret_buf.as_str();
    let canary_passphrase = canary_passphrase_buf.as_str();
    attach_encrypted_secret(&account, user.id, canary_key, canary_secret, Some(canary_passphrase)).await?;

    let server = MockServer::start().await;

    let mut cfg = BinanceClientConfig::with_urls(server.uri(), server.uri(), server.uri());
    cfg.base_backoff_ms = 1;
    cfg.max_retries = 0;

    let registry = ConnectorRegistry::new().with_driver("live").with_binance_config(cfg);
    app.swap(registry);

    // 1. Live success response check
    {
        let _acc = Mock::given(method("GET"))
            .and(path("/fapi/v3/account"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "totalInitialMargin": "10.00",
                "totalMaintMargin": "2.00",
                "totalWalletBalance": "2500.00",
                "totalUnrealizedProfit": "15.00",
                "totalMarginBalance": "2515.00",
                "availableBalance": "2490.00"
            })))
            .mount_as_scoped(&server)
            .await;
        let _cfg = Mock::given(method("GET"))
            .and(path("/fapi/v1/accountConfig"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "feeTier": 0,
                "canTrade": true,
                "dualSidePosition": false,
                "multiAssetsMargin": false
            })))
            .mount_as_scoped(&server)
            .await;
        let _pos = Mock::given(method("GET"))
            .and(path("/fapi/v3/positionRisk"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount_as_scoped(&server)
            .await;
        let _inc = Mock::given(method("GET"))
            .and(path("/fapi/v1/income"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount_as_scoped(&server)
            .await;

        let ok_res = app.get("/api/v1/exchanges/balance").acting_as(&user).await;
        ok_res
            .assert_status(200)
            .assert_json_path("success", true)
            .assert_json_path("data.wallet_balance", "2500.00")
            .assert_json_missing_path("data.account.api_key")
            .assert_json_missing_path("data.account.api_secret")
            .assert_json_missing_path("data.account.passphrase")
            .assert_json_missing_path("data.account.encrypted_api_key")
            .assert_json_missing_path("data.account.encrypted_api_secret")
            .assert_json_missing_path("data.account.api_key_iv")
            .assert_json_missing_path("data.account.key_salt");

        let body = ok_res.text();
        for forbidden in [
            canary_key,
            canary_secret,
            canary_passphrase,
            "api_key",
            "api_secret",
            "passphrase",
            "signature",
            "encrypted_api_key",
            "encrypted_api_secret",
        ] {
            assert!(!body.contains(forbidden), "success response leaked `{forbidden}`");
        }
    }

    // 2. Authentication error path (-2015) -> 422 EXCHANGE_AUTHENTICATION_FAILED
    {
        let _auth_err = Mock::given(method("GET"))
            .and(path("/fapi/v3/account"))
            .respond_with(ResponseTemplate::new(401).set_body_json(serde_json::json!({
                "code": -2015,
                "msg": format!("Invalid API-key {canary_key}")
            })))
            .mount_as_scoped(&server)
            .await;
        let _cfg = Mock::given(method("GET"))
            .and(path("/fapi/v1/accountConfig"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "feeTier": 0, "canTrade": true, "dualSidePosition": false, "multiAssetsMargin": false
            })))
            .mount_as_scoped(&server)
            .await;
        let _pos = Mock::given(method("GET"))
            .and(path("/fapi/v3/positionRisk"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount_as_scoped(&server)
            .await;
        let _inc = Mock::given(method("GET"))
            .and(path("/fapi/v1/income"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount_as_scoped(&server)
            .await;

        let err_res = app.get("/api/v1/exchanges/balance").acting_as(&user).await;
        err_res
            .assert_status(422)
            .assert_json_path("success", false)
            .assert_json_path("error.code", "EXCHANGE_AUTHENTICATION_FAILED");
        let err_body = err_res.text();
        assert!(!err_body.contains(canary_key));
        assert!(!err_body.contains(canary_secret));
        assert!(!err_body.contains("signature="));
    }

    // 3. Rate limit path (429) -> 429 EXCHANGE_RATE_LIMITED
    {
        let _rl = Mock::given(method("GET"))
            .and(path("/fapi/v3/account"))
            .respond_with(ResponseTemplate::new(429).set_body_json(serde_json::json!({
                "code": -1003,
                "msg": "Too many requests"
            })))
            .mount_as_scoped(&server)
            .await;
        let _cfg = Mock::given(method("GET"))
            .and(path("/fapi/v1/accountConfig"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "feeTier": 0, "canTrade": true, "dualSidePosition": false, "multiAssetsMargin": false
            })))
            .mount_as_scoped(&server)
            .await;
        let _pos = Mock::given(method("GET"))
            .and(path("/fapi/v3/positionRisk"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount_as_scoped(&server)
            .await;
        let _inc = Mock::given(method("GET"))
            .and(path("/fapi/v1/income"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount_as_scoped(&server)
            .await;

        app.get("/api/v1/exchanges/balance")
            .acting_as(&user)
            .await
            .assert_status(429)
            .assert_json_path("error.code", "EXCHANGE_RATE_LIMITED");
    }

    // 4. Upstream 503 error path -> 502 EXCHANGE_UPSTREAM_ERROR without secret echo
    {
        let _up = Mock::given(method("GET"))
            .and(path("/fapi/v3/account"))
            .respond_with(ResponseTemplate::new(503).set_body_string(format!("upstream boom secret={canary_secret}")))
            .mount_as_scoped(&server)
            .await;
        let _cfg = Mock::given(method("GET"))
            .and(path("/fapi/v1/accountConfig"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "feeTier": 0, "canTrade": true, "dualSidePosition": false, "multiAssetsMargin": false
            })))
            .mount_as_scoped(&server)
            .await;
        let _pos = Mock::given(method("GET"))
            .and(path("/fapi/v3/positionRisk"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount_as_scoped(&server)
            .await;
        let _inc = Mock::given(method("GET"))
            .and(path("/fapi/v1/income"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount_as_scoped(&server)
            .await;

        let bad_gw = app.get("/api/v1/exchanges/balance").acting_as(&user).await;
        bad_gw
            .assert_status(502)
            .assert_json_path("success", false)
            .assert_json_path("error.code", "EXCHANGE_UPSTREAM_ERROR");
        let gw_body = bad_gw.text();
        assert!(!gw_body.contains(canary_key));
        assert!(!gw_body.contains(canary_secret));
        assert!(!gw_body.contains("signature="));
    }

    Ok(())
}

#[laravel::test]
async fn security_malformed_uuid_and_malicious_period_inputs_return_422_never_500(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let _account = create_exchange_account(&user, "Default Account", false, true, true).await?;

    let malicious_ids = [
        "../../etc/passwd",
        "' OR 1=1--",
        "not-a-uuid",
        "00000000-0000-0000-0000-00000000000z",
    ];
    for payload in malicious_ids {
        let encoded = serde_urlencoded::to_string([("exchange_account_id", payload)]).unwrap();
        let res = app
            .get(format!("/api/v1/exchanges/balance?{encoded}"))
            .acting_as(&user)
            .await;

        res.assert_status(422)
            .assert_json_path("success", false)
            .assert_json_path("error.code", "INVALID_EXCHANGE_ACCOUNT_ID");
    }

    let malicious_periods = ["24h;DROP TABLE exchange_accounts;--", "100y", "123456789", "../30d"];
    for payload in malicious_periods {
        let encoded = serde_urlencoded::to_string([("period", payload)]).unwrap();
        let res = app
            .get(format!("/api/v1/exchanges/balance?{encoded}"))
            .acting_as(&user)
            .await;

        res.assert_status(422)
            .assert_json_path("success", false)
            .assert_json_path("error.code", "INVALID_PERIOD");
    }

    Ok(())
}

#[laravel::test]
async fn security_exchange_balance_enforces_per_minute_throttle_of_30(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other_user = User::factory().create().await?;

    for _ in 0..30 {
        app.get("/api/v1/exchanges/balance")
            .acting_as(&user)
            .await
            .assert_status(200);
    }

    app.get("/api/v1/exchanges/balance")
        .acting_as(&user)
        .await
        .assert_status(429);

    // Per-user throttle bucket isolation ensures another user is not impacted.
    app.get("/api/v1/exchanges/balance")
        .acting_as(&other_user)
        .await
        .assert_status(200);

    Ok(())
}
