use laravel::console::{Console, command};

use crate::actions::{execution, risk};
use crate::exchange::registry::ConnectorRegistry;
use crate::models::ExchangeAccount;

/// Records today's (UTC) starting equity snapshot in `daily_risk_ledgers`
/// for every active exchange account.
#[command("risk:snapshot-equity")]
pub async fn risk_snapshot_equity(console: &mut Console) -> laravel::Result<()> {
    let accounts = ExchangeAccount::query()
        .filter(ExchangeAccount::is_active.eq(true))
        .get()
        .await?;

    let registry = ConnectorRegistry::new();
    let mut snapshotted = 0usize;
    let mut failed = 0usize;

    for account in accounts {
        let connector = match execution::build_connector_for_account(&account, &registry).await {
            Ok(connector) => connector,
            Err(err) => {
                failed += 1;
                tracing::warn!(
                    exchange_account_id = %account.id,
                    user_id = account.user_id,
                    error = %err,
                    "Failed building connector for daily equity snapshot"
                );
                continue;
            }
        };

        let snapshot = match connector.get_account_snapshot().await {
            Ok(snapshot) => snapshot,
            Err(err) => {
                failed += 1;
                tracing::warn!(
                    exchange_account_id = %account.id,
                    user_id = account.user_id,
                    error = %err,
                    "Failed fetching account snapshot for daily equity snapshot"
                );
                continue;
            }
        };

        let equity_db = match execution::to_laravel_decimal(snapshot.total_margin_balance) {
            Ok(val) => val,
            Err(err) => {
                failed += 1;
                tracing::warn!(
                    exchange_account_id = %account.id,
                    user_id = account.user_id,
                    error = %err,
                    "Failed converting total_margin_balance for daily equity snapshot"
                );
                continue;
            }
        };

        if let Err(err) = risk::ensure_daily_equity_snapshot(account.user_id, account.id, equity_db).await {
            failed += 1;
            tracing::warn!(
                exchange_account_id = %account.id,
                user_id = account.user_id,
                error = %err,
                "Failed persisting daily equity snapshot"
            );
            continue;
        }

        snapshotted += 1;
    }

    console.success(format!("Snapshotted {snapshotted} account(s), {failed} failed."));
    Ok(())
}
