//! [`Analytics`]: the engine that runs the selected metrics over trades in one pass.

use std::fmt;

use laravel::stream::{Stream, StreamExt};
use laravel::time::ZonedDateTime;
use laravel::time::tz::TimeZone;

use crate::calculators::{self, Settings};
use crate::error::{Result, TradingAnalyticsError};
use crate::numeric::{MAX_SCALE, Numeric, NumericValue};
use crate::report::Report;
use crate::time::date_time_string;
use crate::{IntoTrade, Metric, Period, Trade, TradingAnalyticsConfig};

/// A hook run for every metric and trade instead of the metric's own step.
type TradeHook = Box<dyn FnMut(&mut TradeStep<'_>) -> Result<()> + Send>;

/// A hook run for every metric after the last trade instead of the metric's own step.
type AfterHook = Box<dyn FnMut(&mut AfterStep<'_>) -> Result<()> + Send>;

/// The analytics engine (the PHP `Analytics` class): pick the metrics and settings, then run it
/// over trades.
///
/// ```
/// use trading_analytics_for_rust_laravel::{Analytics, Direction, Metric, NewTrade};
///
/// let trades = [
///     NewTrade::new("BTC", "USD", "100", "110", "1", Direction::Buy, "2024-01-01 10:00:00").close_time("2024-01-01 12:00:00"),
///     NewTrade::new("BTC", "USD", "100", "95", "1", Direction::Buy, "2024-01-02 10:00:00").close_time("2024-01-02 12:00:00"),
/// ];
///
/// let report = Analytics::new().scale(2).only([Metric::ProfitFactor]).calculate(trades)?;
///
/// assert_eq!(report.profit_factor.unwrap().total.to_string(), "2.00");
/// # Ok::<(), trading_analytics_for_rust_laravel::TradingAnalyticsError>(())
/// ```
pub struct Analytics {
    scale: u32,
    period: Period,
    timezone: TimeZone,
    risk_free_rate: Option<Numeric>,
    metrics: Vec<Metric>,
    on_each_trade: Option<TradeHook>,
    after_trades: Option<AfterHook>,
}

impl fmt::Debug for Analytics {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Analytics")
            .field("scale", &self.scale)
            .field("period", &self.period)
            .field("timezone", &self.timezone)
            .field("risk_free_rate", &self.risk_free_rate)
            .field("metrics", &self.metrics)
            .field("on_each_trade", &self.on_each_trade.is_some())
            .field("after_trades", &self.after_trades.is_some())
            .finish()
    }
}

impl Default for Analytics {
    fn default() -> Self {
        Self::new()
    }
}

impl Analytics {
    /// Every metric at scale 10, daily win rates, in UTC, with a zero risk-free rate: the
    /// package's built-in defaults, without reading the configuration.
    pub fn new() -> Self {
        Self {
            scale: 10,
            period: Period::Daily,
            timezone: TimeZone::UTC,
            risk_free_rate: None,
            metrics: Metric::ALL.to_vec(),
            on_each_trade: None,
            after_trades: None,
        }
    }

    /// [`Analytics::new`] with the scale, win-rate period and timezone the configuration sets.
    ///
    /// # Errors
    ///
    /// [`TradingAnalyticsError::InvalidConfiguration`] for a setting that doesn't read.
    pub fn configured(config: &TradingAnalyticsConfig) -> Result<Self> {
        config.validate()?;
        Ok(Self::new()
            .scale(config.scale()?)
            .win_rate_period(config.win_rate_period()?)
            .timezone(config.time_zone()))
    }

    /// The decimals amounts are kept at (at most 1000).
    #[must_use]
    pub fn scale(mut self, scale: u32) -> Self {
        self.scale = scale;
        self
    }

    /// The bucket size of the win rate by period.
    #[must_use]
    pub fn win_rate_period(mut self, period: Period) -> Self {
        self.period = period;
        self
    }

    /// The timezone win-rate buckets are read in, and zone-less time text is parsed in.
    #[must_use]
    pub fn timezone(mut self, timezone: TimeZone) -> Self {
        self.timezone = timezone;
        self
    }

    /// The per-trade risk-free rate the Sharpe and Sortino ratios subtract (zero by default);
    /// a plain number is kept at 10 decimals, a [`NumericValue`] at its own scale.
    #[must_use]
    pub fn risk_free_rate(mut self, rate: impl Into<Numeric>) -> Self {
        self.risk_free_rate = Some(rate.into());
        self
    }

    /// Runs only `metrics`, plus the metrics they are computed from.
    #[must_use]
    pub fn only(mut self, metrics: impl IntoIterator<Item = Metric>) -> Self {
        self.metrics = resolve(metrics);
        self
    }

    /// Runs every metric except `metrics`; one a remaining metric is computed from still runs.
    #[must_use]
    pub fn except(mut self, metrics: impl IntoIterator<Item = Metric>) -> Self {
        let excluded: Vec<Metric> = metrics.into_iter().collect();
        self.metrics = resolve(Metric::ALL.into_iter().filter(|metric| !excluded.contains(metric)));
        self
    }

    /// The metrics the run computes, in run order.
    pub fn active_metrics(&self) -> &[Metric] {
        &self.metrics
    }

    /// Runs `hook` for every metric and trade instead of the metric's own step; the hook may
    /// still run it with [`TradeStep::run_default`].
    #[must_use]
    pub fn on_each_trade(mut self, hook: impl FnMut(&mut TradeStep<'_>) -> Result<()> + Send + 'static) -> Self {
        self.on_each_trade = Some(Box::new(hook));
        self
    }

    /// Runs `hook` for every metric after the last trade instead of the metric's own step; the
    /// hook may still run it with [`AfterStep::run_default`].
    #[must_use]
    pub fn after_trades(mut self, hook: impl FnMut(&mut AfterStep<'_>) -> Result<()> + Send + 'static) -> Self {
        self.after_trades = Some(Box::new(hook));
        self
    }

    /// Runs the metrics over `trades` in one pass.
    ///
    /// # Errors
    ///
    /// The first trade that doesn't validate, a realized trade that closed before the one read
    /// ahead of it while an order-dependent metric runs ([`TradingAnalyticsError::OutOfOrder`]),
    /// a scale above 1000, or a result too large to compute.
    pub fn calculate<I>(self, trades: I) -> Result<Report>
    where
        I: IntoIterator,
        I::Item: IntoTrade,
    {
        let mut run = self.start()?;
        for trade in trades {
            run.push(trade)?;
        }
        run.finish()
    }

    /// [`Analytics::calculate`] over a stream, such as a query's rows read in chunks.
    ///
    /// # Errors
    ///
    /// As [`Analytics::calculate`], or the stream's own error.
    pub async fn calculate_stream<S>(self, trades: S) -> Result<Report>
    where
        S: Stream,
        S::Item: IntoTrade,
    {
        // Boxed: the report is large, and the future would carry it inline.
        let mut run = Box::new(self.start()?);
        let mut trades = std::pin::pin!(trades);
        while let Some(trade) = trades.next().await {
            run.push(trade)?;
        }
        run.finish()
    }

    /// Starts a run that takes trades one at a time with [`Run::push`].
    ///
    /// # Errors
    ///
    /// [`TradingAnalyticsError::InvalidScale`] for a scale above 1000, or a risk-free rate that
    /// isn't a number.
    pub fn start(self) -> Result<Run> {
        if self.scale > MAX_SCALE {
            return Err(TradingAnalyticsError::InvalidScale { scale: self.scale });
        }
        let risk_free_rate = match self.risk_free_rate {
            None => None,
            Some(Numeric::Value(value)) => Some(value),
            Some(rate) => Some(NumericValue::of(rate, 10)?),
        };
        let settings = Settings {
            scale: self.scale,
            period: self.period,
            timezone: self.timezone,
            risk_free_rate,
        };
        let report = calculators::initialize(&self.metrics, &settings);
        Ok(Run {
            sequential: self.metrics.iter().any(|metric| metric.is_sequential()),
            metrics: self.metrics,
            settings,
            report,
            last_close: None,
            failed: None,
            on_each_trade: self.on_each_trade,
            after_trades: self.after_trades,
        })
    }
}

/// The metrics to run for `requested`, with their dependencies, in run order.
fn resolve(requested: impl IntoIterator<Item = Metric>) -> Vec<Metric> {
    let mut wanted: Vec<Metric> = Vec::new();
    let mut pending: Vec<Metric> = requested.into_iter().collect();
    while let Some(metric) = pending.pop() {
        if wanted.contains(&metric) {
            continue;
        }
        wanted.push(metric);
        pending.extend_from_slice(metric.dependencies());
    }
    Metric::ALL
        .into_iter()
        .filter(|metric| wanted.contains(metric))
        .collect()
}

/// A run in progress: push trades, then [`Run::finish`].
pub struct Run {
    metrics: Vec<Metric>,
    settings: Settings,
    report: Report,
    sequential: bool,
    last_close: Option<ZonedDateTime>,
    /// A step's error: the report is half-updated after it, so the run refuses more work.
    failed: Option<TradingAnalyticsError>,
    on_each_trade: Option<TradeHook>,
    after_trades: Option<AfterHook>,
}

impl fmt::Debug for Run {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Run")
            .field("metrics", &self.metrics)
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}

impl Run {
    /// Runs every metric's per-trade step on `trade` (zone-less time text read in the run's
    /// timezone).
    ///
    /// # Errors
    ///
    /// A trade that doesn't validate, one out of close order, or a step's error. Those first two
    /// change no figure, so the run goes on; after a step's error the report is half-updated, and
    /// every later `push` and [`Run::finish`] return that error.
    pub fn push(&mut self, trade: impl IntoTrade) -> Result<()> {
        if let Some(error) = &self.failed {
            return Err(error.clone());
        }
        let trade = trade.into_trade(&self.settings.timezone)?;
        if self.sequential
            && let Some(close) = trade.close_time()
        {
            if let Some(previous) = &self.last_close
                && close.timestamp() < previous.timestamp()
            {
                return Err(TradingAnalyticsError::OutOfOrder {
                    previous: date_time_string(previous),
                    closed_at: date_time_string(close),
                });
            }
            self.last_close = Some(close.clone());
        }
        let Self {
            metrics,
            settings,
            report,
            on_each_trade,
            failed,
            ..
        } = self;
        for &metric in metrics.iter() {
            let stepped = match on_each_trade {
                Some(hook) => hook(&mut TradeStep {
                    metric,
                    trade: &trade,
                    report,
                    settings,
                }),
                None => calculators::per_trade(metric, report, &trade, settings),
            };
            if let Err(error) = stepped {
                *failed = Some(error.clone());
                return Err(error);
            }
        }
        Ok(())
    }

    /// The figures so far.
    pub fn report(&self) -> &Report {
        &self.report
    }

    /// Runs every metric's after-trades step and returns the report.
    ///
    /// # Errors
    ///
    /// A step's error, or the one that stopped an earlier `push`.
    pub fn finish(mut self) -> Result<Report> {
        if let Some(error) = self.failed {
            return Err(error);
        }
        for &metric in &self.metrics {
            match &mut self.after_trades {
                Some(hook) => hook(&mut AfterStep {
                    metric,
                    report: &mut self.report,
                })?,
                None => calculators::after_trades(metric, &mut self.report)?,
            }
        }
        Ok(self.report)
    }
}

/// What an [`Analytics::on_each_trade`] hook sees: the metric, the trade and the report.
pub struct TradeStep<'a> {
    metric: Metric,
    trade: &'a Trade,
    report: &'a mut Report,
    settings: &'a Settings,
}

impl fmt::Debug for TradeStep<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TradeStep")
            .field("metric", &self.metric)
            .field("trade", &self.trade)
            .finish_non_exhaustive()
    }
}

impl TradeStep<'_> {
    /// The metric this step is for.
    pub fn metric(&self) -> Metric {
        self.metric
    }

    /// The trade.
    pub fn trade(&self) -> &Trade {
        self.trade
    }

    /// The figures so far.
    pub fn report(&self) -> &Report {
        self.report
    }

    /// The figures so far, to change.
    pub fn report_mut(&mut self) -> &mut Report {
        self.report
    }

    /// Runs the metric's own per-trade step.
    ///
    /// # Errors
    ///
    /// The step's error.
    pub fn run_default(&mut self) -> Result<()> {
        calculators::per_trade(self.metric, self.report, self.trade, self.settings)
    }
}

/// What an [`Analytics::after_trades`] hook sees: the metric and the report.
#[derive(Debug)]
pub struct AfterStep<'a> {
    metric: Metric,
    report: &'a mut Report,
}

impl AfterStep<'_> {
    /// The metric this step is for.
    pub fn metric(&self) -> Metric {
        self.metric
    }

    /// The figures so far.
    pub fn report(&self) -> &Report {
        self.report
    }

    /// The figures so far, to change.
    pub fn report_mut(&mut self) -> &mut Report {
        self.report
    }

    /// Runs the metric's own after-trades step.
    ///
    /// # Errors
    ///
    /// The step's error.
    pub fn run_default(&mut self) -> Result<()> {
        calculators::after_trades(self.metric, self.report)
    }
}
