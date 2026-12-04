use laravel::stream::Stream;

use crate::IntoTrade;
use crate::error::Result;
use crate::{Analytics, Report, Trade};

/// Runs an engine over trades (the PHP `TradingAnalytics::calculate`).
#[derive(Debug, Clone, Copy, Default)]
pub struct CalculateAnalytics;

impl CalculateAnalytics {
    /// The action.
    pub fn new() -> Self {
        Self
    }

    /// The report of `analytics` over `trades`.
    ///
    /// # Errors
    ///
    /// As [`Analytics::calculate`].
    pub fn execute(&self, analytics: Analytics, trades: Vec<Trade>) -> Result<Report> {
        analytics.calculate(trades)
    }

    /// The report of `analytics` over a stream of trades.
    ///
    /// # Errors
    ///
    /// As [`Analytics::calculate_stream`].
    pub async fn execute_stream<S>(&self, analytics: Analytics, trades: S) -> Result<Report>
    where
        S: Stream + Send,
        S::Item: IntoTrade,
    {
        analytics.calculate_stream(trades).await
    }
}
