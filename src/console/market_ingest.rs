use laravel::console::{Console, command};

use crate::services::binance_market_stream::{
    backfill_missing_1m, load_active_binance_instruments, run_market_stream, warmup_aggregators,
};

/// Ingest Binance USD-M Futures 1m klines, warm multi-timeframe aggregators, and stream live candles.
#[command("market:ingest", long_running)]
pub async fn market_ingest(
    /// Backfill missing 1m candles and warm Redis aggregators, then exit.
    #[arg(long)]
    backfill_only: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let shutdown = console.trap_shutdown()?;

    if backfill_only {
        console.info("Running 1m kline backfill and aggregator warm-up...");
        let fetched = backfill_missing_1m(None).await?;
        let instruments = load_active_binance_instruments(None).await?;
        let _ = warmup_aggregators(&instruments).await?;
        let total_bars: usize = fetched.values().map(Vec::len).sum();
        console.success(format!(
            "Backfilled {total_bars} closed 1m candles across {} instruments.",
            instruments.len()
        ));
        return Ok(());
    }

    console.info("Starting Binance USD-M Futures market stream...");
    run_market_stream(shutdown).await
}
