use std::sync::Arc;

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

use crate::{TradingAnalyticsApi, TradingAnalyticsConfig, TradingAnalyticsManager};

/// Registers the package: its config and API, and checks the settings at boot.
#[derive(Debug, Clone, Copy, Default)]
pub struct TradingAnalyticsServiceProvider;

impl ServiceProvider for TradingAnalyticsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        package_toolkit_for_rust_laravel::configure(config, env);
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.instance(TradingAnalyticsManager);
        app.instance_as(Arc::new(TradingAnalyticsManager) as Arc<dyn TradingAnalyticsApi>);
    }

    // The trait's `boot` is async; the check only reads the configuration.
    #[allow(clippy::unused_async_trait_impl)]
    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        app.config()
            .section::<TradingAnalyticsConfig>()
            .validate()
            .map_err(crate::TradingAnalyticsError::into_framework)?;
        Ok(())
    }
}
