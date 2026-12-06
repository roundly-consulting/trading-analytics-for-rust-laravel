//! Trading performance analytics for Laravel Rust: P&L, returns, streaks, drawdown, Sharpe and
//! Sortino over a list of trades, exact to the last digit (the Rust twin of
//! `trading-analytics-for-laravel`).
//!
//! Every figure is an exact decimal on bcmath's rules, so a report matches the PHP package's
//! byte for byte. The public API comes in three layers that run the same code:
//!
//! - [`trading_analytics()`]: the facade stand-in, resolving the [`TradingAnalyticsApi`] contract
//!   from the container;
//! - [`TradingAnalyticsManager`]: the contract's implementation, for dependency injection;
//! - [`Analytics`] and [`actions`]: the engine and the use case themselves, usable without an
//!   application.
//!
//! Register [`TradingAnalyticsServiceProvider`] in your application:
//!
//! ```ignore
//! Application::configure().with_providers(|providers| {
//!     providers.add(trading_analytics_for_rust_laravel::TradingAnalyticsServiceProvider);
//! });
//! ```

use laravel::container::Inject;

pub mod actions;
mod analytics;
mod bcmath;
mod calculators;
mod config;
mod contract;
mod enums;
mod error;
#[cfg(test)]
mod golden_tests;
mod manager;
mod metric;
pub mod numeric;
mod php;
mod provider;
mod report;
pub mod results;
mod time;
mod trade;

pub use analytics::{AfterStep, Analytics, Run, TradeStep};
pub use config::TradingAnalyticsConfig;
pub use contract::TradingAnalyticsApi;
pub use enums::{Direction, Period};
/// The enum helpers trait (`Direction::values()`, `Period::cases()` …), re-exported so hosts need no
/// extra dependency to call them.
pub use enums_for_rust_laravel::Helpers;
pub use error::{Result, TradingAnalyticsError};
pub use manager::TradingAnalyticsManager;
pub use metric::Metric;
pub use numeric::{Numeric, NumericValue};
/// The attribute a host's own [`TradingAnalyticsApi`] implementation needs.
pub use package_toolkit_for_rust_laravel::async_trait;
pub use provider::TradingAnalyticsServiceProvider;
pub use report::Report;
pub use time::TimeInput;
pub use trade::{DirectionInput, IntoTrade, NewTrade, Trade};

/// The package's API, as registered in the container.
///
/// # Errors
///
/// [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication) outside a running
/// application, or when the provider isn't registered.
pub async fn trading_analytics() -> laravel::Result<Inject<dyn TradingAnalyticsApi>> {
    package_toolkit_for_rust_laravel::app::resolve::<dyn TradingAnalyticsApi>().await
}
