use laravel::db;
use laravel::model::update;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::{Timestamp, ToSpan, civil::Date};
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::json;

use crate::models::{DailyRiskLedger, ExchangeAccount, ExchangeAccountPolicy, TradeEvent, User, UserTradingProfile};
use crate::services::redis_risk;

#[derive(Clone, Debug, Serialize)]
pub struct RiskAccountStatusDto {
    pub exchange_account_id: Uuid,
    pub exchange_code: String,
    pub label: String,
    pub trade_date: Date,
    pub starting_equity: Decimal,
    pub current_equity: Decimal,
    pub cumulative_realized_loss: Decimal,
    pub cumulative_loss_pct: Decimal,
    pub daily_loss_limit_pct: Decimal,
    pub circuit_breaker_status: String,
    pub circuit_breaker_until: Option<Timestamp>,
}

#[derive(Clone, Debug, Serialize)]
pub struct EffectiveRiskPreview {
    pub mode: String,
    pub risk_pct: String,
    pub step: Option<String>,
    pub snapshot_equity: Option<String>,
    pub risk_basis: Option<String>,
    pub risk_amount_usdt: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AccountEffectiveRiskPreview {
    pub exchange_account_id: Uuid,
    pub exchange_code: String,
    pub label: String,
    #[serde(flatten)]
    pub preview: EffectiveRiskPreview,
}

#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct AuditLogDto {
    pub id: Uuid,
    pub user_id: i64,
    pub user_name: String,
    pub user_email: Option<String>,
    pub exchange_account_id: Option<Uuid>,
    pub exchange_account_label: Option<String>,
    pub exchange_code: Option<String>,
    pub trade_id: Option<Uuid>,
    pub event_type: String,
    #[db(json)]
    pub payload: serde_json::Value,
    pub created_at: Timestamp,
}

#[derive(Debug, thiserror::Error)]
pub enum RiskActionError {
    #[error("A circuit breaker reset is already in progress for this exchange account.")]
    DuplicateResetInProgress,

    #[error("Trading is paused because the circuit breaker is active.")]
    CircuitBreakerActive,

    #[error("Trading bot is currently paused in your profile settings.")]
    BotPaused,

    #[error("Maximum concurrent active trades limit ({limit}) reached ({active} active).")]
    MaxConcurrentTradesReached { active: i64, limit: i32 },

    #[error("{0}")]
    Laravel(laravel::Error),
}

impl From<laravel::Error> for RiskActionError {
    fn from(err: laravel::Error) -> Self {
        Self::Laravel(err)
    }
}

impl From<laravel::validation::InvalidInput> for RiskActionError {
    fn from(err: laravel::validation::InvalidInput) -> Self {
        Self::Laravel(err.into())
    }
}

#[derive(Debug, db::FromRow)]
struct ExpiredCircuitBreakerRow {
    id: Uuid,
    user_id: i64,
}

#[derive(Debug, db::FromRow)]
struct RiskAccountRow {
    exchange_account_id: Uuid,
    exchange_code: String,
    label: String,
    circuit_breaker_status: String,
    circuit_breaker_until: Option<Timestamp>,
    starting_equity: Option<Decimal>,
    current_equity: Option<Decimal>,
    cumulative_realized_loss: Option<Decimal>,
    reset_at: Option<Timestamp>,
}

pub fn compute_loss_pct(cumulative_loss: &Decimal, starting_equity: &Decimal) -> Decimal {
    let zero = Decimal::from(0);
    if *starting_equity <= zero || *cumulative_loss <= zero {
        return zero.with_scale(4);
    }

    ((cumulative_loss.clone() * Decimal::from(100)) / starting_equity.clone())
        .round(4)
        .with_scale(4)
}

pub async fn record_audit_event(
    user_id: u64,
    exchange_account_id: Option<Uuid>,
    trade_id: Option<Uuid>,
    event_type: impl Into<String>,
    payload: serde_json::Value,
) -> laravel::Result<TradeEvent> {
    TradeEvent::create()
        .user_id(user_id)
        .exchange_account_id(exchange_account_id)
        .trade_id(trade_id)
        .event_type(event_type.into())
        .payload(payload)
        .await
}

pub async fn assert_trading_allowed(user_id: u64, exchange_account_id: Uuid) -> Result<(), RiskActionError> {
    if let Some(profile) = UserTradingProfile::find(user_id).await?
        && profile.is_bot_paused
    {
        return Err(RiskActionError::BotPaused);
    }

    let uid = i64::try_from(user_id).map_err(|_| laravel::Error::msg("invalid user_id"))?;
    let account = ExchangeAccount::find_or_fail(exchange_account_id).await?;
    if account.user_id != user_id {
        None::<()>.or_abort(404)?;
    }

    let mut auto_unlocked = false;

    if account.circuit_breaker_status == "LOCKED" {
        let now_ts = laravel::now().timestamp();
        let cooldown_expired = account.circuit_breaker_until.is_some_and(|until| until <= now_ts);

        if !cooldown_expired {
            return Err(RiskActionError::CircuitBreakerActive);
        }

        let unlocked = db::transaction(async |tx| {
            db::query!(
                tx,
                "SELECT id FROM exchange_accounts WHERE id = {exchange_account_id} AND user_id = {uid} FOR UPDATE"
            )
            .select_one()
            .await?
            .or_abort(404)?;

            let mut locked_account = ExchangeAccount::find_or_fail(exchange_account_id).await?;
            let current_now = laravel::now().timestamp();
            let still_locked = locked_account.circuit_breaker_status == "LOCKED";
            let still_expired = locked_account
                .circuit_breaker_until
                .is_some_and(|until| until <= current_now);

            if still_locked && !still_expired {
                return Ok::<bool, laravel::Error>(false);
            }

            if still_locked && still_expired {
                let previous_until = locked_account.circuit_breaker_until;
                update!(locked_account {
                    circuit_breaker_status: "NORMAL",
                    circuit_breaker_until: None::<Timestamp>,
                })
                .await?;

                record_audit_event(
                    user_id,
                    Some(exchange_account_id),
                    None,
                    "CIRCUIT_BREAKER_AUTO_UNLOCKED",
                    json!({
                        "exchange_account_id": exchange_account_id,
                        "previous_circuit_breaker_until": previous_until,
                        "unlocked_at": current_now,
                    }),
                )
                .await?;
            }

            Ok::<bool, laravel::Error>(true)
        })
        .await?;

        if !unlocked {
            return Err(RiskActionError::CircuitBreakerActive);
        }

        if let Err(err) = redis_risk::clear_circuit_breaker_data(exchange_account_id).await {
            tracing::warn!(
                exchange_account_id = %exchange_account_id,
                error = %err,
                "Failed to clear Redis circuit breaker data after auto-unlock"
            );
        }

        auto_unlocked = true;
    }

    if auto_unlocked {
        crate::services::ws_publisher::publish_risk_update(
            user_id,
            json!({
                "exchange_account_id": exchange_account_id,
                "circuit_breaker_status": "NORMAL",
            }),
        );
    }

    if !auto_unlocked {
        match redis_risk::is_circuit_breaker_locked(exchange_account_id).await {
            Ok(true) => return Err(RiskActionError::CircuitBreakerActive),
            Ok(false) => {}
            Err(err) => {
                tracing::warn!(
                    exchange_account_id = %exchange_account_id,
                    error = %err,
                    "Redis is_circuit_breaker_locked failed, relying on DB circuit_breaker_status"
                );
            }
        }
    }

    Ok(())
}

pub async fn assert_within_concurrent_trade_limit(user_id: u64) -> Result<(), RiskActionError> {
    let uid = i64::try_from(user_id).map_err(|_| laravel::Error::msg("invalid user_id"))?;

    let breach = db::transaction(async |tx| {
        db::query!(tx, "SELECT id FROM users WHERE id = {uid} FOR UPDATE")
            .select_one()
            .await?;

        let max_concurrent = UserTradingProfile::find(user_id)
            .await?
            .map(|profile| profile.max_concurrent_trades)
            .unwrap_or(3)
            .max(0);

        let active_count: i64 = db::query!(
            tx,
            "SELECT COUNT(*) FROM trades
             WHERE user_id = {uid}
               AND status IN ('EXECUTING', 'WAITING_ENTRY', 'OPEN', 'PARTIALLY_CLOSED')"
        )
        .scalar()
        .await?
        .unwrap_or(0);

        if active_count >= i64::from(max_concurrent) {
            return Ok::<_, laravel::Error>(Some((active_count, max_concurrent)));
        }

        Ok::<_, laravel::Error>(None)
    })
    .await?;

    if let Some((active, limit)) = breach {
        return Err(RiskActionError::MaxConcurrentTradesReached { active, limit });
    }

    Ok(())
}

pub async fn get_risk_status_for_user(
    user_id: u64,
    optional_exchange_account_id: Option<Uuid>,
) -> laravel::Result<Vec<RiskAccountStatusDto>> {
    let uid = i64::try_from(user_id).map_err(|_| laravel::Error::msg("invalid user_id"))?;
    let today = laravel::time::today();

    let daily_loss_limit_pct = UserTradingProfile::find(user_id)
        .await?
        .map(|profile| profile.daily_loss_limit_pct)
        .unwrap_or_else(|| "5.00".parse::<Decimal>().expect("valid fallback daily_loss_limit_pct"));

    let rows = if let Some(account_id) = optional_exchange_account_id {
        let row = db::query!(
            "SELECT
                ea.id AS exchange_account_id,
                ex.code AS exchange_code,
                ea.label,
                ea.circuit_breaker_status,
                ea.circuit_breaker_until,
                drl.starting_equity,
                drl.current_equity,
                drl.cumulative_realized_loss,
                drl.reset_at
            FROM exchange_accounts ea
            JOIN exchanges ex ON ex.id = ea.exchange_id
            LEFT JOIN daily_risk_ledgers drl
                ON drl.exchange_account_id = ea.id AND drl.trade_date = {today}
            WHERE ea.id = {account_id} AND ea.user_id = {uid}"
        )
        .select_one_as::<RiskAccountRow>()
        .await?
        .or_abort(404)?;

        vec![row]
    } else {
        db::query!(
            "SELECT
                ea.id AS exchange_account_id,
                ex.code AS exchange_code,
                ea.label,
                ea.circuit_breaker_status,
                ea.circuit_breaker_until,
                drl.starting_equity,
                drl.current_equity,
                drl.cumulative_realized_loss,
                drl.reset_at
            FROM exchange_accounts ea
            JOIN exchanges ex ON ex.id = ea.exchange_id
            LEFT JOIN daily_risk_ledgers drl
                ON drl.exchange_account_id = ea.id AND drl.trade_date = {today}
            WHERE ea.user_id = {uid} AND ea.is_active = TRUE
            ORDER BY ea.is_default DESC, ea.created_at ASC, ea.id ASC"
        )
        .select_as::<RiskAccountRow>()
        .await?
    };

    let zero_8 = Decimal::from(0).with_scale(8);
    let mut statuses = Vec::with_capacity(rows.len());

    for row in rows {
        let starting_equity = row.starting_equity.unwrap_or_else(|| zero_8.clone()).with_scale(8);
        let current_equity = row.current_equity.unwrap_or_else(|| zero_8.clone()).with_scale(8);
        let ledger_loss = row
            .cumulative_realized_loss
            .unwrap_or_else(|| zero_8.clone())
            .with_scale(8);

        let redis_loss = match redis_risk::rolling_loss(row.exchange_account_id).await {
            Ok(loss) => Some(loss.with_scale(8)),
            Err(err) => {
                tracing::warn!(
                    exchange_account_id = %row.exchange_account_id,
                    error = %err,
                    "Redis rolling_loss failed, falling back to DB ledger"
                );
                None
            }
        };

        let active_loss = match (row.reset_at.is_some(), redis_loss) {
            (true, Some(loss)) => loss,
            (true, None) => zero_8.clone(),
            (false, Some(loss)) => ledger_loss.max(loss).with_scale(8),
            (false, None) => ledger_loss,
        };

        let cumulative_loss_pct = compute_loss_pct(&active_loss, &starting_equity);

        statuses.push(RiskAccountStatusDto {
            exchange_account_id: row.exchange_account_id,
            exchange_code: row.exchange_code,
            label: row.label,
            trade_date: today,
            starting_equity,
            current_equity,
            cumulative_realized_loss: active_loss,
            cumulative_loss_pct,
            daily_loss_limit_pct: daily_loss_limit_pct.clone(),
            circuit_breaker_status: row.circuit_breaker_status,
            circuit_breaker_until: row.circuit_breaker_until,
        });
    }

    Ok(statuses)
}

/// Releases circuit breakers whose cooldown has elapsed. Returns the number
/// of accounts that were unlocked.
pub async fn release_expired_circuit_breakers() -> laravel::Result<usize> {
    let now_ts = laravel::now().timestamp();
    let rows = db::query!(
        "SELECT id, user_id FROM exchange_accounts
         WHERE circuit_breaker_status = 'LOCKED'
           AND circuit_breaker_until IS NOT NULL
           AND circuit_breaker_until <= {now_ts}
         ORDER BY circuit_breaker_until ASC
         LIMIT 100"
    )
    .select_as::<ExpiredCircuitBreakerRow>()
    .await?;

    let mut released = 0;
    for row in rows {
        let account_id = row.id;
        let user_id = u64::try_from(row.user_id).unwrap_or_default();

        let unlocked = db::transaction(async |tx| {
            db::query!(
                tx,
                "SELECT id FROM exchange_accounts WHERE id = {account_id} AND circuit_breaker_status = 'LOCKED' FOR UPDATE"
            )
            .select_one()
            .await?;

            let mut account = ExchangeAccount::find_or_fail(account_id).await?;
            let current_now = laravel::now().timestamp();
            let still_expired = account
                .circuit_breaker_until
                .is_some_and(|until| until <= current_now);

            if account.circuit_breaker_status != "LOCKED" || !still_expired {
                return Ok::<bool, laravel::Error>(false);
            }

            let previous_until = account.circuit_breaker_until;
            update!(account {
                circuit_breaker_status: "NORMAL",
                circuit_breaker_until: None::<Timestamp>,
            })
            .await?;

            record_audit_event(
                user_id,
                Some(account_id),
                None,
                "CIRCUIT_BREAKER_AUTO_UNLOCKED",
                json!({
                    "exchange_account_id": account_id,
                    "previous_circuit_breaker_until": previous_until,
                    "unlocked_at": current_now,
                }),
            )
            .await?;

            Ok::<bool, laravel::Error>(true)
        })
        .await?;

        if unlocked {
            released += 1;
            if let Err(err) = redis_risk::clear_circuit_breaker_data(account_id).await {
                tracing::warn!(
                    exchange_account_id = %account_id,
                    error = %err,
                    "Failed to clear Redis circuit breaker data after auto-unlock"
                );
            }
            crate::services::ws_publisher::publish_risk_update(
                user_id,
                json!({
                    "exchange_account_id": account_id,
                    "circuit_breaker_status": "NORMAL",
                }),
            );
        }
    }

    Ok(released)
}

pub async fn record_realized_loss(
    user_id: u64,
    exchange_account_id: Uuid,
    loss_usdt: Decimal,
    starting_equity: Decimal,
    daily_loss_limit_pct: Decimal,
) -> laravel::Result<DailyRiskLedger> {
    let uid = i64::try_from(user_id).map_err(|_| laravel::Error::msg("invalid user_id"))?;
    let now = laravel::now();
    let now_ts = now.timestamp();
    let until_ts = (now.clone() + 24.hours()).timestamp();
    let today = now.date();
    let zero = Decimal::from(0);
    let clean_loss = loss_usdt.max(zero.clone());
    let clean_starting = starting_equity.max(zero.clone());

    let (mut ledger, effective_starting_equity) = db::transaction(async |tx| {
        db::query!(
            tx,
            "SELECT id FROM exchange_accounts WHERE id = {exchange_account_id} AND user_id = {uid} FOR UPDATE"
        )
        .select_one()
        .await?
        .or_abort(404)?;

        let existing = DailyRiskLedger::query()
            .filter(
                DailyRiskLedger::exchange_account_id.eq(exchange_account_id) & DailyRiskLedger::trade_date.eq(today),
            )
            .first()
            .await?;

        let ledger = if let Some(mut existing) = existing {
            let eff_start = if existing.starting_equity > zero {
                existing.starting_equity.clone()
            } else {
                clean_starting.clone()
            };
            let new_current = (existing.current_equity.clone() - clean_loss.clone()).max(zero.clone());
            let new_loss = existing.cumulative_realized_loss.clone() + clean_loss.clone();

            update!(existing {
                starting_equity: eff_start,
                current_equity: new_current,
                cumulative_realized_loss: new_loss,
            })
            .await?;

            existing
        } else {
            let new_current = (clean_starting.clone() - clean_loss.clone()).max(zero.clone());
            DailyRiskLedger::create()
                .user_id(user_id)
                .exchange_account_id(exchange_account_id)
                .trade_date(today)
                .starting_equity(clean_starting.clone())
                .current_equity(new_current)
                .cumulative_realized_loss(clean_loss.clone())
                .await?
        };

        let eff_start = ledger.starting_equity.clone();
        Ok::<_, laravel::Error>((ledger, eff_start))
    })
    .await?;

    let redis_loss = match redis_risk::record_loss(exchange_account_id, &clean_loss).await {
        Ok(total) => Some(total),
        Err(err) => {
            tracing::warn!(
                exchange_account_id = %exchange_account_id,
                error = %err,
                "Redis record_loss failed, falling back to DB ledger"
            );
            None
        }
    };

    let window_loss = match (ledger.reset_at.is_some(), redis_loss) {
        (true, Some(total)) => total,
        (true, None) => clean_loss,
        (false, Some(total)) => ledger.cumulative_realized_loss.clone().max(total),
        (false, None) => ledger.cumulative_realized_loss.clone(),
    };

    let breached = effective_starting_equity > zero
        && (window_loss.clone() * Decimal::from(100))
            >= (daily_loss_limit_pct.clone() * effective_starting_equity.clone());

    if breached {
        let loss_pct = compute_loss_pct(&window_loss, &effective_starting_equity);

        db::transaction(async |tx| {
            db::query!(
                tx,
                "SELECT id FROM exchange_accounts WHERE id = {exchange_account_id} AND user_id = {uid} FOR UPDATE"
            )
            .select_one()
            .await?
            .or_abort(404)?;

            let mut account = ExchangeAccount::find_or_fail(exchange_account_id).await?;
            let newly_tripped = account.circuit_breaker_status != "LOCKED";

            if newly_tripped {
                update!(ledger {
                    circuit_breaker_triggered: true,
                    triggered_at: Some(now_ts),
                    reset_at: None,
                    reset_reason: None,
                })
                .await?;

                update!(account {
                    circuit_breaker_status: "LOCKED",
                    circuit_breaker_until: Some(until_ts),
                })
                .await?;

                record_audit_event(
                    user_id,
                    Some(exchange_account_id),
                    None,
                    "CIRCUIT_BREAKER_TRIPPED",
                    json!({
                        "exchange_account_id": exchange_account_id,
                        "trade_date": today,
                        "starting_equity": effective_starting_equity,
                        "window_loss": window_loss,
                        "cumulative_loss_pct": loss_pct,
                        "daily_loss_limit_pct": daily_loss_limit_pct,
                        "circuit_breaker_until": until_ts,
                    }),
                )
                .await?;
            }

            Ok::<_, laravel::Error>(())
        })
        .await?;

        if let Err(err) = redis_risk::set_circuit_breaker_lock(exchange_account_id, 86_400).await {
            tracing::warn!(
                exchange_account_id = %exchange_account_id,
                error = %err,
                "Failed to set Redis circuit breaker lock"
            );
        }
    }

    let circuit_breaker_status = if breached { "LOCKED" } else { "NORMAL" };
    crate::services::ws_publisher::publish_risk_update(
        user_id,
        json!({
            "exchange_account_id": exchange_account_id,
            "circuit_breaker_status": circuit_breaker_status,
            "cumulative_realized_loss": ledger.cumulative_realized_loss,
        }),
    );

    Ok(ledger)
}

pub async fn reset_circuit_breaker(
    user: &User,
    exchange_account_id: Uuid,
    confirm: bool,
    reason: Option<String>,
) -> Result<RiskAccountStatusDto, RiskActionError> {
    if !confirm {
        invalid!(confirm => "You must confirm that you understand trading will resume.");
    }

    let account = ExchangeAccount::find_or_fail(exchange_account_id).await?;
    user.authorize(ExchangeAccountPolicy::update, &account).await?;

    if let Some(profile) = UserTradingProfile::find(user.id).await?
        && profile.is_bot_paused
    {
        return Err(RiskActionError::BotPaused);
    }

    let lock_key = redis_risk::reset_lock_key(exchange_account_id);
    let lock_token = match redis_risk::acquire_lock(&lock_key, 10).await {
        Ok(Some(token)) => Some(token),
        Ok(None) => return Err(RiskActionError::DuplicateResetInProgress),
        Err(err) => {
            tracing::warn!(
                exchange_account_id = %exchange_account_id,
                error = %err,
                "Redis acquire_lock failed, proceeding with DB row lock"
            );
            None
        }
    };

    let clean_reason = reason.map(|r| r.trim().to_owned()).filter(|r| !r.is_empty());

    let uid = i64::try_from(user.id).map_err(|_| laravel::Error::msg("invalid user_id"))?;
    let now_ts = laravel::now().timestamp();
    let today = laravel::time::today();

    let tx_result = db::transaction(async |tx| {
        db::query!(
            tx,
            "SELECT id FROM exchange_accounts WHERE id = {exchange_account_id} AND user_id = {uid} FOR UPDATE"
        )
        .select_one()
        .await?
        .or_abort(404)?;

        let mut locked_account = ExchangeAccount::find_or_fail(exchange_account_id).await?;
        update!(locked_account {
            circuit_breaker_status: "NORMAL",
            circuit_breaker_until: None,
        })
        .await?;

        let target_ledger = match DailyRiskLedger::query()
            .filter(
                DailyRiskLedger::exchange_account_id.eq(exchange_account_id) & DailyRiskLedger::trade_date.eq(today),
            )
            .first()
            .await?
        {
            Some(ledger) => Some(ledger),
            None => {
                DailyRiskLedger::query()
                    .filter(
                        DailyRiskLedger::exchange_account_id.eq(exchange_account_id)
                            & DailyRiskLedger::circuit_breaker_triggered.eq(true)
                            & DailyRiskLedger::reset_at.is_null(),
                    )
                    .order_by(DailyRiskLedger::trade_date.desc())
                    .first()
                    .await?
            }
        };

        if let Some(mut ledger) = target_ledger {
            update!(ledger {
                reset_at: Some(now_ts),
                reset_reason: clean_reason.clone(),
            })
            .await?;
        }

        record_audit_event(
            user.id,
            Some(exchange_account_id),
            None,
            "CIRCUIT_BREAKER_RESET",
            json!({
                "exchange_account_id": exchange_account_id,
                "reason": clean_reason,
                "reset_at": now_ts,
            }),
        )
        .await?;

        Ok::<_, laravel::Error>(())
    })
    .await;

    if tx_result.is_ok()
        && let Err(err) = redis_risk::clear_circuit_breaker_data(exchange_account_id).await
    {
        tracing::warn!(
            exchange_account_id = %exchange_account_id,
            error = %err,
            "Failed to clear Redis circuit breaker data"
        );
    }

    if let Some(token) = lock_token
        && let Err(err) = redis_risk::release_lock(&lock_key, &token).await
    {
        tracing::warn!(
            exchange_account_id = %exchange_account_id,
            error = %err,
            "Failed to release Redis reset lock"
        );
    }

    tx_result?;

    let status = get_risk_status_for_user(user.id, Some(exchange_account_id))
        .await?
        .into_iter()
        .next()
        .or_abort(404)?;

    crate::services::ws_publisher::publish_risk_update(user.id, json!(&status));

    Ok(status)
}

pub async fn list_audit_logs_for_user(user_id: u64, limit: u32) -> laravel::Result<Vec<AuditLogDto>> {
    let uid = i64::try_from(user_id).map_err(|_| laravel::Error::msg("invalid user_id"))?;
    let safe_limit = i64::from(limit.clamp(1, 200));

    db::query!(
        "SELECT
            id,
            user_id,
            user_name,
            user_email,
            exchange_account_id,
            exchange_account_label,
            exchange_code,
            trade_id,
            event_type,
            payload,
            created_at
        FROM audit_logs
        WHERE user_id = {uid}
        ORDER BY created_at DESC, id DESC
        LIMIT {safe_limit}"
    )
    .select_as::<AuditLogDto>()
    .await
}

/// Idempotently records today's (UTC) starting equity for an account and returns the stored value.
/// First writer wins; later calls on the same UTC date never overwrite a positive snapshot.
pub async fn ensure_daily_equity_snapshot(
    user_id: u64,
    exchange_account_id: Uuid,
    equity: Decimal,
) -> laravel::Result<Decimal> {
    let uid = i64::try_from(user_id).map_err(|_| laravel::Error::msg("invalid user_id"))?;
    let today = laravel::now().date();
    let zero = Decimal::from(0);
    let clean_equity = equity.max(zero.clone());

    db::transaction(async |tx| {
        db::query!(
            tx,
            "SELECT id FROM exchange_accounts WHERE id = {exchange_account_id} AND user_id = {uid} FOR UPDATE"
        )
        .select_one()
        .await?
        .or_abort(404)?;

        db::query!(
            tx,
            "INSERT INTO daily_risk_ledgers (user_id, exchange_account_id, trade_date, starting_equity, current_equity)
             VALUES ({uid}, {exchange_account_id}, {today}, {clean_equity}, {clean_equity})
             ON CONFLICT (exchange_account_id, trade_date) DO NOTHING"
        )
        .statement()
        .await?;

        let mut ledger = DailyRiskLedger::query()
            .filter(
                DailyRiskLedger::exchange_account_id.eq(exchange_account_id) & DailyRiskLedger::trade_date.eq(today),
            )
            .first()
            .await?
            .or_abort(404)?;

        if ledger.starting_equity <= zero && clean_equity > zero {
            let next_current = if ledger.current_equity <= zero {
                clean_equity.clone()
            } else {
                ledger.current_equity.clone()
            };
            update!(ledger {
                starting_equity: clean_equity.clone(),
                current_equity: next_current,
            })
            .await?;
        }

        Ok::<_, laravel::Error>(ledger.starting_equity)
    })
    .await
}

pub fn effective_risk_preview(profile: &UserTradingProfile, snapshot_equity: Option<&Decimal>) -> EffectiveRiskPreview {
    use std::str::FromStr;

    let pct_rust = rust_decimal::Decimal::from_str(&profile.risk_per_trade_pct.to_string()).unwrap_or_default();
    let step_rust = profile
        .risk_balance_step
        .as_ref()
        .and_then(|s| rust_decimal::Decimal::from_str(&s.to_string()).ok());
    let snap_rust = snapshot_equity
        .and_then(|eq| rust_decimal::Decimal::from_str(&eq.to_string()).ok())
        .filter(|eq| *eq > rust_decimal::Decimal::ZERO);

    let mode = profile.risk_sizing_mode.clone();
    let risk_pct = pct_rust.round_dp(2).to_string();
    let step = step_rust.map(|s| s.round_dp(2).normalize().to_string());
    let snapshot_str = snap_rust.map(|s| s.round_dp(2).to_string());

    let (risk_basis, risk_amount_usdt) = match (mode.as_str(), snap_rust, step_rust) {
        ("STEP", Some(eq), Some(st)) if st > rust_decimal::Decimal::ZERO => {
            match crate::services::position_sizer::step_risk_basis(eq, st) {
                Ok(basis) => {
                    let risk = (basis * pct_rust / rust_decimal::Decimal::ONE_HUNDRED).round_dp(2);
                    (Some(basis.round_dp(2).to_string()), Some(risk.to_string()))
                }
                Err(_) => (None, None),
            }
        }
        ("PERCENT", Some(eq), _) => {
            let risk = (eq * pct_rust / rust_decimal::Decimal::ONE_HUNDRED).round_dp(2);
            (Some(eq.round_dp(2).to_string()), Some(risk.to_string()))
        }
        _ => (None, None),
    };

    EffectiveRiskPreview {
        mode,
        risk_pct,
        step,
        snapshot_equity: snapshot_str,
        risk_basis,
        risk_amount_usdt,
    }
}
