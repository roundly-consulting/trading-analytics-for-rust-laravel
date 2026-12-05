use laravel::stream::BoxStream;
use package_toolkit_for_rust_laravel::async_trait;

use crate::actions::CalculateAnalytics;
use crate::error::Result;
use crate::{Analytics, Metric, Report, Trade, TradingAnalyticsApi, TradingAnalyticsConfig};

/// The package's API: thin methods that run an action each.
#[derive(Debug, Clone, Copy, Default)]
pub struct TradingAnalyticsManager;

#[async_trait]
impl TradingAnalyticsApi for TradingAnalyticsManager {
    fn analytics(&self) -> Result<Analytics> {
        Analytics::configured(&TradingAnalyticsConfig::current())
    }

    fn calculate(&self, trades: Vec<Trade>) -> Result<Report> {
        CalculateAnalytics::new().execute(self.analytics()?, trades)
    }

    fn calculate_only(&self, trades: Vec<Trade>, metrics: &[Metric]) -> Result<Report> {
        let analytics = self.analytics()?.only(metrics.iter().copied());
        CalculateAnalytics::new().execute(analytics, trades)
    }

    async fn calculate_stream(&self, trades: BoxStream<'_, Result<Trade>>) -> Result<Report> {
        CalculateAnalytics::new()
            .execute_stream(self.analytics()?, trades)
            .await
    }

    async fn calculate_only_stream(&self, trades: BoxStream<'_, Result<Trade>>, metrics: &[Metric]) -> Result<Report> {
        let analytics = self.analytics()?.only(metrics.iter().copied());
        CalculateAnalytics::new().execute_stream(analytics, trades).await
    }
}
