use std::str::FromStr;
use std::sync::Arc;

use app::actions::execution::{self, ExecutionError};
use app::actions::lifecycle;
use app::exchange::connectors::mock::{MockConnector, MockFault};
use app::exchange::registry::ConnectorRegistry;
use app::exchange::types::{
    AccountSnapshot, ExchangeProvider, LeverageBracket, NormalizedStreamEvent, OrderCategory, OrderSide, OrderStatus,
    OrderType, PositionSide, SymbolRules, UnifiedOrder, WorkingType,
};
use app::models::{
    ExchangeAccount, Instrument, Order, OrderFill, Signal, SignalPolicy, SignalTarget, Trade, TradeEvent, TradeTarget,
    User, UserTradingProfile,
};
use app::services::redis_risk;
use app::testing::TEST_INTERNAL_API_TOKEN;
use laravel::auth::Access;
use laravel::model::update;
use laravel::numeric::Decimal as DbDecimal;
use laravel::str::Uuid;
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

struct TestSetup {
    user: User,
    account: ExchangeAccount,
    instrument: Instrument,
    trade: Trade,
    mock: Arc<MockConnector>,
    registry: ConnectorRegistry,
}

async fn setup_pending_trade(
    proposed_order_type: &str,
    mark_price: Decimal,
    planned_entry: &str,
    stop_loss: &str,
    tp1: &str,
    tp2: &str,
    tp3: &str,
) -> laravel::Result<TestSetup> {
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
    redis_risk::clear_circuit_breaker_data(account.id).await?;

    let instrument = Instrument::factory()
        .state(|i, _| i.exchange_id(2_i16).price_scale(1_i16).volume_scale(3_i16))
        .create()
        .await?;

    let signal = Signal::factory()
        .for_(Signal::user, &user)
        .for_(Signal::instrument, &instrument)
        .state({
            let ticker = instrument.ticker.clone();
            let order_type = proposed_order_type.to_owned();
            let pe = db_dec(planned_entry);
            let sl = db_dec(stop_loss);
            move |s, _| {
                s.exchange_id(2_i16)
                    .raw_symbol(ticker.clone())
                    .entry_target(pe.clone())
                    .stop_loss(sl.clone())
                    .proposed_order_type(order_type.clone())
            }
        })
        .create()
        .await?;

    for (idx, price, alloc) in [(1_i16, tp1, "50.00"), (2_i16, tp2, "30.00"), (3_i16, tp3, "20.00")] {
        SignalTarget::create()
            .signal_id(signal.id)
            .target_index(idx)
            .target_price(db_dec(price))
            .allocation_pct(db_dec(alloc))
            .await?;
    }

    let expires_at = (laravel::now() + 180.seconds()).timestamp();
    let trade = Trade::factory()
        .for_(Trade::user, &user)
        .for_(Trade::signal, &signal)
        .for_(Trade::exchange_account, &account)
        .for_(Trade::instrument, &instrument)
        .state({
            let pe = db_dec(planned_entry);
            let sl = db_dec(stop_loss);
            move |t, _| {
                t.planned_entry(pe.clone())
                    .stop_loss(sl.clone())
                    .current_stop_loss(sl.clone())
                    .approval_expires_at(expires_at)
            }
        })
        .create()
        .await?;

    for (idx, price, alloc, action) in [
        (1_i16, tp1, "50.00", "MOVE_BEP"),
        (2_i16, tp2, "30.00", "MOVE_TRAILING"),
        (3_i16, tp3, "20.00", "NONE"),
    ] {
        TradeTarget::create()
            .trade_id(trade.id)
            .target_index(idx)
            .target_price(db_dec(price))
            .allocation_pct(db_dec(alloc))
            .sl_action_on_hit(action)
            .await?;
    }

    let mock = Arc::new(MockConnector::new(false));
    mock.set_symbol_rules(make_rules(&instrument.ticker));
    mock.set_mark_price(&instrument.ticker, mark_price);

    let mut registry = ConnectorRegistry::new();
    registry.register(ExchangeProvider::Mock, mock.clone());

    Ok(TestSetup {
        user,
        account,
        instrument,
        trade,
        mock,
        registry,
    })
}

#[laravel::test]
async fn rest_api_signals_and_trades_flow_with_1000x_alias_and_tenant_isolation(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other_user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;
    let account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .default_account()
        .create()
        .await?;
    redis_risk::clear_circuit_breaker_data(account.id).await?;

    // 1. Valid 1000x alias signal (PEPE -> 1000PEPEUSDT) -> 201 Created, VALID, trade_id created (PENDING_APPROVAL)
    let parse_res = app
        .post("/api/v1/signals/parse")
        .acting_as(&user)
        .json(json!({
            "raw_message": "Pair: PEPE/USDT\nSide: LONG\nEntry: 0.0100\nSL: 0.0097\nTP1: 0.0103\nTP2: 0.0106\nTP3: 0.0110\nLeverage: 15x",
            "exchange_account_id": account.id,
            "channel_source": "qa-telegram",
        }))
        .await;

    parse_res
        .assert_status(201)
        .assert_json_path("success", true)
        .assert_json_path("data.validation_status", "VALID")
        .assert_json_path("data.symbol", "1000PEPEUSDT")
        .assert_json_path("data.raw_symbol", "PEPE/USDT");

    let parse_body = parse_res.json();
    let trade_id_str = parse_body["data"]["trade_id"]
        .as_str()
        .expect("trade_id must be returned")
        .to_owned();
    let trade_id = Uuid::parse_str(&trade_id_str).expect("valid trade uuid");

    let created_trade = Trade::find_or_fail(trade_id).await?;
    assert_eq!(created_trade.status, "PENDING_APPROVAL");

    // 2. Invalid hierarchy signal (LONG with SL > Entry) -> 422 PRICE_HIERARCHY_INVALID & persisted as REJECTED
    let invalid_res = app
        .post("/api/v1/signals/parse")
        .acting_as(&user)
        .json(json!({
            "raw_message": "Pair: PEPE/USDT\nSide: LONG\nEntry: 0.0100\nSL: 0.0105\nTP1: 0.0110",
            "exchange_account_id": account.id,
        }))
        .await;

    invalid_res
        .assert_status(422)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "PRICE_HIERARCHY_INVALID");

    let rejected_list = app
        .get("/api/v1/signals?validation_status=REJECTED")
        .acting_as(&user)
        .await;
    rejected_list
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.0.validation_status", "REJECTED");

    // 3. Approve via REST API -> OPEN, then verify GET /api/v1/trades and GET /api/v1/trades/{id}
    let approve_res = app
        .post(format!("/api/v1/trades/{trade_id}/approve"))
        .acting_as(&user)
        .await;
    approve_res
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.status", "OPEN");

    let list_res = app.get("/api/v1/trades").acting_as(&user).await;
    list_res
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.0.id", &trade_id_str);

    let detail_res = app.get(format!("/api/v1/trades/{trade_id}")).acting_as(&user).await;
    detail_res
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.id", &trade_id_str);

    let detail_json = detail_res.json();
    let targets = detail_json["data"]["targets"].as_array().expect("targets array");
    assert_eq!(targets.len(), 3);

    let orders = detail_json["data"]["orders"].as_array().expect("orders array");
    assert!(
        orders
            .iter()
            .any(|o| o["order_category"] == "REGULAR" && o["purpose"] == "ENTRY"),
        "TradeDetailDto must include REGULAR ENTRY order"
    );
    assert!(
        orders
            .iter()
            .any(|o| o["order_category"] == "ALGO_CONDITIONAL" && o["purpose"] == "SL"),
        "TradeDetailDto must include ALGO_CONDITIONAL SL order"
    );
    let entry_order = orders
        .iter()
        .find(|o| o["purpose"] == "ENTRY")
        .expect("ENTRY order present");
    assert!(
        !entry_order["fills"].as_array().expect("fills array").is_empty(),
        "ENTRY order must contain fills"
    );

    let events = detail_json["data"]["events"].as_array().expect("events array");
    assert!(!events.is_empty(), "TradeDetailDto must include events");

    // Cross-tenant isolation check -> 404
    app.get(format!("/api/v1/trades/{trade_id}"))
        .acting_as(&other_user)
        .await
        .assert_status(404);

    // 4. Reject flow on a second pending signal -> REJECTED (USER_REJECTED)
    let parse_res_2 = app
        .post("/api/v1/signals/parse")
        .acting_as(&user)
        .json(json!({
            "raw_message": "Pair: PEPE/USDT\nSide: LONG\nEntry: 0.0100\nSL: 0.0097\nTP1: 0.0103\nTP2: 0.0106\nTP3: 0.0110\nLeverage: 15x",
            "exchange_account_id": account.id,
        }))
        .await;
    parse_res_2.assert_status(201);
    let reject_trade_id = parse_res_2.json()["data"]["trade_id"]
        .as_str()
        .expect("second trade_id")
        .to_owned();

    let reject_res = app
        .post(format!("/api/v1/trades/{reject_trade_id}/reject"))
        .acting_as(&user)
        .await;
    reject_res
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.status", "REJECTED")
        .assert_json_path("data.exit_reason", "USER_REJECTED");

    Ok(())
}

#[laravel::test]
async fn concurrent_double_click_approval_prevents_duplicate_entry_orders(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let setup = setup_pending_trade("MARKET", dec("1000"), "1000", "950", "1050", "1100", "1150").await?;

    let (res_a, res_b) = tokio::join!(
        execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry),
        execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry),
    );

    let mut success_count = 0;
    let mut rejected_count = 0;

    for res in [res_a, res_b] {
        match res {
            Ok(trade) => {
                assert_eq!(trade.status, "OPEN");
                success_count += 1;
            }
            Err(ExecutionError::DuplicateActionInProgress | ExecutionError::InvalidTradeState { .. }) => {
                rejected_count += 1;
            }
            Err(other) => panic!("unexpected concurrent approval error: {other:?}"),
        }
    }

    assert_eq!(success_count, 1, "exactly one concurrent approval must succeed");
    assert_eq!(rejected_count, 1, "second concurrent approval must be rejected");

    let db_orders = Order::query().filter(Order::trade_id.eq(setup.trade.id)).get().await?;
    assert_eq!(db_orders.len(), 2, "must have only 1 ENTRY and 1 SL order in DB");

    let mock_orders = setup.mock.placed_orders();
    assert_eq!(
        mock_orders.len(),
        2,
        "MockConnector must record 0 duplicate entry orders (only 1 ENTRY + 1 SL)"
    );

    Ok(())
}

#[laravel::test]
async fn fail_closed_sl_fault_injection_flattens_and_records_event(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let setup = setup_pending_trade("MARKET", dec("1000"), "1000", "950", "1050", "1100", "1150").await?;
    setup.mock.inject_fault(MockFault::FailSlPlacement);

    let err = execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry)
        .await
        .expect_err("FailSlPlacement must fail closed");
    assert!(matches!(err, ExecutionError::BracketDeploymentFailed(_)));

    let failed_trade = Trade::find_or_fail(setup.trade.id).await?;
    assert_eq!(failed_trade.status, "FAILED");
    assert_eq!(failed_trade.exit_reason.as_deref(), Some("SL_PLACEMENT_FLATTEN"));
    assert_eq!(failed_trade.remaining_qty, db_dec("0"));

    let flatten_order = Order::query()
        .filter(Order::trade_id.eq(setup.trade.id) & Order::purpose.eq("EMERGENCY_FLATTEN"))
        .first()
        .await?;
    assert!(flatten_order.is_some(), "EMERGENCY_FLATTEN order must be persisted");

    let flatten_event = TradeEvent::query()
        .filter(TradeEvent::trade_id.eq(setup.trade.id) & TradeEvent::event_type.eq("SL_PLACEMENT_FLATTEN"))
        .first()
        .await?;
    assert!(
        flatten_event.is_some(),
        "SL_PLACEMENT_FLATTEN event must be recorded in trade_events"
    );

    Ok(())
}

#[laravel::test]
async fn internal_stream_events_endpoint_enforces_token_and_dispatches_order_update(
    app: Application,
) -> laravel::Result<()> {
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
    redis_risk::clear_circuit_breaker_data(account.id).await?;

    let instrument = match Instrument::query()
        .filter(Instrument::ticker.eq("BTCUSDT") & Instrument::exchange_id.eq(2_i16))
        .first()
        .await?
    {
        Some(inst) => inst,
        None => {
            Instrument::factory()
                .state(|i, _| {
                    i.exchange_id(2_i16)
                        .ticker("BTCUSDT")
                        .base_currency("BTC")
                        .quote_currency("USDT")
                        .price_scale(1_i16)
                        .volume_scale(3_i16)
                })
                .create()
                .await?
        }
    };

    let signal = Signal::factory()
        .for_(Signal::user, &user)
        .for_(Signal::instrument, &instrument)
        .state(|s, _| {
            s.exchange_id(2_i16)
                .raw_symbol("BTCUSDT")
                .entry_target(db_dec("64000"))
                .stop_loss(db_dec("63000"))
                .proposed_order_type("LIMIT")
        })
        .create()
        .await?;

    let trade = Trade::factory()
        .for_(Trade::user, &user)
        .for_(Trade::signal, &signal)
        .for_(Trade::exchange_account, &account)
        .for_(Trade::instrument, &instrument)
        .state(|t, _| {
            t.planned_entry(db_dec("64000"))
                .stop_loss(db_dec("63000"))
                .current_stop_loss(db_dec("63000"))
                .approval_expires_at((laravel::now() + 180.seconds()).timestamp())
        })
        .create()
        .await?;

    for (idx, price, alloc, action) in [
        (1_i16, "65000", "50.00", "MOVE_BEP"),
        (2_i16, "66000", "30.00", "MOVE_TRAILING"),
        (3_i16, "67000", "20.00", "NONE"),
    ] {
        TradeTarget::create()
            .trade_id(trade.id)
            .target_index(idx)
            .target_price(db_dec(price))
            .allocation_pct(db_dec(alloc))
            .sl_action_on_hit(action)
            .await?;
    }

    let registry = ConnectorRegistry::new();
    let waiting = execution::approve_and_execute_trade(&user, trade.id, &registry).await?;
    assert_eq!(waiting.status, "WAITING_ENTRY");

    let entry_order = Order::query()
        .filter(Order::trade_id.eq(waiting.id) & Order::purpose.eq("ENTRY"))
        .first()
        .await?
        .expect("ENTRY limit order");

    let entry_fill_event = NormalizedStreamEvent::OrderUpdate {
        category: OrderCategory::Regular,
        order: UnifiedOrder {
            exchange_order_id: entry_order.exchange_order_id.as_deref().and_then(|s| s.parse().ok()),
            exchange_algo_id: None,
            client_order_id: entry_order.client_order_id.clone(),
            symbol: "BTCUSDT".to_owned(),
            category: OrderCategory::Regular,
            order_type: OrderType::Limit,
            side: OrderSide::Buy,
            position_side: PositionSide::Both,
            status: OrderStatus::Filled,
            time_in_force: None,
            price: Some(dec("64000")),
            trigger_price: None,
            activate_price: None,
            callback_rate: None,
            working_type: None,
            quantity: Some(dec("0.2")),
            executed_quantity: dec("0.2"),
            avg_price: Some(dec("64000")),
            reduce_only: false,
            close_position: false,
            price_protect: false,
            update_time_ms: Some(1_767_300_010_000),
            raw_payload: serde_json::json!({ "mock": true }),
        },
        realized_pnl: Some(Decimal::ZERO),
        commission: Some(dec("0.24")),
        commission_asset: Some("USDT".to_owned()),
        trade_id: Some("qa-stream-fill-1".to_owned()),
        event_time_ms: 1_767_300_010_000,
    };

    // Missing token -> 401
    app.post("/api/v1/internal/stream-events")
        .json(&entry_fill_event)
        .await
        .assert_status(401);

    // Wrong token -> 401
    app.post("/api/v1/internal/stream-events")
        .header("x-internal-token", "wrong-internal-token")
        .json(&entry_fill_event)
        .await
        .assert_status(401);

    // Valid TEST_INTERNAL_API_TOKEN -> 200 & transitions WAITING_ENTRY -> OPEN
    let stream_res = app
        .post("/api/v1/internal/stream-events")
        .header("x-internal-token", TEST_INTERNAL_API_TOKEN)
        .json(&entry_fill_event)
        .await;
    stream_res
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.processed", true)
        .assert_json_path("data.trade_status", "OPEN");

    Ok(())
}

#[laravel::test]
async fn autopilot_50_30_20_tp1_bep_tp2_trailing_tp3_close_works(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let setup = setup_pending_trade("MARKET", dec("1000"), "1000", "950", "1050", "1100", "1150").await?;
    let opened = execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry).await?;
    assert_eq!(opened.status, "OPEN");
    assert_eq!(opened.lot_size, db_dec("4"));

    let initial_sl = Order::query()
        .filter(Order::trade_id.eq(opened.id) & Order::purpose.eq("SL"))
        .first()
        .await?
        .expect("initial SL");

    // TP1 hit -> 50% closed (2.0), old SL canceled, BEP_SL placed
    setup.mock.set_mark_price(&setup.instrument.ticker, dec("1050"));
    let tp1_trade = lifecycle::on_mark_price_tick(opened.id, dec("1050"), &setup.registry)
        .await?
        .expect("TP1 tick");
    assert_eq!(tp1_trade.status, "PARTIALLY_CLOSED");
    assert_eq!(tp1_trade.remaining_qty, db_dec("2"));
    assert_eq!(Order::find_or_fail(initial_sl.id).await?.status, "CANCELED");

    let bep_sl = Order::query()
        .filter(Order::trade_id.eq(opened.id) & Order::purpose.eq("BEP_SL"))
        .first()
        .await?
        .expect("BEP_SL order");
    assert_eq!(bep_sl.status, "NEW");

    // TP2 hit -> 30% closed (1.2), BEP_SL canceled, TRAILING_SL placed at TP1 (1050)
    setup.mock.set_mark_price(&setup.instrument.ticker, dec("1100"));
    let tp2_trade = lifecycle::on_mark_price_tick(opened.id, dec("1100"), &setup.registry)
        .await?
        .expect("TP2 tick");
    assert_eq!(tp2_trade.status, "PARTIALLY_CLOSED");
    assert_eq!(tp2_trade.remaining_qty, db_dec("0.8"));
    assert_eq!(tp2_trade.current_stop_loss, db_dec("1050"));
    assert_eq!(Order::find_or_fail(bep_sl.id).await?.status, "CANCELED");

    let trailing_sl = Order::query()
        .filter(Order::trade_id.eq(opened.id) & Order::purpose.eq("TRAILING_SL"))
        .first()
        .await?
        .expect("TRAILING_SL order");
    assert_eq!(trailing_sl.status, "NEW");
    assert_eq!(trailing_sl.trigger_price, Some(db_dec("1050")));

    // TP3 hit -> 20% + remainder closed (0.8), CLOSED / ALL_TARGETS_HIT, net PnL & ROI verified
    setup.mock.set_mark_price(&setup.instrument.ticker, dec("1150"));
    let closed_trade = lifecycle::on_mark_price_tick(opened.id, dec("1150"), &setup.registry)
        .await?
        .expect("TP3 tick");
    assert_eq!(closed_trade.status, "CLOSED");
    assert_eq!(closed_trade.exit_reason.as_deref(), Some("ALL_TARGETS_HIT"));
    assert_eq!(closed_trade.remaining_qty, db_dec("0"));
    assert!(closed_trade.realized_pnl > db_dec("0"));
    assert!(closed_trade.net_roi_pct > db_dec("0"));
    assert_eq!(Order::find_or_fail(trailing_sl.id).await?.status, "CANCELED");

    let fills = OrderFill::query()
        .filter(OrderFill::trade_id.eq(opened.id))
        .get()
        .await?;
    assert_eq!(fills.len(), 4);

    Ok(())
}

#[laravel::test]
async fn sl_hit_trips_circuit_breaker_blocks_approve_403_and_manual_reset_restores_normal(
    app: Application,
) -> laravel::Result<()> {
    let setup = setup_pending_trade("LIMIT", dec("1010"), "1000", "900", "1100", "1200", "1300").await?;
    setup.mock.set_account_snapshot(AccountSnapshot {
        total_margin_balance: dec("1000"),
        available_balance: dec("1000"),
        wallet_balance: dec("1000"),
        unrealized_pnl: Decimal::ZERO,
        total_initial_margin: Decimal::ZERO,
        total_maint_margin: Decimal::ZERO,
        can_trade: true,
        multi_assets_margin: false,
        update_time_ms: Some(1_767_300_000_000),
    });

    let mut profile = UserTradingProfile::find_or_fail(setup.user.id).await?;
    update!(profile {
        risk_per_trade_pct: db_dec("4.00"),
        daily_loss_limit_pct: db_dec("5.00"),
    })
    .await?;

    let waiting = execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry).await?;
    let entry_order = Order::query()
        .filter(Order::trade_id.eq(waiting.id) & Order::purpose.eq("ENTRY"))
        .first()
        .await?
        .expect("ENTRY order");

    // Fill ENTRY via lifecycle stream event
    let entry_fill = NormalizedStreamEvent::OrderUpdate {
        category: OrderCategory::Regular,
        order: UnifiedOrder {
            exchange_order_id: entry_order.exchange_order_id.as_deref().and_then(|s| s.parse().ok()),
            exchange_algo_id: None,
            client_order_id: entry_order.client_order_id.clone(),
            symbol: setup.instrument.ticker.clone(),
            category: OrderCategory::Regular,
            order_type: OrderType::Limit,
            side: OrderSide::Buy,
            position_side: PositionSide::Both,
            status: OrderStatus::Filled,
            time_in_force: None,
            price: Some(dec("1000")),
            trigger_price: None,
            activate_price: None,
            callback_rate: None,
            working_type: None,
            quantity: Some(dec("0.4")),
            executed_quantity: dec("0.4"),
            avg_price: Some(dec("1000")),
            reduce_only: false,
            close_position: false,
            price_protect: false,
            update_time_ms: Some(1_767_300_010_000),
            raw_payload: serde_json::json!({ "mock": true }),
        },
        realized_pnl: Some(Decimal::ZERO),
        commission: Some(dec("0.24")),
        commission_asset: Some("USDT".to_owned()),
        trade_id: Some("qa-cb-entry-1".to_owned()),
        event_time_ms: 1_767_300_010_000,
    };
    let opened = lifecycle::handle_stream_event(entry_fill, &setup.registry)
        .await?
        .expect("ENTRY fill opens trade");
    let sl_order = Order::query()
        .filter(Order::trade_id.eq(opened.id) & Order::purpose.eq("SL"))
        .first()
        .await?
        .expect("SL order");

    // Trigger SL with slippage -> loss exceeds 5.00% daily_loss_limit_pct -> trips Circuit Breaker
    let sl_trigger = NormalizedStreamEvent::OrderUpdate {
        category: OrderCategory::AlgoConditional,
        order: UnifiedOrder {
            exchange_order_id: Some(998811),
            exchange_algo_id: sl_order.exchange_algo_id.as_deref().and_then(|s| s.parse().ok()),
            client_order_id: sl_order.client_order_id.clone(),
            symbol: setup.instrument.ticker.clone(),
            category: OrderCategory::AlgoConditional,
            order_type: OrderType::StopMarket,
            side: OrderSide::Sell,
            position_side: PositionSide::Both,
            status: OrderStatus::Triggered,
            time_in_force: None,
            price: None,
            trigger_price: Some(dec("900")),
            activate_price: None,
            callback_rate: None,
            working_type: Some(WorkingType::MarkPrice),
            quantity: Some(dec("0.4")),
            executed_quantity: dec("0.4"),
            avg_price: Some(dec("850")),
            reduce_only: true,
            close_position: false,
            price_protect: false,
            update_time_ms: Some(1_767_300_020_000),
            raw_payload: serde_json::json!({ "mock": true }),
        },
        realized_pnl: None,
        commission: None,
        commission_asset: None,
        trade_id: None,
        event_time_ms: 1_767_300_020_000,
    };

    let sl_hit = lifecycle::handle_stream_event(sl_trigger, &setup.registry)
        .await?
        .expect("SL trigger closes trade");
    assert_eq!(sl_hit.status, "SL_HIT");

    let locked_acct = ExchangeAccount::find_or_fail(setup.account.id).await?;
    assert_eq!(locked_acct.circuit_breaker_status, "LOCKED");
    assert!(redis_risk::is_circuit_breaker_locked(setup.account.id).await?);

    // Create a new PENDING_APPROVAL trade on the same account & try to approve via HTTP -> 403 CIRCUIT_BREAKER_ACTIVE
    let next_signal = Signal::factory()
        .for_(Signal::user, &setup.user)
        .for_(Signal::instrument, &setup.instrument)
        .create()
        .await?;
    let next_trade = Trade::factory()
        .for_(Trade::user, &setup.user)
        .for_(Trade::signal, &next_signal)
        .for_(Trade::exchange_account, &setup.account)
        .for_(Trade::instrument, &setup.instrument)
        .state(|t, _| {
            t.planned_entry(db_dec("1000"))
                .stop_loss(db_dec("950"))
                .current_stop_loss(db_dec("950"))
                .approval_expires_at((laravel::now() + 180.seconds()).timestamp())
        })
        .create()
        .await?;

    let blocked_res = app
        .post(format!("/api/v1/trades/{}/approve", next_trade.id))
        .acting_as(&setup.user)
        .await;
    blocked_res
        .assert_status(403)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "CIRCUIT_BREAKER_ACTIVE");

    // Manual reset via REST API -> restores NORMAL
    let reset_res = app
        .post("/api/v1/risk/reset-circuit-breaker")
        .acting_as(&setup.user)
        .json(json!({
            "exchange_account_id": setup.account.id,
            "confirm": true,
            "reason": "QA suite manual reset after reviewing SL hit",
        }))
        .await;
    reset_res
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.risk_status.circuit_breaker_status", "NORMAL");

    let restored_acct = ExchangeAccount::find_or_fail(setup.account.id).await?;
    assert_eq!(restored_acct.circuit_breaker_status, "NORMAL");
    assert!(!redis_risk::is_circuit_breaker_locked(setup.account.id).await?);

    Ok(())
}

#[laravel::test]
async fn emergency_close_endpoint_cancels_orders_and_closes_trade(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other_user = User::factory().create().await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &user)
        .create()
        .await?;
    let account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &user)
        .default_account()
        .create()
        .await?;
    redis_risk::clear_circuit_breaker_data(account.id).await?;

    // Parse & approve a PEPE trade via REST API so it is OPEN with regular + algo orders
    let parse_res = app
        .post("/api/v1/signals/parse")
        .acting_as(&user)
        .json(json!({
            "raw_message": "Pair: PEPE/USDT\nSide: LONG\nEntry: 0.0100\nSL: 0.0097\nTP1: 0.0103\nTP2: 0.0106\nTP3: 0.0110\nLeverage: 15x",
            "exchange_account_id": account.id,
        }))
        .await;
    parse_res.assert_status(201);
    let trade_id =
        Uuid::parse_str(parse_res.json()["data"]["trade_id"].as_str().expect("trade_id")).expect("valid uuid");

    app.post(format!("/api/v1/trades/{trade_id}/approve"))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_json_path("data.status", "OPEN");

    // Cross-tenant emergency close must return 404
    app.post(format!("/api/v1/trades/{trade_id}/emergency-close"))
        .acting_as(&other_user)
        .await
        .assert_status(404);

    // Owner emergency close -> 200 CLOSED (MANUAL_CLOSE)
    let close_res = app
        .post(format!("/api/v1/trades/{trade_id}/emergency-close"))
        .acting_as(&user)
        .await;
    close_res
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.status", "CLOSED")
        .assert_json_path("data.exit_reason", "MANUAL_CLOSE")
        .assert_json_path("data.remaining_qty", "0");

    let sl_order = Order::query()
        .filter(Order::trade_id.eq(trade_id) & Order::purpose.eq("SL"))
        .first()
        .await?
        .expect("SL order");
    assert_eq!(sl_order.status, "CANCELED");

    let manual_exit = Order::query()
        .filter(Order::trade_id.eq(trade_id) & Order::purpose.eq("MANUAL_EXIT"))
        .first()
        .await?;
    assert!(manual_exit.is_some(), "MANUAL_EXIT order must be persisted");

    let close_event = TradeEvent::query()
        .filter(TradeEvent::trade_id.eq(trade_id) & TradeEvent::event_type.eq("EMERGENCY_CLOSE"))
        .first()
        .await?;
    assert!(close_event.is_some(), "EMERGENCY_CLOSE event must be recorded");

    Ok(())
}

#[laravel::test]
async fn signals_and_trades_api_routes_require_authentication(app: Application) -> laravel::Result<()> {
    let random_id = Uuid::new_v4();

    app.get("/api/v1/signals").await.assert_status(401);
    app.get(format!("/api/v1/signals/{random_id}")).await.assert_status(401);
    app.post("/api/v1/signals/parse")
        .json(json!({
            "raw_message": "BTCUSDT LONG\nEntry: 65000\nSL: 63000\nTP1: 67000",
        }))
        .await
        .assert_status(401);

    app.get("/api/v1/trades").await.assert_status(401);
    app.get(format!("/api/v1/trades/{random_id}")).await.assert_status(401);
    app.post(format!("/api/v1/trades/{random_id}/approve"))
        .await
        .assert_status(401);
    app.post(format!("/api/v1/trades/{random_id}/reject"))
        .await
        .assert_status(401);
    app.post(format!("/api/v1/trades/{random_id}/emergency-close"))
        .await
        .assert_status(401);

    Ok(())
}

#[laravel::test]
async fn signals_and_trades_enforce_cross_user_404_and_signal_detail_checks(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let intruder = User::factory().create().await?;

    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &owner)
        .create()
        .await?;
    UserTradingProfile::factory()
        .for_(UserTradingProfile::user, &intruder)
        .create()
        .await?;

    let owner_account = ExchangeAccount::factory()
        .for_(ExchangeAccount::user, &owner)
        .default_account()
        .create()
        .await?;
    redis_risk::clear_circuit_breaker_data(owner_account.id).await?;

    let signal_text =
        "Pair: PEPE/USDT\nSide: LONG\nEntry: 0.0100\nSL: 0.0097\nTP1: 0.0103\nTP2: 0.0106\nTP3: 0.0110\nLeverage: 15x";

    let parse_res = app
        .post("/api/v1/signals/parse")
        .acting_as(&owner)
        .json(json!({
            "raw_message": signal_text,
            "exchange_account_id": owner_account.id,
        }))
        .await;
    parse_res.assert_status(201);

    let parse_json = parse_res.json();
    let signal_id = Uuid::parse_str(parse_json["data"]["id"].as_str().expect("signal id")).expect("valid signal uuid");
    let trade_id =
        Uuid::parse_str(parse_json["data"]["trade_id"].as_str().expect("trade id")).expect("valid trade uuid");

    let signal = Signal::find_or_fail(signal_id).await?;
    assert_eq!(SignalPolicy::view(&owner, &signal), Access::allow());
    assert_eq!(SignalPolicy::view(&intruder, &signal), Access::deny_as_not_found());

    // GET /api/v1/signals/{id}: 200 owner, 404 invalid UUID, 404 cross-user
    app.get(format!("/api/v1/signals/{signal_id}"))
        .acting_as(&owner)
        .await
        .assert_status(200)
        .assert_json_path("success", true)
        .assert_json_path("data.id", signal_id.to_string())
        .assert_json_path("data.trade_id", trade_id.to_string())
        .assert_json_path("data.validation_status", "VALID");

    app.get("/api/v1/signals/not-a-valid-uuid")
        .acting_as(&owner)
        .await
        .assert_status(404);

    app.get(format!("/api/v1/signals/{signal_id}"))
        .acting_as(&intruder)
        .await
        .assert_status(404);

    // Cross-user 404 on approve and reject
    app.post(format!("/api/v1/trades/{trade_id}/approve"))
        .acting_as(&intruder)
        .await
        .assert_status(404);

    app.post(format!("/api/v1/trades/{trade_id}/reject"))
        .acting_as(&intruder)
        .await
        .assert_status(404);

    assert_eq!(Trade::find_or_fail(trade_id).await?.status, "PENDING_APPROVAL");
    assert_eq!(Order::query().filter(Order::trade_id.eq(trade_id)).count().await?, 0);

    // Cross-user 404 when passing another user's exchange_account_id to API or web parse endpoints
    app.post("/api/v1/signals/parse")
        .acting_as(&intruder)
        .json(json!({
            "raw_message": signal_text,
            "exchange_account_id": owner_account.id,
        }))
        .await
        .assert_status(404);

    app.post("/signals")
        .acting_as(&intruder)
        .from("/signals")
        .form(json!({
            "raw_text": signal_text,
            "exchange_account_id": owner_account.id,
        }))
        .await
        .assert_status(404);

    assert_eq!(
        Signal::query().filter(Signal::user_id.eq(intruder.id)).count().await?,
        0
    );
    assert_eq!(Trade::query().filter(Trade::user_id.eq(intruder.id)).count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn http_concurrent_double_click_approve_allows_only_single_execution(app: Application) -> laravel::Result<()> {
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
    redis_risk::clear_circuit_breaker_data(account.id).await?;

    let parse_res = app
        .post("/api/v1/signals/parse")
        .acting_as(&user)
        .json(json!({
            "raw_message": "Pair: PEPE/USDT\nSide: LONG\nEntry: 0.0100\nSL: 0.0097\nTP1: 0.0103\nTP2: 0.0106\nTP3: 0.0110\nLeverage: 15x",
            "exchange_account_id": account.id,
        }))
        .await;
    parse_res.assert_status(201);
    let trade_id =
        Uuid::parse_str(parse_res.json()["data"]["trade_id"].as_str().expect("trade id")).expect("valid trade uuid");

    let approve_path = format!("/api/v1/trades/{trade_id}/approve");
    let (res_a, res_b) = tokio::join!(
        app.post(&approve_path).acting_as(&user),
        app.post(&approve_path).acting_as(&user),
    );

    let mut success_count = 0;
    let mut conflict_count = 0;

    for res in [res_a, res_b] {
        if res.status().as_u16() == 200 {
            res.assert_json_path("success", true)
                .assert_json_path("data.status", "OPEN");
            success_count += 1;
        } else {
            res.assert_status(409).assert_json_path("success", false);
            let body = res.json();
            let code = body["error"]["code"].as_str().unwrap_or("");
            assert!(
                matches!(code, "DUPLICATE_ACTION_IN_PROGRESS" | "INVALID_TRADE_STATE"),
                "unexpected conflict error code: {body}"
            );
            conflict_count += 1;
        }
    }

    assert_eq!(success_count, 1, "exactly one HTTP approve request must succeed");
    assert_eq!(conflict_count, 1, "second HTTP approve request must fail with 409");

    let trade = Trade::find_or_fail(trade_id).await?;
    assert_eq!(trade.status, "OPEN");

    let orders = Order::query().filter(Order::trade_id.eq(trade_id)).get().await?;
    assert_eq!(orders.len(), 2, "must record only 1 ENTRY and 1 SL order");

    Ok(())
}
