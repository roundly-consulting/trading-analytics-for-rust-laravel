use laravel::stream::BoxStream;
use package_toolkit_for_rust_laravel::async_trait;

use crate::error::Result;
use crate::{Analytics, Metric, Report, Trade};

/// Everything the package offers an application (the PHP `TradingAnalytics` facade).
#[async_trait]
pub trait TradingAnalyticsApi: Send + Sync {
    /// An engine with the configured scale, win-rate period and timezone, to select metrics,
    /// add hooks and run.
    ///
    /// # Errors
    ///
    /// A setting that doesn't read.
    fn analytics(&self) -> Result<Analytics>;

    /// Every metric over `trades`, with the configured settings.
    ///
    /// # Errors
    ///
    /// As [`Analytics::calculate`].
    fn calculate(&self, trades: Vec<Trade>) -> Result<Report>;

    /// Only `metrics` (and the metrics they are computed from) over `trades`.
    ///
    /// # Errors
    ///
    /// As [`Analytics::calculate`].
    fn calculate_only(&self, trades: Vec<Trade>, metrics: &[Metric]) -> Result<Report>;

    /// Every metric over a stream of trades (a query read in chunks), with the configured
    /// settings; trades must arrive in the order they closed.
    ///
    /// # Errors
    ///
    /// As [`Analytics::calculate_stream`].
    async fn calculate_stream(&self, trades: BoxStream<'_, Result<Trade>>) -> Result<Report>;

    /// Only `metrics` (and the metrics they are computed from) over a stream of trades, with the
    /// configured settings; trades must arrive in the order they closed.
    ///
    /// # Errors
    ///
    /// As [`Analytics::calculate_stream`].
    async fn calculate_only_stream(&self, trades: BoxStream<'_, Result<Trade>>, metrics: &[Metric]) -> Result<Report>;

    /// Every metric a run can compute, in run order.
    fn metrics(&self) -> &'static [Metric] {
        &Metric::ALL
    }
}
