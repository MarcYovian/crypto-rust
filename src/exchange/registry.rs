use std::collections::HashMap;
use std::sync::Arc;

use crate::config::services::Binance as BinanceServiceConfig;
use crate::exchange::connectors::binance::BinanceClientConfig;
use crate::exchange::connectors::{BinanceConnector, MockConnector};
use crate::exchange::errors::ExchangeError;
use crate::exchange::traits::ExchangeConnector;
use crate::exchange::types::{ExchangeCredentials, ExchangeProvider};

#[derive(Clone)]
pub struct ConnectorRegistry {
    overrides: HashMap<(ExchangeProvider, bool), Arc<dyn ExchangeConnector>>,
    binance_config: Option<BinanceClientConfig>,
    driver_override: Option<String>,
}

impl Default for ConnectorRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ConnectorRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            overrides: HashMap::new(),
            binance_config: None,
            driver_override: None,
        }
    }

    #[must_use]
    pub fn with_binance_config(mut self, config: BinanceClientConfig) -> Self {
        self.binance_config = Some(config);
        self
    }

    #[must_use]
    pub fn with_driver(mut self, driver: impl Into<String>) -> Self {
        self.driver_override = Some(driver.into());
        self
    }

    pub fn register(&mut self, provider: ExchangeProvider, connector: Arc<dyn ExchangeConnector>) {
        let is_testnet = connector.is_testnet();
        self.overrides.insert((provider, is_testnet), connector);
    }

    pub fn register_for(
        &mut self,
        provider: ExchangeProvider,
        is_testnet: bool,
        connector: Arc<dyn ExchangeConnector>,
    ) {
        self.overrides.insert((provider, is_testnet), connector);
    }

    pub fn resolve(&self, provider: ExchangeProvider) -> Result<Arc<dyn ExchangeConnector>, ExchangeError> {
        self.build_public(provider, false)
    }

    pub fn build_public(
        &self,
        provider: ExchangeProvider,
        is_testnet: bool,
    ) -> Result<Arc<dyn ExchangeConnector>, ExchangeError> {
        if let Some(custom) = self.overrides.get(&(provider, is_testnet)) {
            return Ok(Arc::clone(custom));
        }

        match provider {
            ExchangeProvider::Mock => Ok(Arc::new(MockConnector::new(is_testnet))),
            ExchangeProvider::BinanceFutures => {
                if self.should_use_mock_for_binance() {
                    return Ok(Arc::new(MockConnector::new(is_testnet)));
                }
                let config = self
                    .binance_config
                    .clone()
                    .unwrap_or_else(BinanceClientConfig::from_env);
                Ok(Arc::new(BinanceConnector::new_public(is_testnet, config)?))
            }
            ExchangeProvider::BybitLinear | ExchangeProvider::OkxSwap => {
                Err(ExchangeError::UnsupportedProvider(provider.as_str().to_owned()))
            }
        }
    }

    pub fn build_authenticated(
        &self,
        provider: ExchangeProvider,
        is_testnet: bool,
        credentials: ExchangeCredentials,
    ) -> Result<Arc<dyn ExchangeConnector>, ExchangeError> {
        if let Some(custom) = self.get_override(provider, is_testnet) {
            return Ok(custom);
        }

        match provider {
            ExchangeProvider::Mock => Ok(Arc::new(MockConnector::with_credentials(is_testnet, credentials))),
            ExchangeProvider::BinanceFutures => {
                if self.should_use_mock_for_binance() {
                    return Ok(Arc::new(MockConnector::with_credentials(is_testnet, credentials)));
                }
                let config = self
                    .binance_config
                    .clone()
                    .unwrap_or_else(BinanceClientConfig::from_env);
                Ok(Arc::new(BinanceConnector::new_authenticated(
                    is_testnet,
                    config,
                    credentials,
                )?))
            }
            ExchangeProvider::BybitLinear | ExchangeProvider::OkxSwap => {
                Err(ExchangeError::UnsupportedProvider(provider.as_str().to_owned()))
            }
        }
    }

    #[must_use]
    pub fn get_override(&self, provider: ExchangeProvider, is_testnet: bool) -> Option<Arc<dyn ExchangeConnector>> {
        if let Some(custom) = self.overrides.get(&(provider, is_testnet)) {
            return Some(Arc::clone(custom));
        }
        if self.uses_mock_driver(provider)
            && let Some(custom) = self.overrides.get(&(ExchangeProvider::Mock, is_testnet))
        {
            return Some(Arc::clone(custom));
        }
        None
    }

    #[must_use]
    pub fn uses_mock_driver(&self, provider: ExchangeProvider) -> bool {
        match provider {
            ExchangeProvider::Mock => true,
            ExchangeProvider::BinanceFutures => self.should_use_mock_for_binance(),
            ExchangeProvider::BybitLinear | ExchangeProvider::OkxSwap => false,
        }
    }

    fn should_use_mock_for_binance(&self) -> bool {
        if let Some(driver) = self.resolved_driver() {
            if driver.eq_ignore_ascii_case("live") {
                return false;
            }
            if driver.eq_ignore_ascii_case("mock") {
                return true;
            }
        }

        is_test_environment()
    }

    fn resolved_driver(&self) -> Option<String> {
        if let Some(driver) = self.driver_override.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return Some(driver.to_owned());
        }

        if laravel::context::Context::current().is_some() {
            let laravel_cfg = laravel::config();
            let section = laravel_cfg.section::<BinanceServiceConfig>();
            if let Some(driver) = section
                .connector_driver
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(driver.to_owned());
            }
        }

        std::env::var("EXCHANGE_CONNECTOR_DRIVER")
            .ok()
            .map(|val| val.trim().to_owned())
            .filter(|val| !val.is_empty())
    }
}

fn is_test_environment() -> bool {
    if cfg!(test) {
        return true;
    }
    if std::env::var("APP_ENV")
        .map(|val| val.eq_ignore_ascii_case("testing"))
        .unwrap_or(false)
    {
        return true;
    }
    laravel::context::Context::current().is_some()
        && matches!(laravel::config().app.env, laravel::config::app::Environment::Testing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mode_routes_binance_to_mock_and_live_driver_routes_to_binance() {
        let registry = ConnectorRegistry::new();
        let pub_conn = registry
            .build_public(ExchangeProvider::BinanceFutures, true)
            .expect("build public mock in test mode");
        assert_eq!(pub_conn.provider(), ExchangeProvider::Mock);
        assert!(pub_conn.is_testnet());

        let creds = ExchangeCredentials::new("apiKey1234", "apiSecret5678", None);
        assert_eq!(
            format!("{creds:?}"),
            "ExchangeCredentials { api_key: [REDACTED], api_secret: [REDACTED], passphrase: None }"
        );

        let live_registry = ConnectorRegistry::new().with_driver("live");
        let live_conn = live_registry
            .build_authenticated(ExchangeProvider::BinanceFutures, false, creds)
            .expect("build live binance");
        assert_eq!(live_conn.provider(), ExchangeProvider::BinanceFutures);
        assert!(!live_conn.is_testnet());

        assert!(matches!(
            registry.build_public(ExchangeProvider::BybitLinear, false),
            Err(ExchangeError::UnsupportedProvider(ref code)) if code == "BYBIT_LINEAR"
        ));
    }
}
