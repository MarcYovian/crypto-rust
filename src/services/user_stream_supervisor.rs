use std::collections::HashMap;
use std::str::FromStr;
use std::time::Duration;

use futures_util::StreamExt;
use laravel::console::Shutdown;
use laravel::db;
use laravel::str::Uuid;
use laravel::task;

use crate::actions::execution::build_connector_for_account;
use crate::actions::lifecycle;
use crate::exchange::connectors::binance::BinanceStreamAdapter;
use crate::exchange::registry::ConnectorRegistry;
use crate::exchange::traits::StreamAdapter;
use crate::exchange::types::{ExchangeProvider, NormalizedStreamEvent};
use crate::models::{Exchange, ExchangeAccount};
use crate::services::crypto_vault::{mask_secret, redact_secret_in_text};

const ACCOUNT_REFRESH_INTERVAL: Duration = Duration::from_secs(10);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(25 * 60);
const RETRY_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, db::FromRow)]
struct ActiveAccountRow {
    exchange_account_id: Uuid,
}

/// Supervises one Binance user-data stream per account that has an active
/// trade. Streams are recreated when Binance expires the listen key.
pub async fn run(shutdown: Shutdown, registry: ConnectorRegistry) {
    let mut tasks: HashMap<Uuid, tokio::task::JoinHandle<()>> = HashMap::new();
    let mut refresh = tokio::time::interval(ACCOUNT_REFRESH_INTERVAL);
    refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        task::select! {
            _ = shutdown.wait() => break,
            _ = refresh.tick() => {
                let active = match active_account_ids().await {
                    Ok(ids) => ids,
                    Err(err) => {
                        tracing::warn!(error = %err, "Failed loading accounts for user stream supervisor");
                        continue;
                    }
                };

                for account_id in &active {
                    if tasks.contains_key(account_id) {
                        continue;
                    }
                    let account_id = *account_id;
                    let account_shutdown = shutdown.clone();
                    let account_registry = registry.clone();
                    let handle = task::spawn(async move {
                        run_account_stream(account_id, account_shutdown, account_registry).await;
                    });
                    tasks.insert(account_id, handle);
                }

                let stale: Vec<Uuid> = tasks
                    .keys()
                    .filter(|id| !active.contains(id))
                    .copied()
                    .collect();
                for account_id in stale {
                    if let Some(handle) = tasks.remove(&account_id) {
                        handle.abort();
                    }
                }
            }
        }
    }

    for (_, handle) in tasks {
        handle.abort();
    }
}

async fn active_account_ids() -> laravel::Result<Vec<Uuid>> {
    let rows = db::query!(
        "SELECT DISTINCT exchange_account_id
         FROM trades
         WHERE status IN ('EXECUTING', 'WAITING_ENTRY', 'OPEN', 'PARTIALLY_CLOSED')"
    )
    .select_as::<ActiveAccountRow>()
    .await?;

    Ok(rows.into_iter().map(|row| row.exchange_account_id).collect())
}

async fn run_account_stream(account_id: Uuid, shutdown: Shutdown, registry: ConnectorRegistry) {
    while !shutdown.is_requested() {
        let account = match ExchangeAccount::find(account_id).await {
            Ok(Some(account)) if account.is_active => account,
            Ok(_) => return,
            Err(err) => {
                tracing::warn!(exchange_account_id = %account_id, error = %err, "User stream account load failed");
                wait_or_shutdown(&shutdown, RETRY_INTERVAL).await;
                continue;
            }
        };

        let provider = match Exchange::find_or_fail(account.exchange_id).await {
            Ok(exchange) => ExchangeProvider::from_str(&exchange.code).unwrap_or(ExchangeProvider::Mock),
            Err(err) => {
                tracing::warn!(exchange_account_id = %account_id, error = %err, "User stream exchange load failed");
                wait_or_shutdown(&shutdown, RETRY_INTERVAL).await;
                continue;
            }
        };

        if provider != ExchangeProvider::BinanceFutures || registry.uses_mock_driver(provider) {
            // Pollers and the mock connector cover non-live providers.
            wait_or_shutdown(&shutdown, Duration::from_secs(30)).await;
            continue;
        }

        let connector = match build_connector_for_account(&account, &registry).await {
            Ok(connector) => connector,
            Err(err) => {
                tracing::warn!(exchange_account_id = %account_id, error = %err, "User stream connector build failed");
                wait_or_shutdown(&shutdown, RETRY_INTERVAL).await;
                continue;
            }
        };

        let adapter = BinanceStreamAdapter::new(account.is_testnet);
        let listen_key = match connector.create_user_stream_key().await {
            Ok(key) => key,
            Err(err) => {
                tracing::warn!(exchange_account_id = %account_id, error = %err, "Failed creating user stream listen key");
                wait_or_shutdown(&shutdown, RETRY_INTERVAL).await;
                continue;
            }
        };

        let mut stream = match adapter.connect_user_data_stream(&listen_key).await {
            Ok(stream) => stream,
            Err(err) => {
                let safe_err = redact_secret_in_text(&err.to_string(), &listen_key);
                tracing::warn!(
                    exchange_account_id = %account_id,
                    listen_key = %mask_secret(&listen_key),
                    error = %safe_err,
                    "Failed connecting user stream"
                );
                wait_or_shutdown(&shutdown, RETRY_INTERVAL).await;
                continue;
            }
        };

        tracing::info!(
            exchange_account_id = %account_id,
            listen_key = %mask_secret(&listen_key),
            "User data stream connected"
        );
        let mut keepalive = tokio::time::interval(KEEPALIVE_INTERVAL);
        keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            task::select! {
                _ = shutdown.wait() => {
                    let _ = connector.close_user_stream_key(&listen_key).await;
                    return;
                }
                _ = keepalive.tick() => {
                    if let Err(err) = connector.keepalive_user_stream_key(&listen_key).await {
                        let safe_err = redact_secret_in_text(&err.to_string(), &listen_key);
                        tracing::warn!(
                            exchange_account_id = %account_id,
                            listen_key = %mask_secret(&listen_key),
                            error = %safe_err,
                            "User stream keepalive failed"
                        );
                        break;
                    }
                }
                maybe_event = stream.next() => {
                    match maybe_event {
                        Some(Ok(NormalizedStreamEvent::StreamExpired)) => {
                            tracing::warn!(
                                exchange_account_id = %account_id,
                                listen_key = %mask_secret(&listen_key),
                                "Listen key expired; rotating"
                            );
                            break;
                        }
                        Some(Ok(event)) => {
                            if let Err(err) =
                                lifecycle::handle_stream_event_for_account(Some(account_id), event, &registry).await
                            {
                                tracing::warn!(exchange_account_id = %account_id, error = %err, "User stream event handling failed");
                            }
                        }
                        Some(Err(err)) => {
                            let safe_err = redact_secret_in_text(&err.to_string(), &listen_key);
                            tracing::warn!(
                                exchange_account_id = %account_id,
                                listen_key = %mask_secret(&listen_key),
                                error = %safe_err,
                                "User stream error"
                            );
                            break;
                        }
                        None => break,
                    }
                }
            }
        }

        let _ = connector.close_user_stream_key(&listen_key).await;
        wait_or_shutdown(&shutdown, Duration::from_secs(2)).await;
    }
}

async fn wait_or_shutdown(shutdown: &Shutdown, duration: Duration) {
    task::select! {
        _ = shutdown.wait() => {}
        _ = task::sleep(duration) => {}
    }
}
