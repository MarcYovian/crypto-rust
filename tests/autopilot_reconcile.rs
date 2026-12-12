use std::str::FromStr;
use std::sync::Arc;

use app::actions::autopilot;
use app::exchange::connectors::mock::{MockConnector, MockFault};
use app::exchange::registry::ConnectorRegistry;
use app::exchange::types::{ExchangeProvider, LeverageBracket, OrderSide, PositionInfo, PositionSide, SymbolRules};
use app::models::{ExchangeAccount, Instrument, Order, Signal, Trade, User, UserTradingProfile};
use laravel::db;
use laravel::numeric::Decimal as DbDecimal;
use laravel::testing::prelude::*;
use rust_decimal::Decimal;

fn db_dec(s: &str) -> DbDecimal {
    s.parse::<DbDecimal>().expect("valid laravel decimal")
}

fn dec(s: &str) -> Decimal {
    Decimal::from_str(s).expect("valid rust_decimal")
}

fn make_rules(symbol: &str) -> SymbolRules {
    SymbolRules {
        symbol: symbol.to_owned(),
        base_asset: symbol.trim_end_matches("USDT").to_owned(),
        quote_asset: "USDT".to_owned(),
        margin_asset: "USDT".to_owned(),
        status: "TRADING".to_owned(),
        contract_type: "PERPETUAL".to_owned(),
        tick_size: dec("0.1"),
        step_size: dec("0.001"),
        min_qty: dec("0.001"),
        max_qty: dec("1000"),
        min_notional: dec("5"),
        price_precision: 1,
        quantity_precision: 3,
        trigger_protect: Some(dec("0.15")),
        max_leverage: 125,
        leverage_brackets: vec![LeverageBracket {
            bracket: 1,
            initial_leverage: 125,
            notional_cap: dec("500000"),
            notional_floor: Decimal::ZERO,
            maint_margin_ratio: dec("0.004"),
            cum: Decimal::ZERO,
        }],
    }
}

struct Setup {
    user: User,
    trade: Trade,
    mock: Arc<MockConnector>,
    registry: ConnectorRegistry,
}

async fn setup_open_trade(mark_price: &str) -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;

    let account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .default_account()
        .create()
        .await?;

    let instrument = Instrument::factory().binance().create().await?;
    let signal = Signal::factory()
        .for_(Signal::user, &user)
        .for_(Signal::instrument, &instrument)
        .state({
            let ticker = instrument.ticker.clone();
            move |s, _| s.exchange_id(2_i16).raw_symbol(ticker.clone())
        })
        .create()
        .await?;

    let trade = Trade::factory()
        .for_(Trade::user, &user)
        .for_(Trade::signal, &signal)
        .for_(Trade::exchange_account, &account)
        .for_(Trade::instrument, &instrument)
        .state(|t, _| {
            t.status("OPEN")
                .side("LONG")
                .position_mode("ONE_WAY")
                .lot_size(db_dec("1.000"))
                .remaining_qty(db_dec("1.000"))
                .current_stop_loss(db_dec("90000.00"))
        })
        .create()
        .await?;

    let mock = Arc::new(MockConnector::new(false));
    mock.set_symbol_rules(make_rules(&instrument.ticker));
    mock.set_mark_price(&instrument.ticker, dec(mark_price));
    mock.set_positions(vec![PositionInfo {
        symbol: instrument.ticker.clone(),
        position_side: PositionSide::Both,
        position_amt: dec("1.0"),
        entry_price: dec("95000"),
        break_even_price: Decimal::ZERO,
        mark_price: dec(mark_price),
        unrealized_pnl: Decimal::ZERO,
        liquidation_price: Decimal::ZERO,
        isolated_margin: Decimal::ZERO,
        notional: dec("95000"),
        margin_asset: "USDT".to_owned(),
        initial_margin: dec("9500"),
        maint_margin: dec("380"),
        update_time_ms: 0,
    }]);

    let mut registry = ConnectorRegistry::new();
    registry.register(ExchangeProvider::Mock, mock.clone());

    Ok(Setup {
        user,
        trade,
        mock,
        registry,
    })
}

async fn insert_stop_order(setup: &Setup) -> laravel::Result<()> {
    let trade_id = setup.trade.id;
    let user_id = i64::try_from(setup.user.id).unwrap_or(0);
    let client_order_id = format!("test-sl-{}", trade_id);
    let quantity = db_dec("1.0");
    let stop_price = db_dec("90000");
    db::query!(
        "INSERT INTO orders
            (id, trade_id, user_id, client_order_id, order_category, order_type, purpose, side,
             position_side, price, trigger_price, quantity, status, reduce_only)
         VALUES (gen_random_uuid(), {trade_id}, {user_id}, {client_order_id},
                 'ALGO_CONDITIONAL', 'STOP_MARKET', 'SL', 'SELL', 'BOTH', NULL, {stop_price}, {quantity}, 'NEW', TRUE)"
    )
    .insert()
    .await?;
    Ok(())
}

#[laravel::test]
async fn reconcile_skips_fail_safe_when_open_orders_cannot_be_fetched(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let setup = setup_open_trade("95000").await?;
    insert_stop_order(&setup).await?;
    setup.mock.inject_fault(MockFault::UpstreamUnavailable);

    let reconciled = autopilot::reconcile_active_trades(&setup.registry).await?;
    assert_eq!(reconciled, 0);

    let trade = Trade::find_or_fail(setup.trade.id).await?;
    assert_eq!(trade.status, "OPEN");
    assert_eq!(trade.remaining_qty, db_dec("1.000"));

    let stop = Order::query()
        .filter(Order::trade_id.eq(setup.trade.id) & Order::purpose.eq("SL"))
        .first()
        .await?
        .expect("stop order");
    assert_eq!(stop.status, "NEW", "partial endpoint failure must not cancel orders");

    Ok(())
}

#[laravel::test]
async fn reconcile_replaces_missing_protective_stop(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let setup = setup_open_trade("95000").await?;

    let reconciled = autopilot::reconcile_active_trades(&setup.registry).await?;
    assert_eq!(reconciled, 1);

    let placed = setup.mock.placed_orders();
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0].side, OrderSide::Sell);
    assert!(placed[0].reduce_only);
    assert_eq!(placed[0].trigger_price, Some(dec("90000")));

    let stop = Order::query()
        .filter(Order::trade_id.eq(setup.trade.id) & Order::purpose.eq("SL"))
        .first()
        .await?
        .expect("restored stop order");
    assert_eq!(stop.status, "NEW");

    let trade = Trade::find_or_fail(setup.trade.id).await?;
    assert_eq!(trade.status, "OPEN");

    Ok(())
}
