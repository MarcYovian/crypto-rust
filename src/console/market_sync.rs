use laravel::console::{Console, command};

use crate::actions::market_data;
use crate::exchange::registry::ConnectorRegistry;

/// Snapshots recent funding-rate history for every streaming Binance instrument.
#[command("market:sync-funding")]
pub async fn market_sync_funding(console: &mut Console) -> laravel::Result<()> {
    let registry = ConnectorRegistry::new();
    let written = market_data::sync_funding_rates(&registry).await?;
    console.success(format!("Upserted {written} funding-rate snapshot(s)."));
    Ok(())
}

/// Snapshots recent open-interest history for every streaming Binance instrument.
#[command("market:sync-open-interest")]
pub async fn market_sync_open_interest(console: &mut Console) -> laravel::Result<()> {
    let registry = ConnectorRegistry::new();
    let written = market_data::sync_open_interest(&registry).await?;
    console.success(format!("Upserted {written} open-interest snapshot(s)."));
    Ok(())
}
