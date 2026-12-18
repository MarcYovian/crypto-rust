use laravel::console::{Console, command};
use laravel::model::update;
use serde_json::json;

use crate::actions::{execution, risk};
use crate::exchange::ExchangeError;
use crate::exchange::registry::ConnectorRegistry;
use crate::models::ExchangeAccount;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VerifyPermissionsReport {
    pub checked: usize,
    pub verified: usize,
    pub revoked_withdrawal: usize,
    pub revoked_trading: usize,
    pub failed: usize,
}

/// Re-verifies SAPI `apiRestrictions` for all active mainnet exchange accounts (RSK-SC-03).
/// On withdrawal-permission drift, sets `permissions_verified = false` and `can_trade = false`
/// while preserving `is_active = true` so open-position SL and emergency-close flows remain intact.
pub async fn verify_mainnet_permissions(registry: &ConnectorRegistry) -> laravel::Result<VerifyPermissionsReport> {
    let accounts = ExchangeAccount::query()
        .filter(ExchangeAccount::is_active.eq(true) & ExchangeAccount::is_testnet.eq(false))
        .order_by(ExchangeAccount::id.asc())
        .get()
        .await?;

    let mut report = VerifyPermissionsReport::default();

    for mut account in accounts {
        report.checked += 1;

        let connector = match execution::build_connector_for_account(&account, registry).await {
            Ok(connector) => connector,
            Err(err) => {
                report.failed += 1;
                tracing::warn!(
                    exchange_account_id = %account.id,
                    user_id = account.user_id,
                    error = %err,
                    "Failed building connector for daily permission verification"
                );
                continue;
            }
        };

        let now = laravel::now().timestamp();
        match connector.verify_credentials().await {
            Ok(verification) if verification.enable_withdrawals => {
                revoke_for_withdrawal_drift(&mut account, now).await?;
                report.revoked_withdrawal += 1;
            }
            Err(ExchangeError::WithdrawalPermissionForbidden) => {
                revoke_for_withdrawal_drift(&mut account, now).await?;
                report.revoked_withdrawal += 1;
            }
            Ok(verification) if !verification.can_trade || !verification.enable_futures => {
                revoke_for_missing_trading(&mut account, now).await?;
                report.revoked_trading += 1;
            }
            Err(ExchangeError::TradingPermissionMissing) => {
                revoke_for_missing_trading(&mut account, now).await?;
                report.revoked_trading += 1;
            }
            Ok(verification) => {
                update!(account {
                    permissions_verified: true,
                    can_trade: true,
                    position_mode: verification.position_mode,
                    multi_assets_margin: verification.multi_assets_margin,
                    last_verified_at: now,
                })
                .await?;
                report.verified += 1;
            }
            Err(err) => {
                report.failed += 1;
                tracing::warn!(
                    exchange_account_id = %account.id,
                    user_id = account.user_id,
                    error = %err,
                    "Daily SAPI permission verification failed with transient or auth error"
                );
            }
        }
    }

    Ok(report)
}

async fn revoke_for_withdrawal_drift(
    account: &mut ExchangeAccount,
    now: laravel::time::Timestamp,
) -> laravel::Result<()> {
    update!(account {
        permissions_verified: false,
        can_trade: false,
        last_verified_at: now,
    })
    .await?;

    risk::record_audit_event(
        account.user_id,
        Some(account.id),
        None,
        "CREDENTIAL_WITHDRAWAL_DRIFT_DETECTED",
        json!({
            "exchange_account_id": account.id,
            "reason": "Withdrawal permission enabled post-onboarding; new entries blocked while preserving open-position SL and emergency close.",
            "permissions_verified": false,
            "can_trade": false,
        }),
    )
    .await?;

    tracing::warn!(
        exchange_account_id = %account.id,
        user_id = account.user_id,
        "Withdrawal permission drift detected on mainnet account; disabled new trade entries"
    );

    Ok(())
}

async fn revoke_for_missing_trading(
    account: &mut ExchangeAccount,
    now: laravel::time::Timestamp,
) -> laravel::Result<()> {
    update!(account {
        permissions_verified: false,
        can_trade: false,
        last_verified_at: now,
    })
    .await?;

    risk::record_audit_event(
        account.user_id,
        Some(account.id),
        None,
        "CREDENTIAL_TRADING_PERMISSION_LOST",
        json!({
            "exchange_account_id": account.id,
            "reason": "Futures or trading permission disabled on exchange API key.",
            "permissions_verified": false,
            "can_trade": false,
        }),
    )
    .await?;

    Ok(())
}

/// Daily SAPI `apiRestrictions` permission drift verification for active mainnet accounts (RSK-SC-03).
#[command("credentials:verify-permissions")]
pub async fn credentials_verify_permissions(console: &mut Console) -> laravel::Result<()> {
    let registry = ConnectorRegistry::new();
    let report = verify_mainnet_permissions(&registry).await?;

    console.success(format!(
        "Checked {} mainnet account(s): {} verified, {} withdrawal-drift revoked, {} trading-permission revoked, {} failed.",
        report.checked, report.verified, report.revoked_withdrawal, report.revoked_trading, report.failed
    ));
    Ok(())
}
