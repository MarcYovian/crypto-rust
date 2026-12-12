use laravel::console::{Console, command};

pub use crate::actions::instruments::{
    SyncedBinanceInstrument, parse_binance_usdm_symbols, upsert_binance_instruments,
};

/// Sync Binance USD-M Futures perpetual instruments into the instruments table.
#[command("instruments:sync-binance-usdm")]
pub async fn sync_binance_usdm(console: &mut Console) -> laravel::Result<()> {
    console.info("Fetching Binance USD-M Futures exchange info...");
    let url = crate::actions::instruments::resolve_binance_exchange_info_url_for_cli();
    let count = crate::actions::instruments::sync_binance_usdm_from_url(&url).await?;

    console.success(format!("Synced {count} Binance USD-M Futures perpetual instruments."));

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use laravel::numeric::Decimal;

    use super::*;

    #[test]
    fn parsing_filters_status_and_contract_type() {
        let raw = r#"{
            "symbols": [
                {
                    "symbol": " btcusdt ",
                    "contractType": "PERPETUAL",
                    "status": "TRADING",
                    "onboardDate": 1591256400000,
                    "baseAsset": "BTC",
                    "quoteAsset": "USDT",
                    "pricePrecision": 2,
                    "quantityPrecision": 3,
                    "filters": [
                        {"filterType": "PRICE_FILTER", "tickSize": "0.10"},
                        {"filterType": "LOT_SIZE", "stepSize": "0.001"}
                    ]
                },
                {
                    "symbol": "ETHUSDT",
                    "contractType": "PERPETUAL",
                    "status": "SETTLING",
                    "baseAsset": "ETH",
                    "quoteAsset": "USDT"
                },
                {
                    "symbol": "ETHUSDT_250627",
                    "contractType": "CURRENT_QUARTER",
                    "status": "TRADING",
                    "baseAsset": "ETH",
                    "quoteAsset": "USDT"
                }
            ]
        }"#;

        let items = parse_binance_usdm_symbols(raw).expect("parse symbols");
        assert_eq!(items.len(), 1);

        let btc = &items[0];
        assert_eq!(btc.ticker, "BTCUSDT");
        assert_eq!(btc.name, "BTC Perpetual");
        assert_eq!(btc.base_currency, "BTC");
        assert_eq!(btc.quote_currency, "USDT");
        assert_eq!(btc.price_scale, 2);
        assert_eq!(btc.volume_scale, 3);
        assert_eq!(btc.tick_size, Some(Decimal::from_str("0.10").unwrap()));
        assert_eq!(btc.step_size, Some(Decimal::from_str("0.001").unwrap()));
        assert_eq!(btc.onboard_date.map(|date| date.as_millisecond()), Some(1591256400000));
    }

    #[test]
    fn parsing_preserves_decimal_precision_without_f64() {
        let raw = r#"{
            "symbols": [{
                "symbol": "PEPEUSDT",
                "contractType": "PERPETUAL",
                "status": "TRADING",
                "baseAsset": "PEPE",
                "quoteAsset": "USDT",
                "pricePrecision": 7,
                "quantityPrecision": 0,
                "filters": [
                    {"filterType": "PRICE_FILTER", "tickSize": "0.000000010000000123"},
                    {"filterType": "LOT_SIZE", "stepSize": "0.0000000001"}
                ]
            }]
        }"#;

        let items = parse_binance_usdm_symbols(raw).expect("parse symbols");
        let pepe = &items[0];

        assert_eq!(
            pepe.tick_size.as_ref().map(ToString::to_string).as_deref(),
            Some("0.000000010000000123")
        );
        assert_eq!(
            pepe.step_size.as_ref().map(ToString::to_string).as_deref(),
            Some("0.0000000001")
        );
        assert_eq!(pepe.price_scale, 7);
        assert_eq!(pepe.volume_scale, 0);
    }

    #[test]
    fn parsing_clamps_negative_precision_to_zero() {
        let raw = r#"{
            "symbols": [{
                "symbol": "TESTUSDT",
                "contractType": "PERPETUAL",
                "status": "TRADING",
                "baseAsset": "TEST",
                "quoteAsset": "USDT",
                "pricePrecision": -1,
                "quantityPrecision": -4
            }]
        }"#;

        let items = parse_binance_usdm_symbols(raw).expect("parse symbols");
        assert_eq!(items[0].price_scale, 0);
        assert_eq!(items[0].volume_scale, 0);
        assert_eq!(items[0].tick_size, None);
        assert_eq!(items[0].step_size, None);
        assert_eq!(items[0].onboard_date, None);
    }
}
