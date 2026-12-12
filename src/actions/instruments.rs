use std::str::FromStr;
use std::time::Duration;

use laravel::db::{self, col, values};
use laravel::numeric::Decimal;
use laravel::task;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::services::binance_market_stream::{
    build_http_client, err_msg, resolve_binance_fapi_url_if_enabled, resolve_binance_fapi_url_with_default,
};
use crate::services::redis_lock;

const BINANCE_FAPI_EXCHANGE_INFO_URL: &str = "https://fapi.binance.com/fapi/v1/exchangeInfo";
const UPSERT_CHUNK_SIZE: usize = 200;
pub const BINANCE_SYNCED_MARKER_KEY: &str = "instruments:binance_usdm:synced";
pub const BINANCE_MISS_SYNC_COOLDOWN_KEY: &str = "instruments:binance_usdm:miss_sync";
pub const BINANCE_SYNC_LOCK_KEY: &str = "instruments:binance_usdm:sync_lock";
const BINANCE_SYNCED_TTL_SECS: u64 = 24 * 3_600;
const BINANCE_MISS_SYNC_COOLDOWN_SECS: u64 = 5 * 60;
const BINANCE_SYNC_LOCK_TTL_SECS: u64 = 15;
const SYNC_LOCK_WAIT_ATTEMPTS: usize = 5;
const SYNC_LOCK_WAIT_INTERVAL: Duration = Duration::from_millis(200);

#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct InstrumentDto {
    pub id: i32,
    pub exchange_id: i16,
    pub exchange_code: String,
    pub timezone: String,
    pub is_24_7: bool,
    pub ticker: String,
    pub name: String,
    pub asset_type: String,
    pub base_currency: String,
    pub quote_currency: String,
    pub price_scale: i16,
    pub volume_scale: i16,
    pub tick_size: Option<Decimal>,
    pub is_active: bool,
    pub is_streaming: bool,
    #[serde(skip_serializing)]
    pub onboard_date: Option<Timestamp>,
}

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

pub async fn list_active(search: Option<&str>) -> laravel::Result<Vec<InstrumentDto>> {
    list_instruments(search, false).await
}

pub async fn list_instruments(search: Option<&str>, include_all: bool) -> laravel::Result<Vec<InstrumentDto>> {
    let search = search.map(str::trim).filter(|value| !value.is_empty());

    if !include_all {
        return query_db_instruments(search, false).await;
    }

    let mut attempted_sync_in_call = false;
    if !redis_lock::key_exists(BINANCE_SYNCED_MARKER_KEY).await {
        let _ = ensure_binance_instruments_synced(false).await?;
        attempted_sync_in_call = true;
    }

    let instruments = query_db_instruments(search, true).await?;

    if search.is_some()
        && instruments.is_empty()
        && !attempted_sync_in_call
        && ensure_binance_instruments_synced(true).await?
    {
        return query_db_instruments(search, true).await;
    }

    Ok(instruments)
}

pub async fn find_active_by_id(id: i32) -> laravel::Result<Option<InstrumentDto>> {
    base_instrument_query()
        .filter(col("i.id").eq(id))
        .first::<InstrumentDto>()
        .await
}

pub async fn find_active_by_ticker(ticker: &str) -> laravel::Result<Option<InstrumentDto>> {
    let normalized = ticker.trim().to_ascii_uppercase();
    if normalized.is_empty() {
        return Ok(None);
    }

    base_instrument_query()
        .filter(db::raw!("UPPER(i.ticker) = {normalized}"))
        .order_by(col("i.is_streaming").desc())
        .order_by("i.id")
        .first::<InstrumentDto>()
        .await
}

pub(crate) fn resolve_binance_exchange_info_url() -> Option<String> {
    resolve_binance_fapi_url_if_enabled("/fapi/v1/exchangeInfo", BINANCE_FAPI_EXCHANGE_INFO_URL)
}

pub(crate) fn resolve_binance_exchange_info_url_for_cli() -> String {
    resolve_binance_fapi_url_with_default("/fapi/v1/exchangeInfo", BINANCE_FAPI_EXCHANGE_INFO_URL)
}

pub async fn ensure_binance_instruments_synced(force_on_miss: bool) -> laravel::Result<bool> {
    let Some(url) = resolve_binance_exchange_info_url() else {
        return Ok(false);
    };

    if should_skip_sync(force_on_miss).await {
        return Ok(false);
    }

    let lock_token = match redis_lock::acquire_lock(BINANCE_SYNC_LOCK_KEY, BINANCE_SYNC_LOCK_TTL_SECS).await {
        Ok(Some(token)) => token,
        Ok(None) => {
            for _ in 0..SYNC_LOCK_WAIT_ATTEMPTS {
                task::sleep(SYNC_LOCK_WAIT_INTERVAL).await;
                if !redis_lock::key_exists(BINANCE_SYNC_LOCK_KEY).await {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        Err(err) => {
            tracing::warn!(error = %err, "Failed acquiring Redis lock for Binance instrument sync; falling back to local DB");
            return Ok(false);
        }
    };

    if should_skip_sync(force_on_miss).await {
        redis_lock::release_lock_quietly(BINANCE_SYNC_LOCK_KEY, &lock_token).await;
        return Ok(force_on_miss);
    }

    let outcome = match sync_binance_usdm_from_url(&url).await {
        Ok(_) => {
            if force_on_miss {
                redis_lock::set_flag(BINANCE_MISS_SYNC_COOLDOWN_KEY, BINANCE_MISS_SYNC_COOLDOWN_SECS).await;
            }
            Ok(true)
        }
        Err(err) => {
            tracing::warn!(url = %url, error = %err, "Lazy Binance USD-M instrument sync failed; falling back to local DB");
            Ok(false)
        }
    };

    redis_lock::release_lock_quietly(BINANCE_SYNC_LOCK_KEY, &lock_token).await;
    outcome
}

pub async fn sync_binance_usdm_from_url(url: &str) -> laravel::Result<usize> {
    let exchange_id: Option<i16> = db::query!("SELECT id FROM exchanges WHERE code = 'BINANCE_FUTURES' LIMIT 1")
        .scalar()
        .await?;
    let exchange_id =
        exchange_id.ok_or_else(|| laravel::Error::msg("BINANCE_FUTURES exchange is not configured"))?;

    let client = build_http_client()?;
    let response = client.get(url).send().await.map_err(err_msg)?;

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

    if laravel::context::Context::current().is_some() {
        redis_lock::set_flag(BINANCE_SYNCED_MARKER_KEY, BINANCE_SYNCED_TTL_SECS).await;
    }

    Ok(count)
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

async fn should_skip_sync(force_on_miss: bool) -> bool {
    if force_on_miss {
        redis_lock::key_exists(BINANCE_MISS_SYNC_COOLDOWN_KEY).await
    } else {
        redis_lock::key_exists(BINANCE_SYNCED_MARKER_KEY).await
    }
}

fn base_instrument_query() -> db::Builder {
    db::table("instruments as i")
        .join("exchanges as e", col("e.id").eq(col("i.exchange_id")))
        .select([
            "i.id",
            "i.exchange_id",
            "e.code as exchange_code",
            "e.timezone",
            "e.is_24_7",
            "i.ticker",
            "i.name",
            "i.asset_type",
            "i.base_currency",
            "i.quote_currency",
            "i.price_scale",
            "i.volume_scale",
            "i.tick_size",
            "i.is_active",
            "i.is_streaming",
            "i.onboard_date",
        ])
        .filter(col("i.is_active").eq(true))
}

async fn query_db_instruments(search: Option<&str>, include_all: bool) -> laravel::Result<Vec<InstrumentDto>> {
    let needle = search.map(|value| format!("%{}%", escape_like(value)));

    base_instrument_query()
        .when(!include_all, |query| query.filter(col("i.is_streaming").eq(true)))
        .when_some(needle, |query, needle| {
            query.filter(db::raw!("(i.ticker ILIKE {needle} OR i.name ILIKE {needle})"))
        })
        .when(include_all, |query| query.order_by(col("i.is_streaming").desc()))
        .order_by("i.id")
        .get::<InstrumentDto>()
        .await
}

fn parse_optional_decimal(raw: Option<&str>) -> laravel::Result<Option<Decimal>> {
    raw.map(|value| Decimal::from_str(value.trim()).map_err(err_msg))
        .transpose()
}

fn to_scale(precision: i32) -> i16 {
    i16::try_from(precision.max(0)).unwrap_or(i16::MAX)
}

fn escape_like(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());

    for ch in value.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }

    escaped
}
