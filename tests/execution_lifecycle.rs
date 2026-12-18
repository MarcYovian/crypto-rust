use std::str::FromStr;
use std::sync::Arc;

use app::actions::execution::{self, ExecutionError};
use app::actions::lifecycle::{self, LifecycleError};
use app::actions::risk::{self, RiskActionError};
use app::exchange::connectors::mock::{MockConnector, MockFault};
use app::exchange::registry::ConnectorRegistry;
use app::exchange::traits::ExchangeConnector;
use app::exchange::types::{
    AccountConfig, AccountSnapshot, ExchangeProvider, LeverageBracket, NormalizedStreamEvent, OrderCategory, OrderSide,
    OrderStatus, OrderType, PositionSide, SymbolRules, UnifiedOrder, WorkingType,
};
use app::models::{
    DailyRiskLedger, ExchangeAccount, Instrument, Order, OrderFill, Signal, SignalTarget, Trade, TradeEvent,
    TradeTarget, User, UserTradingProfile,
};
use app::services::anti_fomo::FomoAbortReason;
use app::services::redis_risk;
use laravel::model::update;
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
async fn approval_checks_locks_expiry_fomo_bot_pause_and_cb_auto_unlock(app: Application) -> laravel::Result<()> {
    let _ = &app;

    // 1. BotPaused blocks assert_trading_allowed & approve_and_execute_trade
    let setup = setup_pending_trade("MARKET", dec("1000"), "1000", "950", "1050", "1100", "1150").await?;
    let mut profile = UserTradingProfile::find_or_fail(setup.user.id).await?;
    update!(profile { is_bot_paused: true }).await?;

    let paused_err = execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry)
        .await
        .expect_err("paused bot must block approval");
    assert!(matches!(paused_err, ExecutionError::Risk(RiskActionError::BotPaused)));
    update!(profile { is_bot_paused: false }).await?;

    // 2. Duplicate approval lock returns DuplicateActionInProgress
    let lock_key = redis_risk::trade_approval_lock_key(setup.user.id, setup.trade.id);
    let token = redis_risk::acquire_lock(&lock_key, 10)
        .await?
        .expect("acquire approval lock");
    let dup_err = execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry)
        .await
        .expect_err("held lock must reject duplicate approval");
    assert!(matches!(dup_err, ExecutionError::DuplicateActionInProgress));
    assert!(redis_risk::release_lock(&lock_key, &token).await?);

    // 3. Active circuit breaker blocks; expired circuit breaker auto-unlocks
    let mut acct = ExchangeAccount::find_or_fail(setup.account.id).await?;
    let past_ts = laravel::now().minus(1.hour()).timestamp();
    update!(acct {
        circuit_breaker_status: "LOCKED",
        circuit_breaker_until: Some(past_ts),
    })
    .await?;
    redis_risk::set_circuit_breaker_lock(setup.account.id, 3600).await?;

    // Should auto-unlock because circuit_breaker_until <= now
    risk::assert_trading_allowed(setup.user.id, setup.account.id)
        .await
        .expect("expired circuit breaker must auto-unlock");

    let unlocked_acct = ExchangeAccount::find_or_fail(setup.account.id).await?;
    assert_eq!(unlocked_acct.circuit_breaker_status, "NORMAL");
    assert!(unlocked_acct.circuit_breaker_until.is_none());
    assert!(!redis_risk::is_circuit_breaker_locked(setup.account.id).await?);

    let auto_unlock_event = TradeEvent::query()
        .filter(
            TradeEvent::user_id.eq(setup.user.id)
                & TradeEvent::exchange_account_id.eq(setup.account.id)
                & TradeEvent::event_type.eq("CIRCUIT_BREAKER_AUTO_UNLOCKED"),
        )
        .first()
        .await?;
    assert!(auto_unlock_event.is_some());

    // 4. Anti-FOMO abort when mark price already touched TP1
    setup.mock.set_mark_price(&setup.instrument.ticker, dec("1050"));
    let fomo_err = execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry)
        .await
        .expect_err("TP1 touched must trigger Anti-FOMO");
    assert!(matches!(
        fomo_err,
        ExecutionError::AntiFomoTriggered {
            reason: FomoAbortReason::Tp1Touched,
            ..
        }
    ));
    let aborted_trade = Trade::find_or_fail(setup.trade.id).await?;
    assert_eq!(aborted_trade.status, "ABORTED_FOMO");
    assert_eq!(aborted_trade.exit_reason.as_deref(), Some("FOMO_ABORT"));

    // 5. Approval expired transitions to EXPIRED
    let setup2 = setup_pending_trade("MARKET", dec("1000"), "1000", "950", "1050", "1100", "1150").await?;
    let mut t2 = Trade::find_or_fail(setup2.trade.id).await?;
    update!(t2 {
        approval_expires_at: laravel::now().minus(5.seconds()).timestamp(),
    })
    .await?;
    let exp_err = execution::approve_and_execute_trade(&setup2.user, setup2.trade.id, &setup2.registry)
        .await
        .expect_err("expired trade must fail");
    assert!(matches!(exp_err, ExecutionError::ApprovalExpired));
    let expired_trade = Trade::find_or_fail(setup2.trade.id).await?;
    assert_eq!(expired_trade.status, "EXPIRED");
    assert_eq!(expired_trade.exit_reason.as_deref(), Some("APPROVAL_EXPIRED"));

    // 6. reject_trade transitions to REJECTED
    let setup3 = setup_pending_trade("MARKET", dec("1000"), "1000", "950", "1050", "1100", "1150").await?;
    let rejected = execution::reject_trade(&setup3.user, setup3.trade.id).await?;
    assert_eq!(rejected.status, "REJECTED");
    assert_eq!(rejected.exit_reason.as_deref(), Some("USER_REJECTED"));

    Ok(())
}

#[laravel::test]
async fn fail_closed_emergency_flatten_executes_when_algo_sl_placement_fails(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let setup = setup_pending_trade("MARKET", dec("1000"), "1000", "950", "1050", "1100", "1150").await?;
    setup.mock.inject_fault(MockFault::FailSlPlacement);

    let err = execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry)
        .await
        .expect_err("SL failure must return BracketDeploymentFailed");
    assert!(matches!(err, ExecutionError::BracketDeploymentFailed(_)));

    let failed_trade = Trade::find_or_fail(setup.trade.id).await?;
    assert_eq!(failed_trade.status, "FAILED");
    assert_eq!(failed_trade.exit_reason.as_deref(), Some("SL_PLACEMENT_FLATTEN"));
    assert_eq!(failed_trade.remaining_qty, db_dec("0"));

    let orders = Order::query()
        .filter(Order::trade_id.eq(setup.trade.id))
        .order_by(Order::created_at.asc())
        .get()
        .await?;
    assert_eq!(orders.len(), 2);
    assert_eq!(orders[0].purpose, "ENTRY");
    assert_eq!(
        orders[0].client_order_id,
        execution::client_order_id(setup.trade.id, "ENTRY")
    );
    assert_eq!(orders[1].purpose, "EMERGENCY_FLATTEN");
    assert_eq!(
        orders[1].client_order_id,
        execution::client_order_id(setup.trade.id, "FLATTEN")
    );
    assert!(orders[1].reduce_only);

    let mock_orders = setup.mock.placed_orders();
    assert_eq!(mock_orders.len(), 2);
    assert_eq!(mock_orders[0].side, OrderSide::Buy);
    assert_eq!(mock_orders[1].side, OrderSide::Sell);
    assert!(mock_orders[1].reduce_only);

    Ok(())
}

#[laravel::test]
async fn full_autopilot_lifecycle_tp1_bep_tp2_trailing_tp3_close_works(app: Application) -> laravel::Result<()> {
    let _ = &app;
    // Total margin = 10,000, risk = 2% ($200), entry = 1000, sl = 950 -> stop = 50 -> lot_size = 4.000
    // TP1 = 2.000 (50%), TP2 = 1.200 (30%), TP3 = 0.800 (20%)
    let setup = setup_pending_trade("MARKET", dec("1000"), "1000", "950", "1050", "1100", "1150").await?;
    setup.mock.set_account_config(AccountConfig {
        dual_side_position: true,
        multi_assets_margin: false,
        fee_tier: 0,
        can_trade: true,
        can_withdraw: false,
    });

    let open_trade = execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry).await?;
    assert_eq!(open_trade.status, "OPEN");
    assert_eq!(open_trade.position_mode, "HEDGE");
    assert_eq!(open_trade.lot_size, db_dec("4"));
    assert_eq!(open_trade.remaining_qty, db_dec("4"));
    assert_eq!(open_trade.executed_entry, Some(db_dec("1000")));

    let initial_sl = Order::query()
        .filter(Order::trade_id.eq(open_trade.id) & Order::purpose.eq("SL"))
        .first()
        .await?
        .expect("initial SL order");
    assert_eq!(initial_sl.order_category, "ALGO_CONDITIONAL");
    assert_eq!(initial_sl.position_side, "LONG");
    assert_eq!(initial_sl.status, "NEW");

    // 1. Mark price hits TP1 (1050) -> closes 50% (2.0), cancels SL, places BEP_SL at 1000 * 1.0008 = 1000.8
    setup.mock.set_mark_price(&setup.instrument.ticker, dec("1050"));
    let after_tp1 = lifecycle::on_mark_price_tick(open_trade.id, dec("1050"), &setup.registry)
        .await?
        .expect("TP1 tick should update trade");
    assert_eq!(after_tp1.status, "PARTIALLY_CLOSED");
    assert_eq!(after_tp1.remaining_qty, db_dec("2"));
    assert_eq!(after_tp1.current_stop_loss, db_dec("1000.8"));

    // Duplicate TP1 trigger within 10s must be deduplicated cleanly
    let dup_tp1 = lifecycle::process_tp_hit(open_trade.id, 1, &setup.registry).await?;
    assert_eq!(dup_tp1.remaining_qty, db_dec("2"));

    let old_sl_reloaded = Order::find_or_fail(initial_sl.id).await?;
    assert_eq!(old_sl_reloaded.status, "CANCELED");

    let bep_sl = Order::query()
        .filter(Order::trade_id.eq(open_trade.id) & Order::purpose.eq("BEP_SL"))
        .first()
        .await?
        .expect("BEP_SL order");
    assert_eq!(bep_sl.parent_algo_order_id, Some(initial_sl.id));
    assert_eq!(bep_sl.trigger_price, Some(db_dec("1000.8")));

    // 2. Mark price hits TP2 (1100) -> closes 30% (1.2), cancels BEP_SL, places TRAILING_SL at TP1 (1050)
    setup.mock.set_mark_price(&setup.instrument.ticker, dec("1100"));
    let after_tp2 = lifecycle::on_mark_price_tick(open_trade.id, dec("1100"), &setup.registry)
        .await?
        .expect("TP2 tick should update trade");
    assert_eq!(after_tp2.status, "PARTIALLY_CLOSED");
    assert_eq!(after_tp2.remaining_qty, db_dec("0.8"));
    assert_eq!(after_tp2.current_stop_loss, db_dec("1050"));

    let bep_sl_reloaded = Order::find_or_fail(bep_sl.id).await?;
    assert_eq!(bep_sl_reloaded.status, "CANCELED");

    let trailing_sl = Order::query()
        .filter(Order::trade_id.eq(open_trade.id) & Order::purpose.eq("TRAILING_SL"))
        .first()
        .await?
        .expect("TRAILING_SL order");
    assert_eq!(trailing_sl.parent_algo_order_id, Some(bep_sl.id));
    assert_eq!(trailing_sl.trigger_price, Some(db_dec("1050")));

    // 3. Mark price hits TP3 (1150) -> closes final 0.8, cancels remaining algo orders, closes trade
    setup.mock.set_mark_price(&setup.instrument.ticker, dec("1150"));
    let closed_trade = lifecycle::on_mark_price_tick(open_trade.id, dec("1150"), &setup.registry)
        .await?
        .expect("TP3 tick should close trade");
    assert_eq!(closed_trade.status, "CLOSED");
    assert_eq!(closed_trade.exit_reason.as_deref(), Some("ALL_TARGETS_HIT"));
    assert_eq!(closed_trade.remaining_qty, db_dec("0"));
    assert!(closed_trade.closed_at.is_some());
    assert!(closed_trade.realized_pnl > db_dec("0"));
    assert!(closed_trade.total_fee_usdt > db_dec("0"));
    assert!(closed_trade.net_roi_pct > db_dec("0"));

    let trailing_reloaded = Order::find_or_fail(trailing_sl.id).await?;
    assert_eq!(trailing_reloaded.status, "CANCELED");

    let fills = OrderFill::query()
        .filter(OrderFill::trade_id.eq(open_trade.id))
        .get()
        .await?;
    assert_eq!(fills.len(), 4); // ENTRY + TP1 + TP2 + TP3

    Ok(())
}

#[laravel::test]
async fn limit_entry_stream_fill_and_sl_hit_triggers_circuit_breaker(app: Application) -> laravel::Result<()> {
    let _ = &app;
    // Account balance = 1000 USDT, risk = 4% (< 5% limit); slippage on SL loss >= 5% -> trips CB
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

    // Set risk to 4% (< 5% limit); slippage on SL fill breaches 5% daily loss limit!
    let mut profile = UserTradingProfile::find_or_fail(setup.user.id).await?;
    update!(profile {
        risk_per_trade_pct: db_dec("4.00"),
        daily_loss_limit_pct: db_dec("5.00"),
    })
    .await?;

    let waiting = execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry).await?;
    assert_eq!(waiting.status, "WAITING_ENTRY");

    let entry_order = Order::query()
        .filter(Order::trade_id.eq(waiting.id) & Order::purpose.eq("ENTRY"))
        .first()
        .await?
        .expect("ENTRY limit order");
    assert_eq!(entry_order.status, "NEW");

    // 1. Simulate ORDER_TRADE_UPDATE Filled for ENTRY
    let entry_fill_event = NormalizedStreamEvent::OrderUpdate {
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
        trade_id: Some("trd-fill-1".to_owned()),
        event_time_ms: 1_767_300_010_000,
    };

    let opened = lifecycle::handle_stream_event(entry_fill_event, &setup.registry)
        .await?
        .expect("ENTRY fill must open trade");
    assert_eq!(opened.status, "OPEN");
    assert_eq!(opened.executed_entry, Some(db_dec("1000")));

    let sl_order = Order::query()
        .filter(Order::trade_id.eq(opened.id) & Order::purpose.eq("SL"))
        .first()
        .await?
        .expect("SL algo order placed after LIMIT fill");
    assert_eq!(sl_order.status, "NEW");

    // 2. Simulate ALGO_UPDATE Triggered for SL with slippage (850) -> loss = 60+ USDT (> 5% of 1000) -> trips Circuit Breaker!
    let sl_trigger_event = NormalizedStreamEvent::OrderUpdate {
        category: OrderCategory::AlgoConditional,
        order: UnifiedOrder {
            exchange_order_id: Some(998877),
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

    let sl_hit_trade = lifecycle::handle_stream_event(sl_trigger_event, &setup.registry)
        .await?
        .expect("SL trigger must close trade");
    assert_eq!(sl_hit_trade.status, "SL_HIT");
    assert_eq!(sl_hit_trade.exit_reason.as_deref(), Some("STOP_LOSS"));
    assert_eq!(sl_hit_trade.remaining_qty, db_dec("0"));
    assert!(sl_hit_trade.realized_pnl < db_dec("0"));

    // Verify Circuit Breaker tripped!
    let locked_acct = ExchangeAccount::find_or_fail(setup.account.id).await?;
    assert_eq!(locked_acct.circuit_breaker_status, "LOCKED");
    assert!(redis_risk::is_circuit_breaker_locked(setup.account.id).await?);

    // Subsequent approval on same account must be blocked by CircuitBreakerActive
    let blocked_err = risk::assert_trading_allowed(setup.user.id, setup.account.id)
        .await
        .expect_err("locked circuit breaker must block trading");
    assert!(matches!(blocked_err, RiskActionError::CircuitBreakerActive));

    redis_risk::clear_circuit_breaker_data(setup.account.id).await?;
    Ok(())
}

#[laravel::test]
async fn emergency_close_trade_cancels_orders_exits_market_and_records_loss(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let setup = setup_pending_trade("MARKET", dec("1000"), "1000", "900", "1100", "1200", "1300").await?;
    let opened = execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry).await?;
    assert_eq!(opened.status, "OPEN");

    // Price drops to 980 before manual emergency close -> net loss
    setup.mock.set_mark_price(&setup.instrument.ticker, dec("980"));

    let closed = lifecycle::emergency_close_trade(&setup.user, opened.id, &setup.registry).await?;
    assert_eq!(closed.status, "CLOSED");
    assert_eq!(closed.exit_reason.as_deref(), Some("MANUAL_CLOSE"));
    assert_eq!(closed.remaining_qty, db_dec("0"));
    assert!(closed.realized_pnl < db_dec("0"));

    let manual_exit = Order::query()
        .filter(Order::trade_id.eq(opened.id) & Order::purpose.eq("MANUAL_EXIT"))
        .first()
        .await?
        .expect("MANUAL_EXIT order");
    assert_eq!(
        manual_exit.client_order_id,
        execution::client_order_id(opened.id, "MANUAL_EXIT")
    );
    assert!(manual_exit.reduce_only);

    let sl_order = Order::query()
        .filter(Order::trade_id.eq(opened.id) & Order::purpose.eq("SL"))
        .first()
        .await?
        .expect("SL order");
    assert_eq!(sl_order.status, "CANCELED");
    assert!(
        setup
            .mock
            .get_open_orders(Some(&setup.instrument.ticker))
            .await?
            .is_empty()
    );

    let event = TradeEvent::query()
        .filter(TradeEvent::trade_id.eq(opened.id) & TradeEvent::event_type.eq("EMERGENCY_CLOSE"))
        .first()
        .await?;
    assert!(event.is_some());

    // Confirm emergency close on already closed trade fails with InvalidTradeState
    let err = lifecycle::emergency_close_trade(&setup.user, opened.id, &setup.registry)
        .await
        .expect_err("closing already closed trade must error");
    assert!(matches!(err, LifecycleError::InvalidTradeState { .. }));

    // Confirm BEP_SL stream trigger transitions PARTIALLY_CLOSED -> CLOSED (BEP_STOP_LOSS)
    let setup_bep = setup_pending_trade("MARKET", dec("1000"), "1000", "950", "1050", "1100", "1150").await?;
    let opened_bep =
        execution::approve_and_execute_trade(&setup_bep.user, setup_bep.trade.id, &setup_bep.registry).await?;
    let after_tp1 = lifecycle::process_tp_hit(opened_bep.id, 1, &setup_bep.registry).await?;
    assert_eq!(after_tp1.status, "PARTIALLY_CLOSED");

    let bep_order = Order::query()
        .filter(Order::trade_id.eq(opened_bep.id) & Order::purpose.eq("BEP_SL"))
        .first()
        .await?
        .expect("BEP_SL order");

    let bep_trigger = NormalizedStreamEvent::OrderUpdate {
        category: OrderCategory::AlgoConditional,
        order: UnifiedOrder {
            exchange_order_id: Some(776655),
            exchange_algo_id: bep_order.exchange_algo_id.as_deref().and_then(|s| s.parse().ok()),
            client_order_id: bep_order.client_order_id.clone(),
            symbol: setup_bep.instrument.ticker.clone(),
            category: OrderCategory::AlgoConditional,
            order_type: OrderType::StopMarket,
            side: OrderSide::Sell,
            position_side: PositionSide::Both,
            status: OrderStatus::Triggered,
            time_in_force: None,
            price: None,
            trigger_price: Some(dec("1000.8")),
            activate_price: None,
            callback_rate: None,
            working_type: Some(WorkingType::MarkPrice),
            quantity: Some(dec("2")),
            executed_quantity: dec("2"),
            avg_price: Some(dec("1000.8")),
            reduce_only: true,
            close_position: false,
            price_protect: false,
            update_time_ms: Some(1_767_300_030_000),
            raw_payload: serde_json::json!({ "mock": true }),
        },
        realized_pnl: None,
        commission: None,
        commission_asset: None,
        trade_id: None,
        event_time_ms: 1_767_300_030_000,
    };

    let bep_closed = lifecycle::handle_stream_event(bep_trigger, &setup_bep.registry)
        .await?
        .expect("BEP_SL trigger must close trade");
    assert_eq!(bep_closed.status, "CLOSED");
    assert_eq!(bep_closed.exit_reason.as_deref(), Some("BEP_STOP_LOSS"));
    assert_eq!(bep_closed.remaining_qty, db_dec("0"));

    Ok(())
}

#[laravel::test]
async fn max_concurrent_trades_blocks_approval_and_prevents_exchange_orders(app: Application) -> laravel::Result<()> {
    let setup = setup_pending_trade("MARKET", dec("1000"), "1000", "950", "1050", "1100", "1150").await?;
    let mut profile = UserTradingProfile::find_or_fail(setup.user.id).await?;
    update!(profile {
        max_concurrent_trades: 1,
    })
    .await?;

    // Closed trades and another user's OPEN trades must not consume the user's active slot.
    let other = setup_pending_trade("MARKET", dec("1000"), "1000", "950", "1050", "1100", "1150").await?;
    let mut other_trade = Trade::find_or_fail(other.trade.id).await?;
    update!(other_trade { status: "OPEN" }).await?;

    let closed_signal = Signal::factory()
        .for_(Signal::user, &setup.user)
        .for_(Signal::instrument, &setup.instrument)
        .state({
            let ticker = setup.instrument.ticker.clone();
            move |s, _| {
                s.exchange_id(2_i16)
                    .raw_symbol(ticker.clone())
                    .entry_target(db_dec("1000"))
                    .stop_loss(db_dec("950"))
            }
        })
        .create()
        .await?;
    let mut closed_trade = Trade::factory()
        .for_(Trade::user, &setup.user)
        .for_(Trade::signal, &closed_signal)
        .for_(Trade::exchange_account, &setup.account)
        .for_(Trade::instrument, &setup.instrument)
        .create()
        .await?;
    update!(closed_trade { status: "CLOSED" }).await?;

    // One OPEN trade fills the max_concurrent_trades = 1 limit.
    let active_signal = Signal::factory()
        .for_(Signal::user, &setup.user)
        .for_(Signal::instrument, &setup.instrument)
        .state({
            let ticker = setup.instrument.ticker.clone();
            move |s, _| {
                s.exchange_id(2_i16)
                    .raw_symbol(ticker.clone())
                    .entry_target(db_dec("1000"))
                    .stop_loss(db_dec("950"))
            }
        })
        .create()
        .await?;
    let mut active_trade = Trade::factory()
        .for_(Trade::user, &setup.user)
        .for_(Trade::signal, &active_signal)
        .for_(Trade::exchange_account, &setup.account)
        .for_(Trade::instrument, &setup.instrument)
        .create()
        .await?;
    update!(active_trade { status: "OPEN" }).await?;

    let err = execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry)
        .await
        .expect_err("exceeding max_concurrent_trades must reject approval");
    assert!(matches!(
        err,
        ExecutionError::Risk(RiskActionError::MaxConcurrentTradesReached { active: 1, limit: 1 })
    ));
    assert!(
        setup.mock.placed_orders().is_empty(),
        "no exchange orders may be placed when concurrent trade limit is reached"
    );

    // HTTP API approve also returns 422 MAX_CONCURRENT_TRADES_REACHED.
    app.post(format!("/api/v1/trades/{}/approve", setup.trade.id))
        .acting_as(&setup.user)
        .await
        .assert_status(422)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "MAX_CONCURRENT_TRADES_REACHED");

    // Closing the active trade frees the slot so approval succeeds.
    update!(active_trade { status: "CLOSED" }).await?;
    let approved = execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry).await?;
    assert_eq!(approved.status, "OPEN");

    Ok(())
}

#[laravel::test]
async fn step_mode_uses_daily_snapshot_and_rounds_up_to_multiple(app: Application) -> laravel::Result<()> {
    let _ = &app;

    // 1. STEP mode with existing today's ledger starting_equity = 220, step = 100, risk_pct = 2%
    // Even if live balance dropped intraday to 180, basis = ceil(220/100)*100 = 300 -> risk = $6.00.
    let setup = setup_pending_trade("LIMIT", dec("1010"), "1000", "900", "1100", "1200", "1300").await?;
    setup.mock.set_account_snapshot(AccountSnapshot {
        total_margin_balance: dec("180"),
        available_balance: dec("180"),
        wallet_balance: dec("180"),
        unrealized_pnl: Decimal::ZERO,
        total_initial_margin: Decimal::ZERO,
        total_maint_margin: Decimal::ZERO,
        can_trade: true,
        multi_assets_margin: false,
        update_time_ms: Some(1_767_300_000_000),
    });

    let mut profile = UserTradingProfile::find_or_fail(setup.user.id).await?;
    update!(profile {
        risk_per_trade_pct: db_dec("2.00"),
        risk_sizing_mode: "STEP",
        risk_balance_step: Some(db_dec("100.00")),
    })
    .await?;

    let today = laravel::now().date();
    DailyRiskLedger::create()
        .user_id(setup.user.id)
        .exchange_account_id(setup.account.id)
        .trade_date(today)
        .starting_equity(db_dec("220.00"))
        .current_equity(db_dec("180.00"))
        .await?;

    let executed = execution::approve_and_execute_trade(&setup.user, setup.trade.id, &setup.registry).await?;
    assert_eq!(executed.risk_amount_usdt, db_dec("6"));

    // 2. STEP mode WITHOUT today's ledger captures live balance (200.01) -> basis 300 -> risk = $6.00
    let fallback_setup = setup_pending_trade("LIMIT", dec("1010"), "1000", "900", "1100", "1200", "1300").await?;
    fallback_setup.mock.set_account_snapshot(AccountSnapshot {
        total_margin_balance: dec("200.01"),
        available_balance: dec("200.01"),
        wallet_balance: dec("200.01"),
        unrealized_pnl: Decimal::ZERO,
        total_initial_margin: Decimal::ZERO,
        total_maint_margin: Decimal::ZERO,
        can_trade: true,
        multi_assets_margin: false,
        update_time_ms: Some(1_767_300_000_000),
    });

    let mut fallback_profile = UserTradingProfile::find_or_fail(fallback_setup.user.id).await?;
    update!(fallback_profile {
        risk_per_trade_pct: db_dec("2.00"),
        risk_sizing_mode: "STEP",
        risk_balance_step: Some(db_dec("100.00")),
    })
    .await?;

    let executed_fallback =
        execution::approve_and_execute_trade(&fallback_setup.user, fallback_setup.trade.id, &fallback_setup.registry)
            .await?;
    assert_eq!(executed_fallback.risk_amount_usdt, db_dec("6"));

    let created_ledger = DailyRiskLedger::query()
        .filter(
            DailyRiskLedger::exchange_account_id.eq(fallback_setup.account.id) & DailyRiskLedger::trade_date.eq(today),
        )
        .first()
        .await?
        .expect("fallback execution must persist today's ledger snapshot");
    assert_eq!(created_ledger.starting_equity, db_dec("200.01"));

    // 3. PERCENT mode still uses live total_margin_balance (180 * 2% = $3.60)
    let pct_setup = setup_pending_trade("LIMIT", dec("1010"), "1000", "900", "1100", "1200", "1300").await?;
    pct_setup.mock.set_account_snapshot(AccountSnapshot {
        total_margin_balance: dec("180"),
        available_balance: dec("180"),
        wallet_balance: dec("180"),
        unrealized_pnl: Decimal::ZERO,
        total_initial_margin: Decimal::ZERO,
        total_maint_margin: Decimal::ZERO,
        can_trade: true,
        multi_assets_margin: false,
        update_time_ms: Some(1_767_300_000_000),
    });
    let executed_pct =
        execution::approve_and_execute_trade(&pct_setup.user, pct_setup.trade.id, &pct_setup.registry).await?;
    assert_eq!(executed_pct.risk_amount_usdt, db_dec("3.6"));

    Ok(())
}

#[laravel::test]
async fn stream_event_for_account_isolates_cross_tenant_exchange_order_id_collision(
    app: Application,
) -> laravel::Result<()> {
    let _ = &app;
    let tenant_a = setup_pending_trade("LIMIT", dec("1020"), "1000", "900", "1100", "1200", "1300").await?;
    let tenant_b = setup_pending_trade("LIMIT", dec("1020"), "1000", "900", "1100", "1200", "1300").await?;

    let waiting_a = execution::approve_and_execute_trade(&tenant_a.user, tenant_a.trade.id, &tenant_a.registry).await?;
    assert_eq!(waiting_a.status, "WAITING_ENTRY");

    let entry_order_a = Order::query()
        .filter(Order::trade_id.eq(waiting_a.id) & Order::purpose.eq("ENTRY"))
        .first()
        .await?
        .expect("tenant A ENTRY order");
    let colliding_oid = entry_order_a
        .exchange_order_id
        .as_deref()
        .and_then(|s| s.parse::<u64>().ok())
        .expect("numeric exchange_order_id");

    // Simulate an untracked manual order from tenant B whose exchange_order_id collides
    // with tenant A's order and has an empty client_order_id.
    let colliding_event = NormalizedStreamEvent::OrderUpdate {
        category: OrderCategory::Regular,
        order: UnifiedOrder {
            exchange_order_id: Some(colliding_oid),
            exchange_algo_id: None,
            client_order_id: String::new(),
            symbol: tenant_a.instrument.ticker.clone(),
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
        trade_id: Some("cross-tenant-collision".to_owned()),
        event_time_ms: 1_767_300_010_000,
    };

    // Scoped to tenant B: MUST NOT match or mutate tenant A's trade.
    let wrong_tenant_result = lifecycle::handle_stream_event_for_account(
        Some(tenant_b.account.id),
        colliding_event.clone(),
        &tenant_b.registry,
    )
    .await?;
    assert!(wrong_tenant_result.is_none());

    let reloaded_a = Trade::find_or_fail(waiting_a.id).await?;
    assert_eq!(reloaded_a.status, "WAITING_ENTRY");

    // Scoped to tenant A: MUST match and transition tenant A's trade to OPEN.
    let own_tenant_result = lifecycle::handle_stream_event_for_account(
        Some(tenant_a.account.id),
        colliding_event,
        &tenant_a.registry,
    )
    .await?;
    assert_eq!(own_tenant_result.expect("tenant A match").status, "OPEN");

    Ok(())
}
