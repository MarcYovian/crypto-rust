use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;

use crate::models::{ChartLayout, Exchange};

#[model(table = "instruments")]
pub struct Instrument {
    pub id: i32,
    pub exchange_id: i16,
    pub ticker: String,
    pub name: String,
    #[default]
    pub asset_type: String,
    #[default]
    pub market_type: String,
    #[default]
    pub contract_type: String,
    pub base_currency: String,
    pub quote_currency: String,
    #[default]
    pub price_scale: i16,
    #[default]
    pub volume_scale: i16,
    #[default]
    pub is_active: bool,
    #[default]
    pub is_streaming: bool,
    pub tick_size: Option<Decimal>,
    pub step_size: Option<Decimal>,
    pub min_qty: Option<Decimal>,
    pub max_qty: Option<Decimal>,
    pub min_notional: Option<Decimal>,
    #[default]
    pub max_leverage: i32,
    pub onboard_date: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub exchange: BelongsTo<Exchange>,
    #[has_many]
    pub chart_layouts: HasMany<ChartLayout>,
}

#[factory(Instrument)]
pub struct InstrumentFactory;

impl InstrumentFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Instrument> {
        let num = fake.unique().number(10000..=99999);
        let base = format!("TEST{num}");

        create!(Instrument {
            exchange_id: 2_i16,
            ticker: format!("{base}USDT"),
            name: format!("{base} Perpetual"),
            asset_type: "CRYPTO",
            market_type: "futures",
            contract_type: "PERPETUAL",
            base_currency: base,
            quote_currency: "USDT",
            price_scale: 2_i16,
            volume_scale: 4_i16,
            is_active: true,
            is_streaming: false,
            max_leverage: 125_i32,
        })
    }

    pub fn binance(self) -> Self {
        self.state(|instrument, _| instrument.exchange_id(1_i16))
    }

    pub fn inactive(self) -> Self {
        self.state(|instrument, _| instrument.is_active(false))
    }

    pub fn streaming(self) -> Self {
        self.state(|instrument, _| instrument.is_streaming(true))
    }
}
