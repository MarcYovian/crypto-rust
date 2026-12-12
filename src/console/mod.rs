mod autopilot_reconcile;
mod autopilot_run;
pub mod backfill_candles;
mod inspire;
mod market_ingest;
mod market_sync;
pub mod sync_instruments;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.command("inspire").hourly();
    schedule.command("market:sync-funding").hourly();
    schedule.command("market:sync-open-interest").every_five_minutes();
}
