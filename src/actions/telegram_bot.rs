use std::str::FromStr;

use laravel::db;
use laravel::numeric::Decimal as LaravelDecimal;
use laravel::str::Uuid;
use laravel::time::ToSpan;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::actions::execution;
use crate::actions::risk::{self, RiskActionError};
use crate::actions::{credentials, lifecycle, settings, signals, telegram as linking};
use crate::exchange::errors::sanitize_upstream_message;
use crate::exchange::registry::ConnectorRegistry;
use crate::models::{ExchangeAccount, Trade, TradeTarget, User, UserTelegramIdentity, UserTradingProfile};
use crate::services::crypto_vault::{CryptoVault, EncryptedCredentials, SecretString};
use crate::services::position_sizer::PositionSizerError;
use crate::services::redis_ns;
use crate::services::signal_parser;
use crate::services::telegram as tg;

#[derive(Debug, Clone, laravel::config::Section)]
struct TelegramRegistrationConfig {
    #[env("TELEGRAM_OPEN_REGISTRATION")]
    open_registration: Option<String>,
}

const MENU_STATUS: &str = "📊 Status & Saldo";
const MENU_POSITIONS: &str = "📈 Posisi Aktif";
const MENU_SETUP: &str = "🔑 Setup Exchange API";
const MENU_RISK: &str = "⚙️ Pengaturan Risiko";
const MENU_PAUSE: &str = "⏸ Pause / Resume";
const MENU_HELP: &str = "❓ Bantuan";

const STATE_TTL_SECS: i64 = 600;
const ONBOARDING_KEY_TTL_SECS: i64 = 180;
const PROVISION_COOLDOWN_SECS: u64 = 86_400;

const FLOW_API_KEY: &str = "api_key";
const FLOW_API_SECRET: &str = "api_secret";
const FLOW_RISK_STEP: &str = "risk_step_custom";

#[derive(Debug, Deserialize)]
struct UpdatePayload {
    #[serde(default)]
    message: Option<MessagePayload>,
    #[serde(default)]
    callback_query: Option<CallbackQueryPayload>,
}

#[derive(Debug, Deserialize)]
struct MessagePayload {
    #[serde(default)]
    message_id: i64,
    #[serde(default)]
    from: Option<FromPayload>,
    chat: ChatPayload,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    caption: Option<String>,
    #[serde(default)]
    forward_from_chat: Option<ForwardChatPayload>,
}

#[derive(Debug, Deserialize)]
struct ForwardChatPayload {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    username: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CallbackQueryPayload {
    id: String,
    #[serde(default)]
    from: Option<FromPayload>,
    #[serde(default)]
    message: Option<CallbackMessagePayload>,
    #[serde(default)]
    data: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CallbackMessagePayload {
    chat: ChatPayload,
}

#[derive(Debug, Deserialize)]
struct FromPayload {
    id: i64,
    #[serde(default)]
    is_bot: Option<bool>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    first_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ChatPayload {
    id: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct WizardState {
    flow: String,
    #[serde(default)]
    is_testnet: bool,
}

enum ProvisionOutcome {
    Existing(User),
    Rebound(User),
    Provisioned(User),
    InactiveIdentity,
    RateLimited,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredCredentials {
    api_key_masked: String,
    encrypted_api_key: String,
    encrypted_api_secret: String,
    encrypted_passphrase: Option<String>,
    api_key_iv: String,
    api_secret_iv: String,
    passphrase_iv: Option<String>,
    api_key_auth_tag: String,
    api_secret_auth_tag: String,
    passphrase_auth_tag: Option<String>,
    key_salt: String,
    encryption_version: i16,
}

impl From<&EncryptedCredentials> for StoredCredentials {
    fn from(value: &EncryptedCredentials) -> Self {
        Self {
            api_key_masked: value.api_key_masked.clone(),
            encrypted_api_key: value.encrypted_api_key.clone(),
            encrypted_api_secret: value.encrypted_api_secret.clone(),
            encrypted_passphrase: value.encrypted_passphrase.clone(),
            api_key_iv: value.api_key_iv.clone(),
            api_secret_iv: value.api_secret_iv.clone(),
            passphrase_iv: value.passphrase_iv.clone(),
            api_key_auth_tag: value.api_key_auth_tag.clone(),
            api_secret_auth_tag: value.api_secret_auth_tag.clone(),
            passphrase_auth_tag: value.passphrase_auth_tag.clone(),
            key_salt: value.key_salt.clone(),
            encryption_version: value.encryption_version,
        }
    }
}

impl From<StoredCredentials> for EncryptedCredentials {
    fn from(value: StoredCredentials) -> Self {
        Self {
            api_key_masked: value.api_key_masked,
            encrypted_api_key: value.encrypted_api_key,
            encrypted_api_secret: value.encrypted_api_secret,
            encrypted_passphrase: value.encrypted_passphrase,
            api_key_iv: value.api_key_iv,
            api_secret_iv: value.api_secret_iv,
            passphrase_iv: value.passphrase_iv,
            api_key_auth_tag: value.api_key_auth_tag,
            api_secret_auth_tag: value.api_secret_auth_tag,
            passphrase_auth_tag: value.passphrase_auth_tag,
            key_salt: value.key_salt,
            encryption_version: value.encryption_version,
        }
    }
}

#[derive(Debug, db::FromRow)]
struct TradeSummaryRow {
    id: Uuid,
    ticker: String,
    side: String,
    status: String,
    remaining_qty: LaravelDecimal,
    current_stop_loss: LaravelDecimal,
    executed_entry: Option<LaravelDecimal>,
    planned_entry: LaravelDecimal,
}

/// Entry point invoked by the queued `ProcessTelegramUpdate` job.
pub async fn handle_update(payload: Value) -> laravel::Result<()> {
    let update: UpdatePayload = serde_json::from_value(payload)?;

    if let Some(callback) = update.callback_query {
        return handle_callback(callback).await;
    }

    if let Some(message) = update.message {
        return handle_message(message).await;
    }

    Ok(())
}

async fn handle_message(message: MessagePayload) -> laravel::Result<()> {
    let Some(from) = message.from else {
        return Ok(());
    };
    if from.is_bot == Some(true) {
        return Ok(());
    }
    let Some(text) = message
        .text
        .as_deref()
        .or(message.caption.as_deref())
        .map(str::trim)
        .filter(|t| !t.is_empty())
    else {
        return Ok(());
    };
    let channel_source = extract_channel_source(message.forward_from_chat.as_ref());
    let chat_id = message.chat.id;

    let (command, argument) = match text.split_once(char::is_whitespace) {
        Some((cmd, rest)) => (cmd, Some(rest.trim())),
        None => (text, None),
    };

    if is_command(command, "/start") {
        return handle_start(&from, chat_id, argument).await;
    }

    if is_command(command, "/unlink") {
        match linking::unlink_by_telegram_user_id(from.id).await {
            Ok(true) => reply(chat_id, "✅ Akun Telegram Anda berhasil di-unlink.").await?,
            Ok(false) => reply(chat_id, "ℹ️ Akun Telegram ini belum terhubung.").await?,
            Err(err) => {
                tracing::warn!(telegram_user_id = from.id, error = %err, "Unlink failed");
                reply(chat_id, "❌ Gagal memproses unlink. Coba lagi nanti.").await?;
            }
        }
        return Ok(());
    }

    let Some((user, identity)) = resolve_user(from.id).await? else {
        if has_inactive_identity(from.id).await? {
            reply(
                chat_id,
                "⛔ Akun Telegram Anda sedang dinonaktifkan. Hubungi administrator atau periksa profil di dashboard web.",
            )
            .await?;
            return Ok(());
        }
        if is_open_registration_enabled() {
            reply_html(
                chat_id,
                "👋 Kirim <code>/start</code> untuk membuat akun CryptoRust otomatis, atau hubungkan dari dashboard web.",
            )
            .await?;
        } else {
            reply_html(
                chat_id,
                "🔒 Akun Telegram Anda belum terhubung. Daftar di dashboard web, lalu kirim <code>/start &lt;token&gt;</code> dari halaman Profile.",
            )
            .await?;
        }
        return Ok(());
    };
    let _ = identity;

    if let Some(state) = get_state(user.id).await? {
        return handle_wizard(&user, chat_id, message.message_id, text, state).await;
    }

    match text {
        MENU_STATUS => show_status(&user, chat_id).await,
        MENU_POSITIONS => show_positions(&user, chat_id).await,
        MENU_SETUP => begin_onboarding(&user, chat_id).await,
        MENU_RISK => show_risk_menu(&user, chat_id).await,
        MENU_PAUSE => toggle_pause(&user, chat_id).await,
        MENU_HELP => show_help(chat_id).await,
        _ => {
            if looks_like_signal(text) {
                handle_signal_message(&user, chat_id, text, channel_source).await
            } else {
                reply(chat_id, "Pilih menu di bawah ini atau ketik /start.").await?;
                send_main_menu(chat_id).await
            }
        }
    }
}

async fn handle_start(from: &FromPayload, chat_id: i64, argument: Option<&str>) -> laravel::Result<()> {
    if let Some(token) = argument.map(str::trim).filter(|t| !t.is_empty()) {
        match linking::consume_linking_token(token, from.id, chat_id, from.username.as_deref()).await {
            Ok(_) => {
                reply(chat_id, "✅ Akun Telegram berhasil dihubungkan!").await?;
                return send_main_menu(chat_id).await;
            }
            Err(err) => {
                tracing::warn!(telegram_user_id = from.id, error = %err, "Link token consumption failed");
                reply(
                    chat_id,
                    "❌ Token linking tidak valid atau kedaluwarsa. Buat token baru di halaman Profile.",
                )
                .await?;
                return Ok(());
            }
        }
    }

    if resolve_user(from.id).await?.is_none() {
        if has_inactive_identity(from.id).await? {
            reply(
                chat_id,
                "⛔ Akun Telegram Anda sedang dinonaktifkan. Hubungi administrator atau periksa profil di dashboard web.",
            )
            .await?;
            return Ok(());
        }

        if !is_open_registration_enabled() {
            reply_html(
                chat_id,
                "🔒 <b>Pendaftaran otomatis via Telegram dinonaktifkan.</b>\n\nSilakan daftar di dashboard web terlebih dahulu, lalu hubungkan akun Anda dengan <code>/start &lt;token&gt;</code> dari halaman Profile.",
            )
            .await?;
            return Ok(());
        }

        match provision_tenant(from, chat_id).await? {
            ProvisionOutcome::Provisioned(user) => {
                tracing::info!(
                    user_id = user.id,
                    telegram_user_id = from.id,
                    "Provisioned Telegram tenant"
                );
            }
            ProvisionOutcome::Rebound(user) => {
                tracing::info!(
                    user_id = user.id,
                    telegram_user_id = from.id,
                    "Rebound existing Telegram-provisioned tenant"
                );
            }
            ProvisionOutcome::Existing(_) => {}
            ProvisionOutcome::InactiveIdentity => {
                reply(
                    chat_id,
                    "⛔ Akun Telegram Anda sedang dinonaktifkan. Hubungi administrator atau periksa profil di dashboard web.",
                )
                .await?;
                return Ok(());
            }
            ProvisionOutcome::RateLimited => {
                reply(
                    chat_id,
                    "⏳ Batas pembuatan akun otomatis tercapai. Hubungkan akun Anda melalui dashboard web dengan /start <token>.",
                )
                .await?;
                return Ok(());
            }
        }
    }

    reply_html(
        chat_id,
        "🤖 <b>Selamat datang di CryptoRust!</b>\n\nGunakan menu di bawah untuk memantau status, mengatur risiko, dan mengelola posisi.",
    )
    .await?;
    send_main_menu(chat_id).await
}

fn parse_open_registration(app_env: &str, configured: Option<&str>) -> bool {
    if let Some(raw) = configured.map(str::trim).filter(|s| !s.is_empty()) {
        return matches!(raw.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on");
    }

    !app_env.trim().eq_ignore_ascii_case("production")
}

fn is_open_registration_enabled() -> bool {
    let config = laravel::config();
    let configured = config
        .section::<TelegramRegistrationConfig>()
        .open_registration
        .as_deref();
    parse_open_registration(config.app.env.as_str(), configured)
}

async fn provision_tenant(from: &FromPayload, chat_id: i64) -> laravel::Result<ProvisionOutcome> {
    let tg_user_id = from.id;
    let tg_id_str = tg_user_id.to_string();
    let username = from.username.clone();
    let display_name = from
        .username
        .clone()
        .filter(|name| !name.trim().is_empty())
        .or_else(|| from.first_name.clone().filter(|name| !name.trim().is_empty()))
        .unwrap_or_else(|| format!("Telegram {tg_user_id}"));

    db::transaction(async |tx| {
        db::query!(tx, "SELECT pg_advisory_xact_lock({tg_user_id})")
            .statement()
            .await?;

        if let Some(identity) = UserTelegramIdentity::query()
            .filter(UserTelegramIdentity::telegram_user_id.eq(tg_user_id))
            .first()
            .await?
        {
            if !identity.is_active {
                return Ok(ProvisionOutcome::InactiveIdentity);
            }
            return match User::find(identity.user_id).await? {
                Some(user) if user.is_active => Ok(ProvisionOutcome::Existing(user)),
                _ => Ok(ProvisionOutcome::InactiveIdentity),
            };
        }

        let previous_user_id: Option<i64> = db::query!(
            tx,
            "SELECT u.id
             FROM trade_events e
             JOIN users u ON u.id = e.user_id
             LEFT JOIN user_telegram_identities uti ON uti.user_id = u.id
             WHERE e.event_type = 'TELEGRAM_UNLINKED'
               AND (e.payload->>'telegram_user_id') = {tg_id_str}
               AND u.email IS NULL
               AND u.is_active = TRUE
               AND uti.user_id IS NULL
             ORDER BY e.created_at DESC
             LIMIT 1"
        )
        .scalar::<i64>()
        .await?;

        if let Some(prev_uid) = previous_user_id.and_then(|id| u64::try_from(id).ok())
            && let Some(existing_user) = User::find(prev_uid).await?
        {
            if UserTradingProfile::find(existing_user.id).await?.is_none() {
                UserTradingProfile::create().user_id(existing_user.id).await?;
            }
            UserTelegramIdentity::create()
                .user_id(existing_user.id)
                .telegram_user_id(tg_user_id)
                .telegram_chat_id(chat_id)
                .telegram_username(username.clone())
                .is_active(true)
                .await?;
            return Ok(ProvisionOutcome::Rebound(existing_user));
        }

        let cooldown_key = provision_cooldown_key(tg_user_id);
        let acquired: Option<String> = laravel::redis::default_connection()?
            .command("SET")
            .arg(&cooldown_key)
            .arg("1")
            .arg("NX")
            .arg("EX")
            .arg(PROVISION_COOLDOWN_SECS)
            .await?;

        if acquired.is_none() {
            return Ok(ProvisionOutcome::RateLimited);
        }

        let user = User::create()
            .name(display_name.clone())
            .email(None::<String>)
            .password(None::<laravel::hash::PasswordHash>)
            .is_active(true)
            .await?;

        UserTradingProfile::create().user_id(user.id).await?;

        UserTelegramIdentity::create()
            .user_id(user.id)
            .telegram_user_id(tg_user_id)
            .telegram_chat_id(chat_id)
            .telegram_username(username.clone())
            .is_active(true)
            .await?;

        Ok::<_, laravel::Error>(ProvisionOutcome::Provisioned(user))
    })
    .await
}

async fn handle_callback(callback: CallbackQueryPayload) -> laravel::Result<()> {
    let _ = tg::answer_callback_query(&callback.id, None).await;

    let Some(from) = callback.from else {
        return Ok(());
    };
    let Some(data) = callback.data.as_deref() else {
        return Ok(());
    };
    let Some(message) = callback.message else {
        return Ok(());
    };
    let chat_id = message.chat.id;

    let Some((user, _)) = resolve_user(from.id).await? else {
        reply(chat_id, "Kirim /start terlebih dahulu.").await?;
        return Ok(());
    };

    let mut parts = data.split(':');
    match (parts.next(), parts.next()) {
        (Some("trade"), Some("approve")) => {
            let Some(id) = parts.next().and_then(parse_uuid) else {
                return Ok(());
            };
            approve_trade(&user, id, chat_id).await
        }
        (Some("trade"), Some("reject")) => {
            let Some(id) = parts.next().and_then(parse_uuid) else {
                return Ok(());
            };
            reject_trade(&user, id, chat_id).await
        }
        (Some("trade"), Some("close")) => {
            let Some(id) = parts.next().and_then(parse_uuid) else {
                return Ok(());
            };
            let markup = tg::inline_keyboard(vec![vec![
                ("✅ Ya, tutup sekarang".to_owned(), format!("trade:confirm_close:{id}")),
                ("↩️ Batal".to_owned(), "nav:positions".to_owned()),
            ]]);
            tg::send_message_with_markup(
                chat_id,
                "⚠️ Tutup posisi ini secara market? Tindakan ini tidak bisa dibatalkan.",
                markup,
            )
            .await?;
            Ok(())
        }
        (Some("trade"), Some("confirm_close")) => {
            let Some(id) = parts.next().and_then(parse_uuid) else {
                return Ok(());
            };
            close_trade(&user, id, chat_id).await
        }
        (Some("risk"), Some("set")) => {
            let Some(pct) = parts.next().and_then(|p| Decimal::from_str(p).ok()) else {
                return Ok(());
            };
            set_risk(&user, pct, chat_id).await
        }
        (Some("risk"), Some("mode")) => {
            let Some(mode) = parts.next() else {
                return Ok(());
            };
            set_risk_mode(&user, mode, chat_id).await
        }
        (Some("risk"), Some("step")) => match parts.next() {
            Some("custom") => begin_custom_risk_step(&user, chat_id).await,
            Some(raw) => {
                let Some(step) = Decimal::from_str(raw).ok() else {
                    return Ok(());
                };
                set_risk_step(&user, step, chat_id).await
            }
            None => Ok(()),
        },
        (Some("risk"), Some("cancel")) => {
            clear_state(user.id).await?;
            show_risk_menu(&user, chat_id).await
        }
        (Some("risk"), Some("menu")) => show_risk_menu(&user, chat_id).await,
        (Some("nav"), Some("menu")) => send_main_menu(chat_id).await,
        (Some("nav"), Some("positions")) => show_positions(&user, chat_id).await,
        (Some("onboard"), Some("network")) => match parts.next() {
            Some("testnet") => begin_onboarding_with_network(&user, chat_id, true).await,
            Some("mainnet") => begin_onboarding_with_network(&user, chat_id, false).await,
            _ => Ok(()),
        },
        (Some("onboard"), Some("cancel")) => {
            clear_state(user.id).await?;
            let _ = laravel::redis::del(onboarding_key(user.id)).await;
            reply(chat_id, "Onboarding dibatalkan. API key tidak disimpan.").await?;
            send_main_menu(chat_id).await
        }
        _ => Ok(()),
    }
}

async fn approve_trade(user: &User, trade_id: Uuid, chat_id: i64) -> laravel::Result<()> {
    let registry = ConnectorRegistry::new();
    match execution::approve_and_execute_trade(user, trade_id, &registry).await {
        Ok(trade) => reply(chat_id, format!("✅ Trade {} dieksekusi.", short_id(trade.id))).await,
        Err(err) => {
            tracing::warn!(trade_id = %trade_id, error = %err, "Telegram approve failed");
            let summary = format_execution_error_for_user(&err);
            reply(chat_id, format!("❌ Gagal mengeksekusi trade: {summary}")).await
        }
    }
}

async fn reject_trade(user: &User, trade_id: Uuid, chat_id: i64) -> laravel::Result<()> {
    match execution::reject_trade(user, trade_id).await {
        Ok(_) => reply(chat_id, "🚫 Trade ditolak.").await,
        Err(err) => {
            tracing::warn!(trade_id = %trade_id, error = %err, "Telegram reject failed");
            let summary = format_execution_error_for_user(&err);
            reply(chat_id, format!("❌ Gagal menolak trade: {summary}")).await
        }
    }
}

async fn close_trade(user: &User, trade_id: Uuid, chat_id: i64) -> laravel::Result<()> {
    let registry = ConnectorRegistry::new();
    match lifecycle::emergency_close_trade(user, trade_id, &registry).await {
        Ok(_) => {
            reply(chat_id, "✅ Posisi ditutup.").await?;
            notify_trade_update(trade_id).await
        }
        Err(err) => {
            tracing::warn!(trade_id = %trade_id, error = %err, "Telegram close failed");
            let summary = format_lifecycle_error_for_user(&err);
            reply(chat_id, format!("❌ Gagal menutup posisi: {summary}")).await
        }
    }
}

fn profile_to_settings_input(profile: &UserTradingProfile) -> laravel::Result<settings::TradingSettingsInput> {
    let risk_pct = to_rust_decimal_or_zero(&profile.risk_per_trade_pct);
    Ok(settings::TradingSettingsInput {
        risk_per_trade_pct: to_db_decimal(risk_pct)?,
        risk_sizing_mode: profile.risk_sizing_mode.clone(),
        risk_balance_step: profile.risk_balance_step.clone(),
        daily_loss_limit_pct: profile.daily_loss_limit_pct.clone(),
        default_leverage: profile.default_leverage,
        max_concurrent_trades: profile.max_concurrent_trades,
        max_fomo_deviation_pct: profile.max_fomo_deviation_pct.clone(),
        default_tp_allocations: parse_allocations(&profile.default_tp_allocations),
        is_bot_paused: profile.is_bot_paused,
    })
}

async fn set_risk(user: &User, pct: Decimal, chat_id: i64) -> laravel::Result<()> {
    let profile = UserTradingProfile::find_or_fail(user.id).await?;
    let daily_limit = to_rust_decimal_or_zero(&profile.daily_loss_limit_pct);
    let min_risk = Decimal::new(10, 2);
    let max_risk = Decimal::from(10);

    if pct < min_risk || pct > max_risk {
        return reply(
            chat_id,
            format!(
                "❌ Risiko per trade ({}%) harus berada di antara 0.10% hingga 10.00%.",
                pct.normalize()
            ),
        )
        .await;
    }

    if pct >= daily_limit {
        return reply(
            chat_id,
            format!(
                "❌ Risiko per trade ({}%) harus lebih kecil dari limit kerugian harian ({}%). Naikkan Daily Loss Limit di dashboard web terlebih dahulu.",
                pct.normalize(),
                daily_limit.normalize()
            ),
        )
        .await;
    }

    let mut input = profile_to_settings_input(&profile)?;
    input.risk_per_trade_pct = to_db_decimal(pct)?;

    match settings::update_trading_profile(user, input).await {
        Ok(_) => {
            reply(
                chat_id,
                format!("✅ Risiko per trade diubah menjadi {}%.", pct.normalize()),
            )
            .await
        }
        Err(err) => {
            tracing::warn!(user_id = user.id, error = %err, "Telegram risk update failed");
            reply(chat_id, "❌ Gagal mengubah pengaturan risiko.").await
        }
    }
}

async fn set_risk_mode(user: &User, raw_mode: &str, chat_id: i64) -> laravel::Result<()> {
    let mode = raw_mode.trim().to_ascii_uppercase();
    if mode != "PERCENT" && mode != "STEP" {
        return Ok(());
    }

    let profile = UserTradingProfile::find_or_fail(user.id).await?;
    if mode == "STEP" && profile.risk_balance_step.is_none() {
        reply(
            chat_id,
            "ℹ️ Pilih preset kelipatan (50 / 100 / 250 / 500 / 1000) atau pilih Kelipatan custom terlebih dahulu.",
        )
        .await?;
        return show_risk_menu(user, chat_id).await;
    }

    let mut input = profile_to_settings_input(&profile)?;
    input.risk_sizing_mode = mode.clone();

    match settings::update_trading_profile(user, input).await {
        Ok(updated) => {
            let msg = if mode == "STEP" {
                let step = updated
                    .risk_balance_step
                    .as_ref()
                    .map(|s| to_rust_decimal_or_zero(s).normalize().to_string())
                    .unwrap_or_else(|| "-".to_owned());
                format!("✅ Metode risk diubah ke Kelipatan (${step} · snapshot 00:00 UTC).")
            } else {
                "✅ Metode risk diubah ke Persentase (saldo live).".to_owned()
            };
            reply(chat_id, msg).await
        }
        Err(err) => {
            tracing::warn!(user_id = user.id, error = %err, "Telegram risk mode update failed");
            reply(chat_id, "❌ Gagal mengubah metode risk.").await
        }
    }
}

async fn set_risk_step(user: &User, step: Decimal, chat_id: i64) -> laravel::Result<()> {
    let profile = UserTradingProfile::find_or_fail(user.id).await?;
    let mut input = profile_to_settings_input(&profile)?;
    input.risk_sizing_mode = "STEP".to_owned();
    input.risk_balance_step = Some(to_db_decimal(step)?);

    match settings::update_trading_profile(user, input).await {
        Ok(updated) => {
            let pct = to_rust_decimal_or_zero(&updated.risk_per_trade_pct).normalize();
            reply(
                chat_id,
                format!(
                    "✅ Metode risk diubah ke Kelipatan ${} ({}% per trade, snapshot 00:00 UTC).",
                    step.normalize(),
                    pct
                ),
            )
            .await
        }
        Err(err) => {
            tracing::warn!(user_id = user.id, error = %err, "Telegram risk step update failed");
            reply(
                chat_id,
                "❌ Gagal menyimpan kelipatan risiko. Pastikan nilainya antara 1 dan 1,000,000 USDT.",
            )
            .await
        }
    }
}

async fn begin_custom_risk_step(user: &User, chat_id: i64) -> laravel::Result<()> {
    set_state(user.id, FLOW_RISK_STEP).await?;
    let markup = tg::inline_keyboard(vec![vec![("❌ Batal".to_owned(), "risk:cancel".to_owned())]]);
    tg::send_message_with_markup(
        chat_id,
        "✏️ <b>Kelipatan Saldo Custom</b>\n\nKirim angka kelipatan dalam USDT (1 sampai 1000000), contoh: <code>100</code> atau <code>250</code>.",
        markup,
    )
    .await?;
    Ok(())
}

async fn toggle_pause(user: &User, chat_id: i64) -> laravel::Result<()> {
    let profile = UserTradingProfile::find_or_fail(user.id).await?;
    let next = !profile.is_bot_paused;

    let mut input = profile_to_settings_input(&profile)?;
    input.is_bot_paused = next;
    let _ = settings::update_trading_profile(user, input).await;

    let text = if next {
        "⏸ Bot dijeda. Sinyal baru tidak akan dieksekusi."
    } else {
        "▶️ Bot aktif kembali."
    };
    reply(chat_id, text).await?;
    send_main_menu(chat_id).await
}

async fn show_status(user: &User, chat_id: i64) -> laravel::Result<()> {
    let profile = UserTradingProfile::find(user.id).await?;
    let user_id = i64::try_from(user.id).unwrap_or(0);
    let open_trades: i64 = db::query!(
        "SELECT COUNT(*)::bigint FROM trades
         WHERE user_id = {user_id} AND status IN ('OPEN', 'PARTIALLY_CLOSED', 'WAITING_ENTRY', 'PENDING_APPROVAL')"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);

    let escaped_name = tg::escape_html(&user.name);
    let text = match profile {
        Some(profile) => {
            let risk_display = if profile.risk_sizing_mode == "STEP"
                && let Some(ref step) = profile.risk_balance_step
            {
                format!(
                    "{}% (kelipatan ${})",
                    profile.risk_per_trade_pct,
                    to_rust_decimal_or_zero(step).normalize()
                )
            } else {
                format!("{}%", profile.risk_per_trade_pct)
            };
            format!(
                "📊 <b>Status Akun</b>\n\nNama: {}\nStatus bot: {}\nRisiko/trade: {}\nLimit harian: {}%\nLeverage: {}\nTrade aktif: {}\n\n<i>Untuk saldo real-time buka dashboard web.</i>",
                escaped_name,
                if profile.is_bot_paused {
                    "⏸ Paused"
                } else {
                    "▶️ Aktif"
                },
                risk_display,
                profile.daily_loss_limit_pct,
                profile.default_leverage,
                open_trades,
            )
        }
        None => format!(
            "📊 <b>Status Akun</b>\n\nNama: {}\nTrade aktif: {}",
            escaped_name, open_trades
        ),
    };

    reply_html(chat_id, text).await
}

async fn show_positions(user: &User, chat_id: i64) -> laravel::Result<()> {
    let user_id = i64::try_from(user.id).unwrap_or(0);
    let rows = db::query!(
        "SELECT t.id, i.ticker, t.side, t.status, t.remaining_qty, t.current_stop_loss,
                t.executed_entry, t.planned_entry
         FROM trades t
         JOIN instruments i ON i.id = t.instrument_id
         WHERE t.user_id = {user_id}
           AND t.status IN ('OPEN', 'PARTIALLY_CLOSED', 'WAITING_ENTRY', 'PENDING_APPROVAL')
         ORDER BY t.created_at DESC
         LIMIT 10"
    )
    .select_as::<TradeSummaryRow>()
    .await?;

    if rows.is_empty() {
        reply(chat_id, "📭 Tidak ada posisi aktif.").await?;
        return Ok(());
    }

    let mut lines = vec!["📈 <b>Posisi Aktif</b>".to_owned()];
    let mut buttons = Vec::new();
    for row in &rows {
        let entry = row
            .executed_entry
            .as_ref()
            .map(to_rust_decimal_or_zero)
            .unwrap_or_else(|| to_rust_decimal_or_zero(&row.planned_entry));
        let status = human_status(&row.status);
        lines.push(format!(
            "• <b>{}</b> {} — {}\n   Entry {} | SL {} | Sisa {}",
            tg::escape_html(&row.ticker),
            tg::escape_html(&row.side),
            tg::escape_html(status),
            entry.normalize(),
            to_rust_decimal_or_zero(&row.current_stop_loss).normalize(),
            to_rust_decimal_or_zero(&row.remaining_qty).normalize(),
        ));

        if matches!(row.status.as_str(), "OPEN" | "PARTIALLY_CLOSED") {
            buttons.push(vec![(
                format!("Tutup {}", row.ticker),
                format!("trade:close:{}", row.id),
            )]);
        }
    }

    let markup = tg::inline_keyboard(buttons);
    tg::send_message_with_markup(chat_id, &lines.join("\n"), markup).await?;
    Ok(())
}

async fn show_risk_menu(user: &User, chat_id: i64) -> laravel::Result<()> {
    let profile = UserTradingProfile::find(user.id).await?;
    let risk_statuses = risk::get_risk_status_for_user(user.id, None).await.unwrap_or_default();
    let zero = LaravelDecimal::from(0);
    let default_snapshot = risk_statuses
        .first()
        .map(|s| &s.starting_equity)
        .filter(|eq| **eq > zero);

    let summary = match profile.as_ref() {
        Some(p) => {
            let preview = risk::effective_risk_preview(p, default_snapshot);
            let mode_label = if preview.mode == "STEP" {
                "Kelipatan (snapshot 00:00 UTC)"
            } else {
                "Persentase (saldo live)"
            };
            let step_line = preview
                .step
                .as_deref()
                .map(|s| format!("\nKelipatan: ${s}"))
                .unwrap_or_default();
            let effective_line = match (
                preview.snapshot_equity.as_deref(),
                preview.risk_basis.as_deref(),
                preview.risk_amount_usdt.as_deref(),
            ) {
                (Some(snap), Some(basis), Some(amt)) => {
                    format!("\nSnapshot hari ini: ${snap} | Basis: ${basis} | Risk efektif: ${amt}")
                }
                _ if preview.mode == "STEP" => {
                    "\nSnapshot hari ini belum tersedia (dibuat saat 00:00 UTC atau eksekusi pertama).".to_owned()
                }
                _ => String::new(),
            };
            format!(
                "Risiko saat ini: {}%\nMetode: {}{}{}",
                preview.risk_pct, mode_label, step_line, effective_line
            )
        }
        None => "Risiko saat ini: -%".to_owned(),
    };

    let daily_loss_limit = profile
        .as_ref()
        .map(|p| to_rust_decimal_or_zero(&p.daily_loss_limit_pct))
        .unwrap_or_else(|| Decimal::from(5));

    let mut rows = Vec::new();
    let preset_buttons = risk_preset_buttons(daily_loss_limit);
    if !preset_buttons.is_empty() {
        rows.push(preset_buttons);
    }
    rows.push(vec![
        ("📊 Mode: Persentase".to_owned(), "risk:mode:PERCENT".to_owned()),
        ("🪜 Mode: Kelipatan".to_owned(), "risk:mode:STEP".to_owned()),
    ]);
    rows.push(vec![
        ("50".to_owned(), "risk:step:50".to_owned()),
        ("100".to_owned(), "risk:step:100".to_owned()),
        ("250".to_owned(), "risk:step:250".to_owned()),
        ("500".to_owned(), "risk:step:500".to_owned()),
        ("1000".to_owned(), "risk:step:1000".to_owned()),
    ]);
    rows.push(vec![
        ("✏️ Kelipatan custom".to_owned(), "risk:step:custom".to_owned()),
        ("↩️ Menu".to_owned(), "nav:menu".to_owned()),
    ]);

    let markup = tg::inline_keyboard(rows);

    tg::send_message_with_markup(
        chat_id,
        format!("⚙️ <b>Pengaturan Risiko</b>\n\n{summary}\n\nPilih persentase, metode, atau kelipatan:"),
        markup,
    )
    .await?;
    Ok(())
}

fn risk_preset_buttons(daily_loss_limit_pct: Decimal) -> Vec<(String, String)> {
    [1, 2, 3, 5]
        .into_iter()
        .filter(|&pct| Decimal::from(pct) < daily_loss_limit_pct)
        .map(|pct| (format!("{pct}%"), format!("risk:set:{pct}")))
        .collect()
}

async fn show_help(chat_id: i64) -> laravel::Result<()> {
    reply_html(
        chat_id,
        "❓ <b>Bantuan</b>\n\n• Status &amp; Saldo — ringkasan akun\n• Posisi Aktif — daftar trade dan tombol tutup\n• Setup Exchange API — hubungkan API key Binance\n• Pengaturan Risiko — ubah risiko per trade\n• Pause / Resume — hentikan atau lanjutkan eksekusi\n• Kirim / forward sinyal trading langsung ke chat ini untuk parsing &amp; approval otomatis\n\n<code>/start</code> untuk menu utama, <code>/unlink</code> untuk memutus akun.",
    )
    .await
}

async fn begin_onboarding(user: &User, chat_id: i64) -> laravel::Result<()> {
    begin_onboarding_with_network(user, chat_id, false).await
}

async fn begin_onboarding_with_network(user: &User, chat_id: i64, is_testnet: bool) -> laravel::Result<()> {
    set_wizard_state(user.id, FLOW_API_KEY, is_testnet).await?;
    let (network_label, toggle_label, toggle_cb) = if is_testnet {
        (
            "Binance Futures Testnet",
            "🌐 Switch ke Mainnet",
            "onboard:network:mainnet",
        )
    } else {
        (
            "Binance Futures Mainnet",
            "🧪 Switch ke Testnet",
            "onboard:network:testnet",
        )
    };
    let markup = tg::inline_keyboard(vec![
        vec![(toggle_label.to_owned(), toggle_cb.to_owned())],
        vec![("❌ Batal".to_owned(), "onboard:cancel".to_owned())],
    ]);
    tg::send_message_with_markup(
        chat_id,
        format!(
            "🔑 <b>Setup Exchange API</b>\nMode: <b>{network_label}</b>\n\nKirim <b>API Key</b> Binance sekarang. Pesan Anda akan langsung dihapus.\n\n⚠️ Gunakan API key tanpa izin withdraw. Untuk keamanan tertinggi, Anda juga dapat melakukan onboarding via Web Dashboard (HTTPS)."
        ),
        markup,
    )
    .await?;
    Ok(())
}

async fn handle_wizard(
    user: &User,
    chat_id: i64,
    message_id: i64,
    text: &str,
    state: WizardState,
) -> laravel::Result<()> {
    match state.flow.as_str() {
        FLOW_API_KEY => {
            let purge_ms = match tg::delete_message(chat_id, message_id).await {
                Ok(ms) => ms,
                Err(reason) => {
                    tracing::error!(
                        user_id = user.id,
                        reason = %reason,
                        "Telegram API key message purge failed; aborting onboarding"
                    );
                    clear_state(user.id).await?;
                    let _ = laravel::redis::del(onboarding_key(user.id)).await;
                    reply_html(
                        chat_id,
                        "⚠️ <b>Peringatan Keamanan:</b> Bot gagal menghapus pesan API Key Anda secara otomatis.\n\nOnboarding dibatalkan demi keamanan. Segera:\n1. Hapus pesan API Key di chat ini secara manual.\n2. Rotasi atau hapus API Key tersebut di Binance.\n3. Lakukan onboarding API Key melalui <b>Web Dashboard (HTTPS)</b>.",
                    )
                    .await?;
                    return Ok(());
                }
            };
            tracing::info!(user_id = user.id, purge_ms, "Telegram API key message purge");

            let api_key = SecretString::new(text.trim().to_owned());
            let empty = SecretString::new(String::new());
            let encrypted = match CryptoVault::encrypt_credentials_async(user.id, api_key, empty, None).await {
                Ok(encrypted) => encrypted,
                Err(err) => {
                    tracing::warn!(error = %err, "Failed encrypting Telegram onboarding key");
                    clear_state(user.id).await?;
                    reply(chat_id, "❌ Gagal memproses API key. Coba lagi dari dashboard web.").await?;
                    return Ok(());
                }
            };

            let stored = StoredCredentials::from(&encrypted);
            let json = serde_json::to_string(&stored)?;
            laravel::redis::set_ex(onboarding_key(user.id), json, ONBOARDING_KEY_TTL_SECS.seconds()).await?;
            set_wizard_state(user.id, FLOW_API_SECRET, state.is_testnet).await?;

            let mode_label = if state.is_testnet { "Testnet" } else { "Mainnet" };
            reply_html(
                chat_id,
                format!(
                    "🔒 API Key ({mode_label}) diterima dan dihapus. Sekarang kirim <b>API Secret</b>. Pesan Anda juga akan langsung dihapus."
                ),
            )
            .await
        }
        FLOW_API_SECRET => {
            let purge_ms = match tg::delete_message(chat_id, message_id).await {
                Ok(ms) => ms,
                Err(reason) => {
                    tracing::error!(
                        user_id = user.id,
                        reason = %reason,
                        "Telegram API secret message purge failed; aborting onboarding"
                    );
                    clear_state(user.id).await?;
                    let _ = laravel::redis::del(onboarding_key(user.id)).await;
                    reply_html(
                        chat_id,
                        "⚠️ <b>Peringatan Keamanan:</b> Bot gagal menghapus pesan API Secret Anda secara otomatis.\n\nOnboarding dibatalkan dan kredensial tidak disimpan. Segera:\n1. Hapus pesan API Secret di chat ini secara manual.\n2. Rotasi atau hapus API Key &amp; Secret tersebut di Binance.\n3. Lakukan onboarding kredensial melalui <b>Web Dashboard (HTTPS)</b>.",
                    )
                    .await?;
                    return Ok(());
                }
            };
            tracing::info!(user_id = user.id, purge_ms, "Telegram API secret message purge");

            let stored_json = match laravel::redis::get(onboarding_key(user.id)).await? {
                Some(value) => value,
                None => {
                    clear_state(user.id).await?;
                    reply(
                        chat_id,
                        "⌛ Sesi onboarding kedaluwarsa. Mulai lagi dari menu Setup Exchange API.",
                    )
                    .await?;
                    return Ok(());
                }
            };
            let stored: StoredCredentials = serde_json::from_str(&stored_json)?;
            let encrypted = EncryptedCredentials::from(stored);

            let decrypted = match CryptoVault::decrypt_credentials_async(user.id, encrypted).await {
                Ok(credentials) => credentials,
                Err(err) => {
                    tracing::warn!(error = %err, "Failed decrypting Telegram onboarding key");
                    clear_state(user.id).await?;
                    reply(chat_id, "❌ Gagal memproses kredensial. Mulai ulang onboarding.").await?;
                    return Ok(());
                }
            };

            let has_active_credential = ExchangeAccount::query()
                .filter(ExchangeAccount::user_id.eq(user.id) & ExchangeAccount::is_active.eq(true))
                .count()
                .await?
                > 0;
            let label = if state.is_testnet {
                "Telegram (Binance Testnet)".to_owned()
            } else {
                "Telegram (Binance Mainnet)".to_owned()
            };

            let input = credentials::CreateCredentialInput {
                exchange_code: "BINANCE_FUTURES".to_owned(),
                label,
                is_testnet: state.is_testnet,
                is_default: !has_active_credential,
                api_key: decrypted.api_key,
                api_secret: SecretString::new(text.trim().to_owned()),
                passphrase: None,
            };

            let result = credentials::create_credential(user, input).await;
            clear_state(user.id).await?;
            let _ = laravel::redis::del(onboarding_key(user.id)).await;

            match result {
                Ok(account) => {
                    reply_html(
                        chat_id,
                        format!(
                            "✅ API key terverifikasi dan akun <b>{}</b> ditambahkan.",
                            tg::escape_html(&account.label)
                        ),
                    )
                    .await?;
                    send_main_menu(chat_id).await
                }
                Err(err) => {
                    tracing::warn!(user_id = user.id, error = %err, "Telegram onboarding verification failed");
                    let summary = format_credential_error_for_user(&err);
                    reply(chat_id, format!("❌ Verifikasi gagal: {summary}")).await
                }
            }
        }
        FLOW_RISK_STEP => {
            let cleaned = text.trim().trim_start_matches('$').replace(',', "");
            let Ok(step) = Decimal::from_str(&cleaned) else {
                reply(
                    chat_id,
                    "❌ Format angka tidak valid. Kirim angka antara 1 dan 1000000 (contoh: 100).",
                )
                .await?;
                return Ok(());
            };
            if step < Decimal::from(1) || step > Decimal::from(1_000_000) {
                reply(chat_id, "❌ Nilai kelipatan harus antara 1 sampai 1000000 USDT.").await?;
                return Ok(());
            }
            clear_state(user.id).await?;
            set_risk_step(user, step, chat_id).await
        }
        _ => {
            clear_state(user.id).await?;
            reply(chat_id, "Sesi tidak dikenal. Kirim /start.").await
        }
    }
}

async fn handle_signal_message(
    user: &User,
    chat_id: i64,
    raw_message: &str,
    channel_source: String,
) -> laravel::Result<()> {
    let registry = ConnectorRegistry::new();
    let input = signals::ParseSignalInput {
        raw_message: raw_message.to_owned(),
        exchange_account_id: None,
        channel_source: Some(channel_source),
        create_trade: Some(true),
    };

    match signals::parse_and_persist_signal(user, input, &registry).await {
        Ok(Ok(dto)) => {
            if dto.trade_id.is_none() {
                let symbol = dto.symbol.as_deref().unwrap_or(&dto.raw_symbol);
                reply(
                    chat_id,
                    format!(
                        "✅ Sinyal {symbol} {} valid & tersimpan (Entry: {}, SL: {}, {}x), tetapi belum ada Exchange API aktif sehingga trade belum dibuat.\n\nGunakan menu 🔑 Setup Exchange API terlebih dahulu.",
                        dto.side, dto.entry_target, dto.stop_loss, dto.leverage
                    ),
                )
                .await?;
            }
            Ok(())
        }
        Ok(Err(failure)) => {
            reply(
                chat_id,
                format!("❌ Sinyal ditolak ({}): {}", failure.code, failure.message),
            )
            .await
        }
        Err(err) => {
            tracing::warn!(user_id = user.id, error = %err, "Telegram signal processing failed");
            reply(chat_id, "❌ Gagal memproses sinyal. Coba lagi nanti.").await
        }
    }
}

pub async fn notify_trade_pending(trade_id: Uuid) -> laravel::Result<()> {
    let Some(trade) = Trade::find(trade_id).await? else {
        return Ok(());
    };
    let Some(identity) = identity_for_user(trade.user_id).await? else {
        return Ok(());
    };
    let symbol = trade_symbol(&trade).await?;
    let entry = to_rust_decimal_or_zero(&trade.planned_entry);
    let sl = to_rust_decimal_or_zero(&trade.stop_loss);
    let targets = TradeTarget::query()
        .filter(TradeTarget::trade_id.eq(trade.id))
        .order_by(TradeTarget::target_index.asc())
        .get()
        .await?;
    let tp_lines: String = targets
        .iter()
        .map(|target| {
            format!(
                "\nTP{}: {}",
                target.target_index,
                to_rust_decimal_or_zero(&target.target_price).normalize()
            )
        })
        .collect();

    let markup = tg::inline_keyboard(vec![vec![
        ("✅ Approve".to_owned(), format!("trade:approve:{trade_id}")),
        ("❌ Reject".to_owned(), format!("trade:reject:{trade_id}")),
    ]]);

    tg::send_message_with_markup(
        identity.telegram_chat_id,
        format!(
            "🔔 <b>Sinyal Baru</b>\n\n<b>{}</b> {}\nEntry: {entry}\nStop loss: {sl}{tp_lines}\nLeverage: {}x\n\nSetujui untuk mengeksekusi.",
            tg::escape_html(&symbol),
            tg::escape_html(&trade.side),
            trade.leverage
        ),
        markup,
    )
    .await?;
    Ok(())
}

pub async fn notify_trade_update(trade_id: Uuid) -> laravel::Result<()> {
    let Some(trade) = Trade::find(trade_id).await? else {
        return Ok(());
    };
    let Some(identity) = identity_for_user(trade.user_id).await? else {
        return Ok(());
    };
    let symbol = trade_symbol(&trade).await?;

    tg::send_message(
        identity.telegram_chat_id,
        &format!(
            "ℹ️ {symbol} {}\nStatus: {}\nEntry: {}\nSisa qty: {}",
            trade.side,
            human_status(&trade.status),
            trade
                .executed_entry
                .as_ref()
                .map(to_rust_decimal_or_zero)
                .unwrap_or_else(|| to_rust_decimal_or_zero(&trade.planned_entry)),
            to_rust_decimal_or_zero(&trade.remaining_qty),
        ),
    )
    .await
}

async fn trade_symbol(trade: &Trade) -> laravel::Result<String> {
    match crate::models::Instrument::find(trade.instrument_id).await? {
        Some(instrument) => Ok(instrument.ticker),
        None => Ok("UNKNOWN".to_owned()),
    }
}

async fn resolve_user(telegram_user_id: i64) -> laravel::Result<Option<(User, UserTelegramIdentity)>> {
    let Some(identity) = UserTelegramIdentity::query()
        .filter(UserTelegramIdentity::telegram_user_id.eq(telegram_user_id) & UserTelegramIdentity::is_active.eq(true))
        .first()
        .await?
    else {
        return Ok(None);
    };

    let Some(user) = User::find(identity.user_id).await? else {
        return Ok(None);
    };
    if !user.is_active {
        return Ok(None);
    }

    Ok(Some((user, identity)))
}

async fn has_inactive_identity(telegram_user_id: i64) -> laravel::Result<bool> {
    Ok(UserTelegramIdentity::query()
        .filter(UserTelegramIdentity::telegram_user_id.eq(telegram_user_id) & UserTelegramIdentity::is_active.eq(false))
        .first()
        .await?
        .is_some())
}

async fn identity_for_user(user_id: u64) -> laravel::Result<Option<UserTelegramIdentity>> {
    let identity = UserTelegramIdentity::find(user_id).await?;
    Ok(identity.filter(|item| item.is_active))
}

async fn reply(chat_id: i64, text: impl Into<String>) -> laravel::Result<()> {
    tg::send_message(chat_id, &text.into()).await
}

async fn reply_html(chat_id: i64, text: impl Into<String>) -> laravel::Result<()> {
    tg::send_html_message(chat_id, &text.into()).await
}

async fn send_main_menu(chat_id: i64) -> laravel::Result<()> {
    tg::send_message_with_markup(
        chat_id,
        "🏠 <b>Menu Utama</b>\nPilih salah satu:",
        tg::reply_keyboard(vec![
            vec![MENU_STATUS, MENU_POSITIONS],
            vec![MENU_SETUP, MENU_RISK],
            vec![MENU_PAUSE, MENU_HELP],
        ]),
    )
    .await?;
    Ok(())
}

async fn get_state(user_id: u64) -> laravel::Result<Option<WizardState>> {
    let Some(raw) = laravel::redis::get(state_key(user_id)).await? else {
        return Ok(None);
    };
    Ok(serde_json::from_str(&raw).ok())
}

async fn set_state(user_id: u64, flow: &str) -> laravel::Result<()> {
    set_wizard_state(user_id, flow, false).await
}

async fn set_wizard_state(user_id: u64, flow: &str, is_testnet: bool) -> laravel::Result<()> {
    let state = WizardState {
        flow: flow.to_owned(),
        is_testnet,
    };
    laravel::redis::set_ex(
        state_key(user_id),
        serde_json::to_string(&state)?,
        STATE_TTL_SECS.seconds(),
    )
    .await
}

async fn clear_state(user_id: u64) -> laravel::Result<()> {
    let _ = laravel::redis::del(state_key(user_id)).await;
    Ok(())
}

fn state_key(user_id: u64) -> String {
    redis_ns::key(&format!("tg:state:{user_id}"))
}

fn onboarding_key(user_id: u64) -> String {
    redis_ns::key(&format!("onboarding:key:{user_id}"))
}

fn provision_cooldown_key(telegram_user_id: i64) -> String {
    redis_ns::key(&format!("tg:provision:cooldown:{telegram_user_id}"))
}

fn extract_channel_source(forward_from_chat: Option<&ForwardChatPayload>) -> String {
    forward_from_chat
        .and_then(|chat| {
            chat.username
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| chat.title.as_deref().map(str::trim).filter(|s| !s.is_empty()))
        })
        .map(|name| format!("telegram:{name}"))
        .unwrap_or_else(|| "telegram".to_owned())
}

fn contains_word(haystack: &str, needle: &str) -> bool {
    let mut start = 0;
    while let Some(offset) = haystack[start..].find(needle) {
        let idx = start + offset;
        let before_ok = haystack[..idx]
            .chars()
            .next_back()
            .is_none_or(|ch| !ch.is_ascii_alphanumeric());
        let after_idx = idx + needle.len();
        let after_ok = haystack[after_idx..]
            .chars()
            .next()
            .is_none_or(|ch| !ch.is_ascii_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        start = idx + needle.len();
    }
    false
}

fn has_digit_x(text: &str) -> bool {
    let bytes = text.as_bytes();
    for (idx, &byte) in bytes.iter().enumerate() {
        if byte == b'x' && idx > 0 && bytes[idx - 1].is_ascii_digit() {
            let after_ok = bytes.get(idx + 1).is_none_or(|b| !b.is_ascii_alphanumeric());
            if after_ok {
                return true;
            }
        }
    }
    false
}

fn looks_like_signal(text: &str) -> bool {
    if text.starts_with('/') {
        return false;
    }
    if signal_parser::parse_signal_fields(text).is_ok() {
        return true;
    }

    let cleaned = signal_parser::clean_signal_text(text).to_ascii_lowercase();
    let has_entry = cleaned.contains("entry") || cleaned.contains("ep:");
    let has_sl = contains_word(&cleaned, "sl")
        || cleaned.contains("stop loss")
        || cleaned.contains("stop-loss")
        || cleaned.contains("invalidation");
    let has_tp = cleaned.contains("tp1")
        || cleaned.contains("tp2")
        || cleaned.contains("tp:")
        || cleaned.contains("target")
        || cleaned.contains("take profit");
    let has_symbol = cleaned.contains("symbol:") || cleaned.contains("pair:") || cleaned.contains("usdt");
    let has_leverage = cleaned.contains("leverage") || has_digit_x(&cleaned);
    let has_side = contains_word(&cleaned, "long") || contains_word(&cleaned, "short");

    let count = [has_entry, has_sl, has_tp, has_symbol, has_leverage, has_side]
        .into_iter()
        .filter(|matched| *matched)
        .count();

    count >= 2 && (has_entry || has_sl || has_tp)
}

fn is_command(command: &str, name: &str) -> bool {
    command
        .strip_prefix(name)
        .is_some_and(|rest| rest.is_empty() || (rest.starts_with('@') && rest.len() > 1))
}

fn parse_uuid(raw: &str) -> Option<Uuid> {
    Uuid::parse_str(raw.trim()).ok()
}

fn short_id(id: Uuid) -> String {
    id.to_string().chars().take(8).collect()
}

fn human_status(status: &str) -> &str {
    match status {
        "PENDING_APPROVAL" => "menunggu approval",
        "WAITING_ENTRY" => "menunggu entry",
        "OPEN" => "terbuka",
        "PARTIALLY_CLOSED" => "sebagian ditutup",
        "CLOSED" => "selesai",
        "SL_HIT" => "stop loss",
        "EXPIRED" => "kedaluwarsa",
        "FAILED" => "gagal",
        "REJECTED" => "ditolak",
        other => other,
    }
}

fn format_execution_error_for_user(err: &execution::ExecutionError) -> String {
    match err {
        execution::ExecutionError::Laravel(_) | execution::ExecutionError::Risk(RiskActionError::Laravel(_)) => {
            "Terjadi kesalahan internal. Silakan coba lagi.".to_owned()
        }
        execution::ExecutionError::Vault(_) => "Gagal mendekripsi kredensial exchange.".to_owned(),
        execution::ExecutionError::Exchange(ex)
        | execution::ExecutionError::PositionSizer(PositionSizerError::Exchange(ex)) => ex.user_summary(),
        execution::ExecutionError::BracketDeploymentFailed(msg) => {
            format!("Bracket order gagal: {}", sanitize_upstream_message(msg))
        }
        other => sanitize_upstream_message(&other.to_string()),
    }
}

fn format_lifecycle_error_for_user(err: &lifecycle::LifecycleError) -> String {
    match err {
        lifecycle::LifecycleError::Laravel(_) | lifecycle::LifecycleError::Risk(RiskActionError::Laravel(_)) => {
            "Terjadi kesalahan internal. Silakan coba lagi.".to_owned()
        }
        lifecycle::LifecycleError::Execution(exec_err) => format_execution_error_for_user(exec_err),
        lifecycle::LifecycleError::Exchange(ex) => ex.user_summary(),
        lifecycle::LifecycleError::BracketDeploymentFailed(msg) => {
            format!("Bracket order gagal: {}", sanitize_upstream_message(msg))
        }
        other => sanitize_upstream_message(&other.to_string()),
    }
}

fn format_credential_error_for_user(err: &credentials::CredentialActionError) -> String {
    match err {
        credentials::CredentialActionError::Internal(_) | credentials::CredentialActionError::Vault(_) => {
            "Terjadi kesalahan internal. Silakan coba lagi.".to_owned()
        }
        credentials::CredentialActionError::UpstreamError(msg) => {
            format!("Verifikasi exchange gagal: {}", sanitize_upstream_message(msg))
        }
        other => sanitize_upstream_message(&other.to_string()),
    }
}

fn to_db_decimal(value: Decimal) -> laravel::Result<LaravelDecimal> {
    execution::to_laravel_decimal(value).map_err(|err| laravel::Error::msg(err.to_string()))
}

fn to_rust_decimal_or_zero(value: &LaravelDecimal) -> Decimal {
    Decimal::from_str(&value.to_string()).unwrap_or(Decimal::ZERO)
}

fn parse_allocations(raw: &Value) -> Vec<LaravelDecimal> {
    raw.as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| match item {
                    Value::String(value) => value.parse::<LaravelDecimal>().ok(),
                    Value::Number(value) => value.to_string().parse::<LaravelDecimal>().ok(),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_registration_defaults_false_in_production_and_true_elsewhere() {
        assert!(!parse_open_registration("production", None));
        assert!(!parse_open_registration("PRODUCTION", Some("")));
        assert!(parse_open_registration("production", Some("true")));
        assert!(!parse_open_registration("local", Some("false")));
        assert!(parse_open_registration("local", None));
        assert!(parse_open_registration("testing", None));
        assert!(!parse_open_registration("testing", Some("invalid-value")));
    }

    #[test]
    fn risk_preset_buttons_only_include_values_strictly_below_daily_loss_limit() {
        let default_limit = risk_preset_buttons(Decimal::from(5));
        let labels: Vec<&str> = default_limit.iter().map(|(label, _)| label.as_str()).collect();
        assert_eq!(labels, vec!["1%", "2%", "3%"]);

        let tight_limit = risk_preset_buttons(Decimal::from(2));
        let tight_labels: Vec<&str> = tight_limit.iter().map(|(label, _)| label.as_str()).collect();
        assert_eq!(tight_labels, vec!["1%"]);

        let high_limit = risk_preset_buttons(Decimal::from(10));
        let high_labels: Vec<&str> = high_limit.iter().map(|(label, _)| label.as_str()).collect();
        assert_eq!(high_labels, vec!["1%", "2%", "3%", "5%"]);
    }

    #[test]
    fn command_matching_accepts_bot_suffix() {
        assert!(is_command("/start@CryptoRustBot", "/start"));
        assert!(is_command("/start", "/start"));
        assert!(!is_command("/startle", "/start"));
    }

    #[test]
    fn stored_credentials_round_trip() {
        let encrypted = EncryptedCredentials {
            api_key_masked: "abcd...wxyz".to_owned(),
            encrypted_api_key: "a".to_owned(),
            encrypted_api_secret: "b".to_owned(),
            encrypted_passphrase: None,
            api_key_iv: "c".to_owned(),
            api_secret_iv: "d".to_owned(),
            passphrase_iv: None,
            api_key_auth_tag: "e".to_owned(),
            api_secret_auth_tag: "f".to_owned(),
            passphrase_auth_tag: None,
            key_salt: "g".to_owned(),
            encryption_version: 2,
        };

        let stored = StoredCredentials::from(&encrypted);
        let json = serde_json::to_string(&stored).expect("serialize");
        let decoded: StoredCredentials = serde_json::from_str(&json).expect("deserialize");
        let restored = EncryptedCredentials::from(decoded);
        assert_eq!(restored, encrypted);
    }

    #[test]
    fn telegram_error_formatters_redact_internal_and_upstream_secrets() {
        let ex_err = execution::ExecutionError::Exchange(crate::exchange::ExchangeError::UpstreamUnavailable(
            502,
            "<html>https://internal.proxy/ws?token=secret123</html>".to_owned(),
        ));
        let formatted_exec = format_execution_error_for_user(&ex_err);
        assert_eq!(formatted_exec, "Exchange service unavailable (HTTP 502)");
        assert!(!formatted_exec.contains("internal.proxy"));
        assert!(!formatted_exec.contains("secret123"));

        let cred_err = credentials::CredentialActionError::UpstreamError(
            "POST https://fapi.binance.com failed X-MBX-APIKEY=mykey123".to_owned(),
        );
        let formatted_cred = format_credential_error_for_user(&cred_err);
        assert!(!formatted_cred.contains("fapi.binance.com"));
        assert!(!formatted_cred.contains("mykey123"));
    }

    #[test]
    fn looks_like_signal_distinguishes_signals_from_casual_chat() {
        let valid = "BTCUSDT LONG\nEntry: 95000\nSL: 93000\nTP1: 97000\nTP2: 99000\nLeverage: 10x";
        assert!(looks_like_signal(valid));

        let partial = "Pair: ETHUSDT\nEntry: 3500\nInvalidation: 3650";
        assert!(looks_like_signal(partial));

        let malformed_missing_side = "SOLUSDT\nEP: 150\nStop-Loss: 140\nTarget: 170\n20x";
        assert!(looks_like_signal(malformed_missing_side));

        assert!(!looks_like_signal("/start"));
        assert!(!looks_like_signal("/help BTCUSDT LONG Entry: 95000 SL: 93000"));
        assert!(!looks_like_signal("halo"));
        assert!(!looks_like_signal("tolong cek target hari ini"));
        assert!(!looks_like_signal("apakah btc usdt bagus untuk long?"));
        assert!(!looks_like_signal("long time no see"));
    }

    #[test]
    fn message_payload_deserializes_caption_and_forward_from_chat() {
        let payload = serde_json::json!({
            "update_id": 1001,
            "message": {
                "message_id": 42,
                "from": {
                    "id": 999,
                    "is_bot": false,
                    "username": "trader_one"
                },
                "chat": {
                    "id": 999
                },
                "caption": "BTCUSDT LONG\nEntry: 95000\nSL: 93000\nTP1: 97000",
                "forward_from_chat": {
                    "title": "Alpha VIP Signals",
                    "username": "AlphaVipChannel"
                }
            }
        });

        let update: UpdatePayload = serde_json::from_value(payload).expect("deserialize update");
        let msg = update.message.expect("message present");
        assert!(msg.text.is_none());
        assert!(msg.caption.as_deref().is_some_and(|c| c.contains("BTCUSDT")));
        assert_eq!(
            extract_channel_source(msg.forward_from_chat.as_ref()),
            "telegram:AlphaVipChannel"
        );

        let title_only = ForwardChatPayload {
            title: Some("  VIP Group  ".to_owned()),
            username: Some("   ".to_owned()),
        };
        assert_eq!(extract_channel_source(Some(&title_only)), "telegram:VIP Group");
        assert_eq!(extract_channel_source(None), "telegram");
    }
}
