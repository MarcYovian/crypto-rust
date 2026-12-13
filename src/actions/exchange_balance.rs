use std::collections::{BTreeSet, HashSet};

use laravel::prelude::*;
use laravel::redis;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::actions::execution::{self, ExecutionError};
use crate::exchange::{
    ConnectorRegistry, ExchangeConnector, ExchangeError, IncomeHistoryRequest, IncomeRecord, IncomeType, PositionInfo,
    PositionSide,
};
use crate::models::{Exchange, ExchangeAccount};
use crate::services::crypto_vault::VaultError;
use crate::services::redis_ns;

const BALANCE_CACHE_TTL_SECS: i64 = 15;
const INCOME_PAGE_LIMIT: u32 = 1000;
const MAX_INCOME_PAGES: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PnlPeriod {
    H24,
    D7,
    D30,
}

impl PnlPeriod {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::H24 => "24h",
            Self::D7 => "7d",
            Self::D30 => "30d",
        }
    }

    #[must_use]
    pub const fn duration_ms(&self) -> i64 {
        match self {
            Self::H24 => 24 * 60 * 60 * 1_000,
            Self::D7 => 7 * 24 * 60 * 60 * 1_000,
            Self::D30 => 30 * 24 * 60 * 60 * 1_000,
        }
    }

    pub fn parse_str(value: Option<&str>) -> Result<Self, ExchangeBalanceError> {
        let Some(raw) = value.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(Self::H24);
        };

        match raw.to_ascii_lowercase().as_str() {
            "24h" => Ok(Self::H24),
            "7d" => Ok(Self::D7),
            "30d" => Ok(Self::D30),
            _ => Err(ExchangeBalanceError::InvalidPeriod),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExchangeBalanceRequest {
    pub exchange_account_id: Option<String>,
    pub period: Option<String>,
    pub refresh: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeBalanceAccountDto {
    pub id: Uuid,
    pub exchange_code: String,
    pub exchange_name: String,
    pub label: String,
    pub is_testnet: bool,
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeRealizedPnlDto {
    #[serde(with = "rust_decimal::serde::str")]
    pub gross_realized_pnl: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub commission: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub funding_fee: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub net_realized_pnl: Decimal,
    pub trade_count: usize,
    pub truncated: bool,
    pub non_usdt_fee_assets: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangePositionDto {
    pub symbol: String,
    pub position_side: PositionSide,
    pub side_label: String,
    #[serde(with = "rust_decimal::serde::str")]
    pub position_amt: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub entry_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub mark_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub break_even_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub liquidation_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub unrealized_pnl: Decimal,
    #[serde(with = "rust_decimal::serde::str_option")]
    pub unrealized_roe_pct: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str")]
    pub notional: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub initial_margin: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub isolated_margin: Decimal,
    pub margin_asset: String,
    pub update_time_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeBalanceDataDto {
    pub account: Option<ExchangeBalanceAccountDto>,
    pub period: String,
    pub currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    pub wallet_balance: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub available_balance: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub total_margin_balance: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub total_initial_margin: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub total_maint_margin: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub unrealized_pnl: Decimal,
    pub realized_pnl: ExchangeRealizedPnlDto,
    pub positions: Vec<ExchangePositionDto>,
    pub fetched_at: Timestamp,
    pub cached: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ExchangeBalanceError {
    #[error("Invalid exchange_account_id: must be a valid UUID.")]
    InvalidAccountId,

    #[error("Invalid period. Allowed values: 24h, 7d, 30d.")]
    InvalidPeriod,

    #[error("Exchange account not found or inactive.")]
    AccountNotFound,

    #[error("Missing encrypted credentials for exchange account {0}.")]
    MissingCredentials(Uuid),

    #[error(transparent)]
    Exchange(#[from] ExchangeError),

    #[error(transparent)]
    Vault(#[from] VaultError),

    #[error("{0}")]
    Laravel(laravel::Error),
}

impl From<laravel::Error> for ExchangeBalanceError {
    fn from(err: laravel::Error) -> Self {
        Self::Laravel(err)
    }
}

pub async fn get_active_exchange_balance(
    user_id: u64,
    request: ExchangeBalanceRequest,
) -> Result<ExchangeBalanceDataDto, ExchangeBalanceError> {
    let registry = ConnectorRegistry::new();
    get_balance_with_registry(user_id, request, &registry).await
}

pub async fn get_balance_with_registry(
    user_id: u64,
    request: ExchangeBalanceRequest,
    registry: &ConnectorRegistry,
) -> Result<ExchangeBalanceDataDto, ExchangeBalanceError> {
    let period = PnlPeriod::parse_str(request.period.as_deref())?;
    let requested_account_id = parse_optional_uuid(request.exchange_account_id.as_deref())?;

    let account = match resolve_active_account(user_id, requested_account_id).await? {
        Some(account) => account,
        None => return Ok(empty_balance_response(period, laravel::now().timestamp())),
    };

    let use_cache = !request.refresh && !is_test_environment() && laravel::context::Context::current().is_some();
    let cache_key = balance_cache_key(user_id, account.id, period);

    if use_cache && let Some(cached) = read_cached_balance(&cache_key).await {
        return Ok(cached);
    }

    let exchange = Exchange::find_or_fail(account.exchange_id).await?;
    let connector = execution::build_connector_for_account(&account, registry)
        .await
        .map_err(map_execution_error)?;

    let now = laravel::now().timestamp();
    let end_ms = now.as_millisecond();
    let start_ms = end_ms.saturating_sub(period.duration_ms());

    let (snapshot, raw_positions, (income_records, truncated)) = tokio::try_join!(
        connector.get_account_snapshot(),
        connector.get_positions(None),
        fetch_period_income(connector.as_ref(), start_ms, end_ms),
    )?;

    let realized_pnl = aggregate_realized_pnl(&income_records, truncated);
    let positions = build_position_dtos(raw_positions);

    let dto = ExchangeBalanceDataDto {
        account: Some(ExchangeBalanceAccountDto {
            id: account.id,
            exchange_code: exchange.code,
            exchange_name: exchange.name,
            label: account.label,
            is_testnet: account.is_testnet,
            is_default: account.is_default,
        }),
        period: period.as_str().to_owned(),
        currency: "USDT".to_owned(),
        wallet_balance: snapshot.wallet_balance,
        available_balance: snapshot.available_balance,
        total_margin_balance: snapshot.total_margin_balance,
        total_initial_margin: snapshot.total_initial_margin,
        total_maint_margin: snapshot.total_maint_margin,
        unrealized_pnl: snapshot.unrealized_pnl,
        realized_pnl,
        positions,
        fetched_at: now,
        cached: false,
    };

    if use_cache {
        write_cached_balance(&cache_key, &dto).await;
    }

    Ok(dto)
}

fn parse_optional_uuid(raw: Option<&str>) -> Result<Option<Uuid>, ExchangeBalanceError> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    Uuid::parse_str(trimmed)
        .map(Some)
        .map_err(|_| ExchangeBalanceError::InvalidAccountId)
}

async fn resolve_active_account(
    user_id: u64,
    requested_account_id: Option<Uuid>,
) -> Result<Option<ExchangeAccount>, ExchangeBalanceError> {
    if let Some(account_id) = requested_account_id {
        let account = ExchangeAccount::query()
            .filter(
                ExchangeAccount::id.eq(account_id)
                    & ExchangeAccount::user_id.eq(user_id)
                    & ExchangeAccount::is_active.eq(true),
            )
            .first()
            .await?
            .ok_or(ExchangeBalanceError::AccountNotFound)?;
        return Ok(Some(account));
    }

    let account = ExchangeAccount::query()
        .filter(ExchangeAccount::user_id.eq(user_id) & ExchangeAccount::is_active.eq(true))
        .order_by(ExchangeAccount::is_default.desc())
        .order_by(ExchangeAccount::created_at.asc())
        .order_by(ExchangeAccount::id.asc())
        .first()
        .await?;

    Ok(account)
}

fn empty_balance_response(period: PnlPeriod, fetched_at: Timestamp) -> ExchangeBalanceDataDto {
    ExchangeBalanceDataDto {
        account: None,
        period: period.as_str().to_owned(),
        currency: "USDT".to_owned(),
        wallet_balance: Decimal::ZERO,
        available_balance: Decimal::ZERO,
        total_margin_balance: Decimal::ZERO,
        total_initial_margin: Decimal::ZERO,
        total_maint_margin: Decimal::ZERO,
        unrealized_pnl: Decimal::ZERO,
        realized_pnl: ExchangeRealizedPnlDto {
            gross_realized_pnl: Decimal::ZERO,
            commission: Decimal::ZERO,
            funding_fee: Decimal::ZERO,
            net_realized_pnl: Decimal::ZERO,
            trade_count: 0,
            truncated: false,
            non_usdt_fee_assets: Vec::new(),
        },
        positions: Vec::new(),
        fetched_at,
        cached: false,
    }
}

async fn fetch_period_income(
    connector: &dyn ExchangeConnector,
    start_ms: i64,
    end_ms: i64,
) -> Result<(Vec<IncomeRecord>, bool), ExchangeError> {
    let mut cursor_start_ms = start_ms;
    let mut records = Vec::new();
    let mut seen: HashSet<(Option<String>, i64, IncomeType, String, Decimal)> = HashSet::new();
    let mut truncated = false;

    for page in 0..MAX_INCOME_PAGES {
        let batch = connector
            .get_income_history(IncomeHistoryRequest {
                symbol: None,
                income_type: None,
                start_time_ms: Some(cursor_start_ms),
                end_time_ms: Some(end_ms),
                limit: Some(INCOME_PAGE_LIMIT),
            })
            .await?;

        let batch_len = batch.len();
        let mut max_time_ms = cursor_start_ms;
        let mut added = 0_usize;

        for record in batch {
            if record.time_ms > max_time_ms {
                max_time_ms = record.time_ms;
            }
            let key = (
                record.tran_id.clone(),
                record.time_ms,
                record.income_type.clone(),
                record.symbol.clone(),
                record.income.normalize(),
            );
            if seen.insert(key) {
                records.push(record);
                added += 1;
            }
        }

        if batch_len < INCOME_PAGE_LIMIT as usize {
            break;
        }

        if page + 1 == MAX_INCOME_PAGES || (max_time_ms <= cursor_start_ms && added == 0) {
            truncated = true;
            break;
        }

        cursor_start_ms = max_time_ms;
    }

    Ok((records, truncated))
}

fn aggregate_realized_pnl(records: &[IncomeRecord], truncated: bool) -> ExchangeRealizedPnlDto {
    let mut gross_realized_pnl = Decimal::ZERO;
    let mut commission = Decimal::ZERO;
    let mut funding_fee = Decimal::ZERO;
    let mut trade_count = 0_usize;
    let mut non_usdt_fee_assets = BTreeSet::new();

    for record in records {
        let asset = record.asset.trim().to_ascii_uppercase();
        let is_usdt = asset == "USDT";

        match record.income_type {
            IncomeType::RealizedPnl if is_usdt => {
                gross_realized_pnl += record.income;
                trade_count += 1;
            }
            IncomeType::Commission => {
                if is_usdt {
                    commission += record.income;
                } else if !asset.is_empty() {
                    non_usdt_fee_assets.insert(asset);
                }
            }
            IncomeType::FundingFee => {
                if is_usdt {
                    funding_fee += record.income;
                } else if !asset.is_empty() {
                    non_usdt_fee_assets.insert(asset);
                }
            }
            _ => {}
        }
    }

    let net_realized_pnl = gross_realized_pnl + commission + funding_fee;

    ExchangeRealizedPnlDto {
        gross_realized_pnl,
        commission,
        funding_fee,
        net_realized_pnl,
        trade_count,
        truncated,
        non_usdt_fee_assets: non_usdt_fee_assets.into_iter().collect(),
    }
}

fn build_position_dtos(raw_positions: Vec<PositionInfo>) -> Vec<ExchangePositionDto> {
    let mut positions: Vec<ExchangePositionDto> = raw_positions
        .into_iter()
        .filter(|pos| !pos.position_amt.is_zero())
        .map(|pos| {
            let side_label = match pos.position_side {
                PositionSide::Long => "LONG",
                PositionSide::Short => "SHORT",
                PositionSide::Both => {
                    if pos.position_amt.is_sign_negative() {
                        "SHORT"
                    } else {
                        "LONG"
                    }
                }
            }
            .to_owned();

            let unrealized_roe_pct = if pos.initial_margin > Decimal::ZERO {
                Some(
                    ((pos.unrealized_pnl / pos.initial_margin) * Decimal::from(100))
                        .round_dp(2)
                        .normalize(),
                )
            } else {
                None
            };

            ExchangePositionDto {
                symbol: pos.symbol,
                position_side: pos.position_side,
                side_label,
                position_amt: pos.position_amt,
                entry_price: pos.entry_price,
                mark_price: pos.mark_price,
                break_even_price: pos.break_even_price,
                liquidation_price: pos.liquidation_price,
                unrealized_pnl: pos.unrealized_pnl,
                unrealized_roe_pct,
                notional: pos.notional,
                initial_margin: pos.initial_margin,
                isolated_margin: pos.isolated_margin,
                margin_asset: pos.margin_asset,
                update_time_ms: pos.update_time_ms,
            }
        })
        .collect();

    positions.sort_by_key(|a| std::cmp::Reverse(a.notional.abs()));
    positions
}

fn balance_cache_key(user_id: u64, account_id: Uuid, period: PnlPeriod) -> String {
    redis_ns::key(&format!("exchange_balance:{user_id}:{account_id}:{}", period.as_str()))
}

async fn read_cached_balance(cache_key: &str) -> Option<ExchangeBalanceDataDto> {
    match redis::get(cache_key).await {
        Ok(Some(raw)) => match serde_json::from_str::<ExchangeBalanceDataDto>(&raw) {
            Ok(mut dto) => {
                dto.cached = true;
                Some(dto)
            }
            Err(err) => {
                tracing::warn!(key = %cache_key, error = %err, "Failed deserializing cached exchange balance");
                None
            }
        },
        Ok(None) => None,
        Err(err) => {
            tracing::warn!(key = %cache_key, error = %err, "Failed reading exchange balance cache from Redis");
            None
        }
    }
}

async fn write_cached_balance(cache_key: &str, dto: &ExchangeBalanceDataDto) {
    match serde_json::to_string(dto) {
        Ok(payload) => {
            if let Err(err) = redis::set_ex(cache_key, &payload, BALANCE_CACHE_TTL_SECS.seconds()).await {
                tracing::warn!(key = %cache_key, error = %err, "Failed writing exchange balance cache to Redis");
            }
        }
        Err(err) => {
            tracing::warn!(key = %cache_key, error = %err, "Failed serializing exchange balance DTO for cache");
        }
    }
}

fn map_execution_error(err: ExecutionError) -> ExchangeBalanceError {
    match err {
        ExecutionError::MissingCredentials(id) => ExchangeBalanceError::MissingCredentials(id),
        ExecutionError::Exchange(inner) => ExchangeBalanceError::Exchange(inner),
        ExecutionError::Vault(inner) => ExchangeBalanceError::Vault(inner),
        ExecutionError::Laravel(inner) => ExchangeBalanceError::Laravel(inner),
        other => ExchangeBalanceError::Laravel(laravel::Error::msg(other.to_string())),
    }
}

fn is_test_environment() -> bool {
    if cfg!(test) {
        return true;
    }
    if std::env::var("APP_ENV")
        .map(|val| val.eq_ignore_ascii_case("testing"))
        .unwrap_or(false)
    {
        return true;
    }
    laravel::context::Context::current().is_some()
        && matches!(laravel::config().app.env, laravel::config::app::Environment::Testing)
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;
    use crate::exchange::MockConnector;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).expect("decimal")
    }

    fn make_income(
        symbol: &str,
        income_type: IncomeType,
        income: &str,
        asset: &str,
        time_ms: i64,
        tran_id: Option<&str>,
    ) -> IncomeRecord {
        IncomeRecord {
            symbol: symbol.to_owned(),
            income_type,
            income: dec(income),
            asset: asset.to_owned(),
            info: String::new(),
            time_ms,
            tran_id: tran_id.map(str::to_owned),
        }
    }

    #[test]
    fn pnl_period_parses_defaults_and_rejects_invalid_values() {
        assert_eq!(PnlPeriod::parse_str(None).unwrap(), PnlPeriod::H24);
        assert_eq!(PnlPeriod::parse_str(Some("")).unwrap(), PnlPeriod::H24);
        assert_eq!(PnlPeriod::parse_str(Some("  24h ")).unwrap(), PnlPeriod::H24);
        assert_eq!(PnlPeriod::parse_str(Some("7D")).unwrap(), PnlPeriod::D7);
        assert_eq!(PnlPeriod::parse_str(Some("30d")).unwrap(), PnlPeriod::D30);

        assert!(matches!(
            PnlPeriod::parse_str(Some("100y")),
            Err(ExchangeBalanceError::InvalidPeriod)
        ));
        assert!(matches!(
            PnlPeriod::parse_str(Some("24h;DROP TABLE")),
            Err(ExchangeBalanceError::InvalidPeriod)
        ));
    }

    #[test]
    fn aggregate_realized_pnl_separates_gross_net_and_non_usdt_fees() {
        let records = vec![
            make_income("BTCUSDT", IncomeType::RealizedPnl, "150.25", "USDT", 1000, Some("1")),
            make_income("ETHUSDT", IncomeType::RealizedPnl, "-30.00", "USDT", 2000, Some("2")),
            make_income("BTCUSDT", IncomeType::Commission, "-4.50", "USDT", 2001, Some("3")),
            make_income("ETHUSDT", IncomeType::Commission, "-0.015", "BNB", 2002, Some("4")),
            make_income("BTCUSDT", IncomeType::FundingFee, "-1.75", "USDT", 2003, Some("5")),
            make_income("SOLUSDT", IncomeType::FundingFee, "-0.02", "BUSD", 2004, Some("6")),
            make_income("", IncomeType::Transfer, "500.00", "USDT", 2005, Some("7")),
        ];

        let summary = aggregate_realized_pnl(&records, false);
        assert_eq!(summary.gross_realized_pnl, dec("120.25"));
        assert_eq!(summary.commission, dec("-4.50"));
        assert_eq!(summary.funding_fee, dec("-1.75"));
        assert_eq!(summary.net_realized_pnl, dec("114.00"));
        assert_eq!(summary.trade_count, 2);
        assert!(!summary.truncated);
        assert_eq!(summary.non_usdt_fee_assets, vec!["BNB".to_owned(), "BUSD".to_owned()]);
    }

    #[test]
    fn build_position_dtos_filters_zero_sorts_by_abs_notional_and_computes_roe() {
        let positions = vec![
            PositionInfo {
                symbol: "DOGEUSDT".to_owned(),
                position_side: PositionSide::Both,
                position_amt: Decimal::ZERO,
                entry_price: Decimal::ZERO,
                break_even_price: Decimal::ZERO,
                mark_price: dec("0.20"),
                unrealized_pnl: Decimal::ZERO,
                liquidation_price: Decimal::ZERO,
                isolated_margin: Decimal::ZERO,
                notional: Decimal::ZERO,
                margin_asset: "USDT".to_owned(),
                initial_margin: Decimal::ZERO,
                maint_margin: Decimal::ZERO,
                update_time_ms: 1000,
            },
            PositionInfo {
                symbol: "ETHUSDT".to_owned(),
                position_side: PositionSide::Both,
                position_amt: dec("-1.5"),
                entry_price: dec("3200"),
                break_even_price: dec("3198"),
                mark_price: dec("3100"),
                unrealized_pnl: dec("150"),
                liquidation_price: dec("3600"),
                isolated_margin: Decimal::ZERO,
                notional: dec("-4650"),
                margin_asset: "USDT".to_owned(),
                initial_margin: dec("465"),
                maint_margin: dec("23.25"),
                update_time_ms: 2000,
            },
            PositionInfo {
                symbol: "BTCUSDT".to_owned(),
                position_side: PositionSide::Long,
                position_amt: dec("0.05"),
                entry_price: dec("64000"),
                break_even_price: dec("64050"),
                mark_price: dec("65000"),
                unrealized_pnl: dec("50"),
                liquidation_price: dec("58000"),
                isolated_margin: dec("320"),
                notional: dec("3250"),
                margin_asset: "USDT".to_owned(),
                initial_margin: dec("500"),
                maint_margin: dec("16.25"),
                update_time_ms: 3000,
            },
        ];

        let dtos = build_position_dtos(positions);
        assert_eq!(dtos.len(), 2);
        assert_eq!(dtos[0].symbol, "ETHUSDT");
        assert_eq!(dtos[0].side_label, "SHORT");
        assert_eq!(dtos[0].unrealized_roe_pct, Some(dec("32.26")));
        assert_eq!(dtos[1].symbol, "BTCUSDT");
        assert_eq!(dtos[1].side_label, "LONG");
        assert_eq!(dtos[1].unrealized_roe_pct, Some(dec("10")));
    }

    #[tokio::test]
    async fn fetch_period_income_paginates_deduplicates_and_caps_at_five_pages() {
        let mock = MockConnector::new(false);
        let mut records = Vec::with_capacity(5_050);
        // Span timestamps across records while sharing boundary timestamps to exercise overlap deduplication.
        for idx in 0..5_050_i64 {
            let time_ms = 1_767_000_000_000 + (idx / 5);
            let tran_id = format!("tx-{idx}");
            records.push(make_income(
                "BTCUSDT",
                IncomeType::RealizedPnl,
                "1.00",
                "USDT",
                time_ms,
                Some(&tran_id),
            ));
        }
        mock.set_income_history(records);

        let (fetched, truncated) = fetch_period_income(&mock, 1_767_000_000_000, 1_767_000_010_000)
            .await
            .expect("paginated fetch");

        assert!(truncated);
        assert!(fetched.len() > 4_000 && fetched.len() <= 5_000);

        let unique_ids: HashSet<Option<String>> = fetched.iter().map(|r| r.tran_id.clone()).collect();
        assert_eq!(unique_ids.len(), fetched.len());
    }
}
