use std::time::Duration;

use laravel::console::{Console, Shutdown, command};
use laravel::task;

use crate::actions::autopilot;
use crate::exchange::registry::ConnectorRegistry;
use crate::services::user_stream_supervisor;

#[command("autopilot:run", long_running)]
pub async fn autopilot_run(console: &mut Console) -> laravel::Result<()> {
    let shutdown = console.trap_shutdown()?;
    let registry = ConnectorRegistry::new();

    let mark_price_ms = env_ms("AUTOPILOT_INTERVAL_MS", 1_000);
    let entry_ms = env_ms("AUTOPILOT_ENTRY_POLL_MS", 5_000);
    let reconcile_secs = env_secs("AUTOPILOT_RECONCILE_SECS", 60);
    let janitor_secs = env_secs("AUTOPILOT_JANITOR_SECS", 30);

    console.info(format!(
        "Starting autopilot (mark price {mark_price_ms}ms, entries {entry_ms}ms, reconcile {reconcile_secs}s)"
    ));

    let handles = vec![
        task::spawn(mark_price_loop(shutdown.clone(), registry.clone(), mark_price_ms)),
        task::spawn(entry_poll_loop(shutdown.clone(), registry.clone(), entry_ms)),
        task::spawn(reconcile_loop(shutdown.clone(), registry.clone(), reconcile_secs)),
        task::spawn(janitor_loop(shutdown.clone(), janitor_secs)),
        task::spawn(user_stream_supervisor::run(shutdown.clone(), registry)),
    ];

    shutdown.wait().await;
    console.info("Autopilot stopping...");

    for handle in handles {
        let _ = handle.await;
    }

    let _ = autopilot::clear_heartbeat("autopilot").await;
    console.success("Autopilot stopped.");
    Ok(())
}

async fn mark_price_loop(shutdown: Shutdown, registry: ConnectorRegistry, interval_ms: u64) {
    let mut ticker = interval(interval_ms);
    while !shutdown.is_requested() {
        task::select! {
            _ = shutdown.wait() => break,
            _ = ticker.tick() => {
                match autopilot::mark_price_scan(&registry).await {
                    Ok(ticks) => {
                        if ticks > 0 {
                            tracing::debug!(ticks, "Autopilot mark-price actions");
                        }
                    }
                    Err(err) => tracing::warn!(error = %err, "Autopilot mark-price scan failed"),
                }
                let _ = autopilot::write_heartbeat("autopilot").await;
            }
        }
    }
}

async fn entry_poll_loop(shutdown: Shutdown, registry: ConnectorRegistry, interval_ms: u64) {
    let mut ticker = interval(interval_ms);
    while !shutdown.is_requested() {
        task::select! {
            _ = shutdown.wait() => break,
            _ = ticker.tick() => {
                if let Err(err) = autopilot::poll_waiting_entries(&registry).await {
                    tracing::warn!(error = %err, "Autopilot entry poll failed");
                }
            }
        }
    }
}

async fn reconcile_loop(shutdown: Shutdown, registry: ConnectorRegistry, interval_secs: u64) {
    let mut ticker = interval(interval_secs * 1_000);
    while !shutdown.is_requested() {
        task::select! {
            _ = shutdown.wait() => break,
            _ = ticker.tick() => {
                match autopilot::reconcile_active_trades(&registry).await {
                    Ok(count) => {
                        if count > 0 {
                            tracing::info!(count, "Autopilot reconciled trades");
                        }
                    }
                    Err(err) => tracing::warn!(error = %err, "Autopilot reconcile failed"),
                }
                let _ = autopilot::write_heartbeat("autopilot:reconcile").await;
            }
        }
    }
}

async fn janitor_loop(shutdown: Shutdown, interval_secs: u64) {
    let mut ticker = interval(interval_secs * 1_000);
    while !shutdown.is_requested() {
        task::select! {
            _ = shutdown.wait() => break,
            _ = ticker.tick() => {
                match autopilot::expire_pending_approvals().await {
                    Ok(count) if count > 0 => tracing::info!(count, "Expired pending approvals"),
                    Ok(_) => {}
                    Err(err) => tracing::warn!(error = %err, "Approval expiry janitor failed"),
                }
                match crate::actions::risk::release_expired_circuit_breakers().await {
                    Ok(count) if count > 0 => tracing::info!(count, "Released expired circuit breakers"),
                    Ok(_) => {}
                    Err(err) => tracing::warn!(error = %err, "Circuit breaker janitor failed"),
                }
                let _ = autopilot::write_heartbeat("autopilot:janitor").await;
            }
        }
    }
}

fn interval(interval_ms: u64) -> tokio::time::Interval {
    let mut ticker = tokio::time::interval(Duration::from_millis(interval_ms.max(100)));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    ticker
}

fn env_ms(key: &str, default: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(default)
}

fn env_secs(key: &str, default: u64) -> u64 {
    env_ms(key, default * 1_000) / 1_000
}
