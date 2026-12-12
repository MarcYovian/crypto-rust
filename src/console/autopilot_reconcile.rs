use laravel::console::{Console, command};

use crate::actions::{autopilot, risk};
use crate::exchange::registry::ConnectorRegistry;

/// Runs a single reconciliation pass and exits. Intended for cron or debugging.
#[command("autopilot:reconcile")]
pub async fn autopilot_reconcile(console: &mut Console) -> laravel::Result<()> {
    let registry = ConnectorRegistry::new();

    let reconciled = autopilot::reconcile_active_trades(&registry).await?;
    let approvals = autopilot::expire_pending_approvals().await?;
    let breakers = risk::release_expired_circuit_breakers().await?;

    console.success(format!(
        "Reconciled {reconciled} trade(s), expired {approvals} approval(s), released {breakers} circuit breaker(s)."
    ));

    Ok(())
}
