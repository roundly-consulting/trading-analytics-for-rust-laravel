# Changelog

All notable changes to `trading-analytics-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## 0.2.0 - 2026-12-17

### Changed

- Builds on Laravel Rust 0.4 (`laravel-rust = "0.4"`).

## 0.1.0 - 2026-12-16

### Changed

- Builds on Laravel Rust 0.3 (`laravel-rust = "0.3"`).

### Added

- The twenty metrics of `trading-analytics-for-laravel` 2.0: counts, wins, volume, value,
  commissions, realized and unrealized P&L, profit factor, cumulative returns, trading frequency,
  durations, streaks, expectancy, risk/reward, win rate by period, max drawdown, Sharpe and Sortino.
- `Analytics` engine with `only`/`except`, per-trade and after-trades hooks, `calculate`,
  `calculate_stream` and incremental runs; `Report` with PHP-identical `to_json`.
- Exact decimals on bcmath's rules (`NumericValue`), `Trade` with the PHP checks and messages,
  `IntoTrade` for host rows and models.
- `TRADING_ANALYTICS_SCALE`, `TRADING_ANALYTICS_WIN_RATE_PERIOD` and `TRADING_ANALYTICS_TIMEZONE`,
  checked at boot.
- `calculate_only_stream` on the API; public `for_pair` / `for_base_currency` /
  `for_quote_currency` readers on the by-currency results; `Helpers` and `async_trait`
  re-exported; `TradingAnalyticsError::InvalidPeriod` for a period that doesn't parse.

### Fixed

- `trading_analytics()` returns an error outside a running application instead of panicking.
- A ROI percentage past 10,000 integer digits is ×100 again, not the plain ROI.
- The risk-reward ratio reads 0 instead of failing the run when every loss is below one unit
  of the scale (as in PHP).
- Zone-less time text in a daylight-saving fold takes PHP's offset (the later one east of UTC).
- `into_framework` returns a host source's own error unchanged, so it keeps its status and type.
- The max-drawdown percentage divides at the peak's own scale when finer than 20 decimals, so a
  peak below 1e-20 no longer fails the run with a division by zero (as in PHP since `f0631dc`).
- A run whose metric step failed refuses later `push` and `finish` calls with that error instead of
  reporting half-updated figures.
- `Analytics::configured` refuses an unknown `TRADING_ANALYTICS_TIMEZONE` instead of using UTC.
- `NumericValue::pow` computes ±1 to any power and a negative power that truncates to zero
  (`2^-200000`) instead of refusing them as too large.
- `Trade::roi` caps its scale at 1000 instead of overflowing on a huge one.
