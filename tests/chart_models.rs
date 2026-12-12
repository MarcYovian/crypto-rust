use app::models::{ChartLayout, ChartLayoutPolicy, Instrument, LayoutIndicator, User};
use laravel::auth::Access;
use laravel::testing::prelude::*;

#[laravel::test]
async fn instrument_factory_and_exchange_relationship_work(_app: Application) -> laravel::Result<()> {
    let mock_instrument = Instrument::factory().create().await?;
    assert_eq!(mock_instrument.exchange_id, 2);
    assert!(mock_instrument.is_active);
    assert_eq!(mock_instrument.asset_type, "CRYPTO");
    assert_eq!(mock_instrument.quote_currency, "USDT");

    let binance_inactive = Instrument::factory().binance().inactive().create().await?;
    assert_eq!(binance_inactive.exchange_id, 1);
    assert!(!binance_inactive.is_active);

    let exchange = binance_inactive.exchange().first().await?.expect("exchange");
    assert_eq!(exchange.code, "BINANCE_FUTURES");

    Ok(())
}

#[laravel::test]
async fn chart_layout_and_indicators_factories_work(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;

    let layout = ChartLayout::factory()
        .recycle(&user)
        .recycle(&instrument)
        .has(ChartLayout::indicators, LayoutIndicator::factory().count(2))
        .create()
        .await?;

    assert_eq!(layout.user_id, user.id);
    assert_eq!(layout.instrument_id, instrument.id);
    assert_eq!(layout.timeframe, "15m");

    let indicators = layout.indicators().get().await?;
    assert_eq!(indicators.len(), 2);
    for indicator in &indicators {
        assert_eq!(indicator.layout_id, layout.id);
        assert_eq!(indicator.user_id, user.id);
    }

    let standalone = LayoutIndicator::factory().create().await?;
    let standalone_layout = standalone.layout().first().await?.expect("standalone layout");
    assert_eq!(standalone.user_id, standalone_layout.user_id);

    let explicit = LayoutIndicator::factory().for_layout(&layout).create().await?;
    assert_eq!(explicit.layout_id, layout.id);
    assert_eq!(explicit.user_id, layout.user_id);

    Ok(())
}

#[laravel::test]
async fn chart_layout_policy_enforces_owner_only_with_not_found(_app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other_user = User::factory().create().await?;
    let layout = ChartLayout::factory().recycle(&owner).create().await?;

    assert_eq!(ChartLayoutPolicy::view(&owner, &layout), Access::allow());
    assert_eq!(ChartLayoutPolicy::update(&owner, &layout), Access::allow());
    assert_eq!(ChartLayoutPolicy::delete(&owner, &layout), Access::allow());

    assert_eq!(
        ChartLayoutPolicy::view(&other_user, &layout),
        Access::deny_as_not_found()
    );
    assert_eq!(
        ChartLayoutPolicy::update(&other_user, &layout),
        Access::deny_as_not_found()
    );
    assert_eq!(
        ChartLayoutPolicy::delete(&other_user, &layout),
        Access::deny_as_not_found()
    );

    Ok(())
}
