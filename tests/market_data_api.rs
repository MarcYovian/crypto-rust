use app::actions::market_data;
use app::models::{Instrument, User};
use laravel::db;
use laravel::numeric::Decimal as DbDecimal;
use laravel::testing::prelude::*;

fn db_dec(value: &str) -> DbDecimal {
    value.parse().expect("valid decimal")
}

#[laravel::test]
async fn market_data_routes_require_authentication(app: Application) -> laravel::Result<()> {
    app.get("/api/v1/market/funding-rates").await.assert_status(401);
    app.get("/api/v1/market/open-interest").await.assert_status(401);
    app.get("/api/v1/market/issues").await.assert_status(401);

    Ok(())
}

#[laravel::test]
async fn funding_rate_and_open_interest_history_round_trip(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;
    let instrument_id = instrument.id;
    let ticker = instrument.ticker.clone();

    let funding_rate = db_dec("0.00010000");
    let mark_price = db_dec("65000.12345678");
    db::query!(
        "INSERT INTO market_funding_rates (instrument_id, funding_time, funding_rate, mark_price)
         VALUES ({instrument_id}, to_timestamp(1765000000), {funding_rate}, {mark_price})"
    )
    .insert()
    .await?;

    let sum = db_dec("12345.67890000");
    let sum_value = db_dec("800000000.00000000");
    db::query!(
        "INSERT INTO market_open_interest
            (instrument_id, sampled_at, sum_open_interest, sum_open_interest_val)
         VALUES ({instrument_id}, to_timestamp(1765000300), {sum}, {sum_value})"
    )
    .insert()
    .await?;

    let funding = app
        .get(format!("/api/v1/market/funding-rates?symbol={ticker}"))
        .acting_as(&user)
        .await;
    funding
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.funding_rates.0.instrument_id", instrument_id)
        .assert_json_path("data.funding_rates.0.ticker", ticker.clone())
        .assert_json_path("data.funding_rates.0.funding_time_ms", 1_765_000_000_000i64)
        .assert_json_path("data.funding_rates.0.funding_rate", "0.00010000");

    let oi = app
        .get(format!("/api/v1/market/open-interest?instrument_id={instrument_id}"))
        .acting_as(&user)
        .await;
    oi.assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.open_interest.0.instrument_id", instrument_id)
        .assert_json_path("data.open_interest.0.sampled_at_ms", 1_765_000_300_000i64)
        .assert_json_path("data.open_interest.0.sum_open_interest", "12345.67890000");

    Ok(())
}

#[laravel::test]
async fn market_data_issues_are_listed_newest_first(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;
    let instrument_id = instrument.id;

    market_data::record_issue(
        instrument_id,
        "1m",
        "GAP",
        Some(1_765_000_000_000),
        Some(1_765_000_120_000),
        Some("missing bars"),
    )
    .await?;
    market_data::record_issue(instrument_id, "5m", "ZERO_VOLUME", None, None, None).await?;

    let res = app
        .get(format!("/api/v1/market/issues?instrument_id={instrument_id}"))
        .acting_as(&user)
        .await;

    let body = res.assert_status(200).assert_json_path("success", true);
    let issues = body.json()["data"]["issues"].as_array().expect("issues").clone();
    assert_eq!(issues.len(), 2);
    assert_eq!(issues[0]["tf"], "5m");
    assert_eq!(issues[0]["issue_type"], "ZERO_VOLUME");
    assert_eq!(issues[1]["issue_type"], "GAP");
    assert_eq!(issues[1]["start_time_ms"], 1_765_000_000_000i64);

    let listed = market_data::list_issues(Some(instrument_id), Some(10)).await?;
    assert_eq!(listed.len(), 2);

    Ok(())
}
