use app::exchange::connectors::binance::parser::BinanceResponseParser;
use app::exchange::types::{NormalizedStreamEvent, OrderCategory, OrderStatus, OrderType};
use laravel::testing::prelude::*;
use rust_decimal::Decimal;
use std::str::FromStr;

fn dec(value: &str) -> Decimal {
    Decimal::from_str(value).expect("valid decimal")
}

#[laravel::test]
async fn mark_price_combined_envelope_yields_ticks(_app: Application) -> laravel::Result<()> {
    let frame = r#"{
        "stream": "!markPrice@arr@1s",
        "data": [
            {"e":"markPriceUpdate","s":"BTCUSDT","p":"65000.12","i":"64999.99","r":"0.00010000","T":1767300000000,"E":1767300000123},
            {"e":"markPriceUpdate","symbol":"ETHUSDT","markPrice":"3200.55","indexPrice":"3200.00","lastFundingRate":"0.00020000","nextFundingTime":1767302400000,"time":1767300000456}
        ]
    }"#;

    let events = BinanceResponseParser::parse_mark_price_stream_frame(frame)?;
    assert_eq!(events.len(), 2);

    let NormalizedStreamEvent::MarkPriceTick {
        symbol,
        mark_price,
        funding_rate,
        ..
    } = &events[0]
    else {
        panic!("expected mark price tick");
    };
    assert_eq!(symbol, "BTCUSDT");
    assert_eq!(*mark_price, dec("65000.12"));
    assert_eq!(*funding_rate, Some(dec("0.00010000")));

    let NormalizedStreamEvent::MarkPriceTick { symbol, mark_price, .. } = &events[1] else {
        panic!("expected mark price tick");
    };
    assert_eq!(symbol, "ETHUSDT");
    assert_eq!(*mark_price, dec("3200.55"));

    Ok(())
}

#[laravel::test]
async fn algo_update_frame_parses_as_conditional_order(_app: Application) -> laravel::Result<()> {
    let frame = r#"{
        "e": "ALGO_UPDATE",
        "E": 1767300000123,
        "o": {
            "caid": "algo-client-1",
            "aid": 900123,
            "ai": "12345678",
            "s": "BTCUSDT",
            "o": "STOP_MARKET",
            "S": "SELL",
            "ps": "BOTH",
            "X": "TRIGGERED",
            "tp": "62000.00",
            "q": "0.010",
            "aq": "0.010",
            "ap": "61990.00",
            "R": true,
            "T": 1767300000456
        }
    }"#;

    let event = BinanceResponseParser::parse_user_stream_frame(frame)?.expect("algo event");
    let NormalizedStreamEvent::OrderUpdate { category, order, .. } = event else {
        panic!("expected order update");
    };

    assert_eq!(category, OrderCategory::AlgoConditional);
    assert_eq!(order.exchange_algo_id, Some(900123));
    assert_eq!(order.exchange_order_id, Some(12_345_678));
    assert_eq!(order.order_type, OrderType::StopMarket);
    assert_eq!(order.status, OrderStatus::Triggered);
    assert_eq!(order.trigger_price, Some(dec("62000.00")));
    assert!(order.reduce_only);

    Ok(())
}

#[laravel::test]
async fn listen_key_expired_frame_signals_stream_rotation(_app: Application) -> laravel::Result<()> {
    let event = BinanceResponseParser::parse_user_stream_frame(r#"{"e":"listenKeyExpired","E":1767300000000}"#)?;
    assert!(matches!(event, Some(NormalizedStreamEvent::StreamExpired)));
    Ok(())
}
