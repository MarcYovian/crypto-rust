mod autopilot_reconcile;
mod autopilot_run;
pub mod backfill_candles;
mod inspire;
mod market_ingest;
mod market_sync;
mod risk_snapshot;
pub mod sync_instruments;
pub mod vault_rotate;
pub mod verify_permissions;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.command("inspire").hourly();
    schedule.command("market:sync-funding").hourly();
    schedule.command("market:sync-open-interest").every_five_minutes();
    schedule.command("risk:snapshot-equity").daily();
    schedule.command("credentials:verify-permissions").daily();
}
