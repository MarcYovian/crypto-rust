use laravel::db;
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use serde::Serialize;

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

pub async fn list_active(search: Option<&str>) -> laravel::Result<Vec<InstrumentDto>> {
    list_instruments(search, false).await
}

pub async fn list_instruments(search: Option<&str>, include_all: bool) -> laravel::Result<Vec<InstrumentDto>> {
    let search = search.map(str::trim).filter(|value| !value.is_empty());

    match (search, include_all) {
        (None, false) => {
            db::query!(
                "SELECT
                    i.id,
                    i.exchange_id,
                    e.code AS exchange_code,
                    e.timezone,
                    e.is_24_7,
                    i.ticker,
                    i.name,
                    i.asset_type,
                    i.base_currency,
                    i.quote_currency,
                    i.price_scale,
                    i.volume_scale,
                    i.tick_size,
                    i.is_active,
                    i.is_streaming,
                    i.onboard_date
                 FROM instruments i
                 JOIN exchanges e ON e.id = i.exchange_id
                 WHERE i.is_active = TRUE AND i.is_streaming = TRUE
                 ORDER BY i.id ASC"
            )
            .select_as::<InstrumentDto>()
            .await
        }
        (None, true) => {
            db::query!(
                "SELECT
                    i.id,
                    i.exchange_id,
                    e.code AS exchange_code,
                    e.timezone,
                    e.is_24_7,
                    i.ticker,
                    i.name,
                    i.asset_type,
                    i.base_currency,
                    i.quote_currency,
                    i.price_scale,
                    i.volume_scale,
                    i.tick_size,
                    i.is_active,
                    i.is_streaming,
                    i.onboard_date
                 FROM instruments i
                 JOIN exchanges e ON e.id = i.exchange_id
                 WHERE i.is_active = TRUE
                 ORDER BY i.is_streaming DESC, i.id ASC"
            )
            .select_as::<InstrumentDto>()
            .await
        }
        (Some(search), false) => {
            let needle = format!("%{}%", escape_like(search));
            db::query!(
                "SELECT
                    i.id,
                    i.exchange_id,
                    e.code AS exchange_code,
                    e.timezone,
                    e.is_24_7,
                    i.ticker,
                    i.name,
                    i.asset_type,
                    i.base_currency,
                    i.quote_currency,
                    i.price_scale,
                    i.volume_scale,
                    i.tick_size,
                    i.is_active,
                    i.is_streaming,
                    i.onboard_date
                 FROM instruments i
                 JOIN exchanges e ON e.id = i.exchange_id
                 WHERE i.is_active = TRUE AND i.is_streaming = TRUE
                   AND (i.ticker ILIKE {needle} OR i.name ILIKE {needle})
                 ORDER BY i.id ASC"
            )
            .select_as::<InstrumentDto>()
            .await
        }
        (Some(search), true) => {
            let needle = format!("%{}%", escape_like(search));
            db::query!(
                "SELECT
                    i.id,
                    i.exchange_id,
                    e.code AS exchange_code,
                    e.timezone,
                    e.is_24_7,
                    i.ticker,
                    i.name,
                    i.asset_type,
                    i.base_currency,
                    i.quote_currency,
                    i.price_scale,
                    i.volume_scale,
                    i.tick_size,
                    i.is_active,
                    i.is_streaming,
                    i.onboard_date
                 FROM instruments i
                 JOIN exchanges e ON e.id = i.exchange_id
                 WHERE i.is_active = TRUE
                   AND (i.ticker ILIKE {needle} OR i.name ILIKE {needle})
                 ORDER BY i.is_streaming DESC, i.id ASC"
            )
            .select_as::<InstrumentDto>()
            .await
        }
    }
}

pub async fn find_active_by_id(id: i32) -> laravel::Result<Option<InstrumentDto>> {
    db::query!(
        "SELECT
            i.id,
            i.exchange_id,
            e.code AS exchange_code,
            e.timezone,
            e.is_24_7,
            i.ticker,
            i.name,
            i.asset_type,
            i.base_currency,
            i.quote_currency,
            i.price_scale,
            i.volume_scale,
            i.tick_size,
            i.is_active,
            i.is_streaming,
            i.onboard_date
         FROM instruments i
         JOIN exchanges e ON e.id = i.exchange_id
         WHERE i.id = {id} AND i.is_active = TRUE"
    )
    .select_one_as::<InstrumentDto>()
    .await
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
