use std::str::FromStr;
use std::time::Duration;

use laravel::console::{Console, command};
use laravel::db::{self, values};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use serde::Deserialize;

const BINANCE_FAPI_EXCHANGE_INFO_URL: &str = "https://fapi.binance.com/fapi/v1/exchangeInfo";
const UPSERT_CHUNK_SIZE: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct SyncedBinanceInstrument {
    pub ticker: String,
    pub name: String,
    pub base_currency: String,
    pub quote_currency: String,
    pub price_scale: i16,
    pub volume_scale: i16,
    pub tick_size: Option<Decimal>,
    pub step_size: Option<Decimal>,
    pub onboard_date: Option<Timestamp>,
}

#[derive(Debug, Deserialize)]
struct BinanceExchangeInfo {
    #[serde(default)]
    symbols: Vec<BinanceSymbol>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BinanceSymbol {
    symbol: String,
    #[serde(default)]
    contract_type: Option<String>,
    #[serde(default)]
    status: String,
    #[serde(default)]
    onboard_date: Option<i64>,
    base_asset: String,
    quote_asset: String,
    #[serde(default)]
    price_precision: i32,
    #[serde(default)]
    quantity_precision: i32,
    #[serde(default)]
    filters: Vec<BinanceSymbolFilter>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BinanceSymbolFilter {
    filter_type: String,
    #[serde(default)]
    tick_size: Option<String>,
    #[serde(default)]
    step_size: Option<String>,
}

/// Sync Binance USD-M Futures perpetual instruments into the instruments table.
#[command("instruments:sync-binance-usdm")]
pub async fn sync_binance_usdm(console: &mut Console) -> laravel::Result<()> {
    let exchange_id: Option<i16> = db::query!("SELECT id FROM exchanges WHERE code = 'BINANCE_FUTURES' LIMIT 1")
        .scalar()
        .await?;
    let exchange_id = exchange_id.ok_or_else(|| laravel::Error::msg("BINANCE_FUTURES exchange is not configured"))?;

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(err_msg)?;

    console.info("Fetching Binance USD-M Futures exchange info...");
    let response = client
        .get(BINANCE_FAPI_EXCHANGE_INFO_URL)
        .send()
        .await
        .map_err(err_msg)?;

    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(laravel::Error::msg(format!(
            "Binance exchangeInfo request failed with status {status}: {body}"
        )));
    }

    let body = response.text().await.map_err(err_msg)?;
    let items = parse_binance_usdm_symbols(&body)?;
    let count = upsert_binance_instruments(exchange_id, &items).await?;

    console.success(format!("Synced {count} Binance USD-M Futures perpetual instruments."));

    Ok(())
}

pub fn parse_binance_usdm_symbols(raw_json: &str) -> laravel::Result<Vec<SyncedBinanceInstrument>> {
    let exchange_info: BinanceExchangeInfo = serde_json::from_str(raw_json).map_err(err_msg)?;

    let mut items = Vec::new();
    for symbol in exchange_info.symbols {
        if symbol.status != "TRADING" || symbol.contract_type.as_deref() != Some("PERPETUAL") {
            continue;
        }

        let mut tick_size = None;
        let mut step_size = None;
        for filter in &symbol.filters {
            match filter.filter_type.as_str() {
                "PRICE_FILTER" => {
                    tick_size = parse_optional_decimal(filter.tick_size.as_deref())?;
                }
                "LOT_SIZE" => {
                    step_size = parse_optional_decimal(filter.step_size.as_deref())?;
                }
                _ => {}
            }
        }

        let onboard_date = symbol
            .onboard_date
            .map(Timestamp::from_millisecond)
            .transpose()
            .map_err(err_msg)?;
        let base_currency = symbol.base_asset.trim().to_string();

        items.push(SyncedBinanceInstrument {
            ticker: symbol.symbol.trim().to_ascii_uppercase(),
            name: format!("{base_currency} Perpetual"),
            base_currency,
            quote_currency: symbol.quote_asset.trim().to_string(),
            price_scale: to_scale(symbol.price_precision),
            volume_scale: to_scale(symbol.quantity_precision),
            tick_size,
            step_size,
            onboard_date,
        });
    }

    Ok(items)
}

pub async fn upsert_binance_instruments(exchange_id: i16, items: &[SyncedBinanceInstrument]) -> laravel::Result<usize> {
    if items.is_empty() {
        return Ok(0);
    }

    let now = laravel::now().timestamp();
    let mut affected = 0_u64;

    for chunk in items.chunks(UPSERT_CHUNK_SIZE) {
        let mut rows = Vec::with_capacity(chunk.len());
        for item in chunk {
            rows.push(values! {
                exchange_id: exchange_id,
                ticker: &item.ticker,
                name: &item.name,
                asset_type: "CRYPTO",
                base_currency: &item.base_currency,
                quote_currency: &item.quote_currency,
                price_scale: item.price_scale,
                volume_scale: item.volume_scale,
                is_active: true,
                is_streaming: false,
                tick_size: item.tick_size.clone(),
                step_size: item.step_size.clone(),
                onboard_date: item.onboard_date,
                created_at: now,
                updated_at: now,
            });
        }

        affected += db::table("instruments")
            .upsert(
                rows,
                ["exchange_id", "ticker"],
                [
                    "asset_type",
                    "base_currency",
                    "quote_currency",
                    "price_scale",
                    "volume_scale",
                    "is_active",
                    "tick_size",
                    "step_size",
                    "onboard_date",
                    "updated_at",
                ],
            )
            .await?;
    }

    Ok(affected as usize)
}

fn parse_optional_decimal(raw: Option<&str>) -> laravel::Result<Option<Decimal>> {
    raw.map(|value| Decimal::from_str(value.trim()).map_err(err_msg))
        .transpose()
}

fn to_scale(precision: i32) -> i16 {
    i16::try_from(precision.max(0)).unwrap_or(i16::MAX)
}

fn err_msg(err: impl std::error::Error) -> laravel::Error {
    let mut parts = vec![err.to_string()];
    let mut current = err.source();
    while let Some(source) = current {
        parts.push(source.to_string());
        current = source.source();
    }
    laravel::Error::msg(parts.join(": "))
}

#[cfg(test)]
mod tests {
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
