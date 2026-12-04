# Changelog

All notable changes to `trading-analytics-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## Unreleased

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
