<!-- roundly-hero:start -->
<p align="center">
  <a href="https://roundly-consulting.com/open-source/docs/trading-analytics-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=trading-analytics-for-rust-laravel">
    <img src="https://raw.githubusercontent.com/roundly-consulting/trading-analytics-for-rust-laravel/main/art/hero.png" alt="Trading Analytics for Rust Laravel — Roundly open source" width="100%">
  </a>
</p>
<!-- roundly-hero:end -->

<!-- roundly-badges:start -->
<p align="center">
  <a href="https://crates.io/crates/trading-analytics-for-rust-laravel"><img src="https://img.shields.io/crates/v/trading-analytics-for-rust-laravel?style=flat-square&label=release" alt="Latest release"></a>
  <a href="https://docs.rs/trading-analytics-for-rust-laravel"><img src="https://img.shields.io/docsrs/trading-analytics-for-rust-laravel?style=flat-square&label=docs.rs" alt="docs.rs"></a>
  <a href="https://github.com/roundly-consulting/trading-analytics-for-rust-laravel/actions/workflows/run-tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/trading-analytics-for-rust-laravel/run-tests.yml?branch=main&style=flat-square&label=tests" alt="Tests"></a>
  <a href="https://github.com/roundly-consulting/trading-analytics-for-rust-laravel/actions/workflows/lint.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/trading-analytics-for-rust-laravel/lint.yml?branch=main&style=flat-square&label=lint" alt="Lint"></a>
  <a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/donate-support%20our%20open%20source-F24E29?style=flat-square&logo=stripe&logoColor=white" alt="Donate"></a>
  <a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/patreon-become%20a%20patron-F96854?style=flat-square&logo=patreon&logoColor=white" alt="Patreon"></a>
  <a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=trading-analytics-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=flat-square&logo=bitcoin&logoColor=white" alt="Crypto"></a>
</p>
<!-- roundly-badges:end -->

# Trading Analytics for Rust Laravel

Trading performance analytics for Laravel Rust: P&L, returns, win rates, streaks, drawdown,
Sharpe and Sortino over your trades, per pair, currency and direction. Every figure is an exact
decimal, identical to the last digit to what the PHP package computes.

## Installation

Requires Rust 1.99 and Laravel Rust 0.4.

```bash
cargo add trading-analytics-for-rust-laravel
```

## Usage

Register the provider, then hand your trades to the helper:

```rust
use laravel::Application;
use trading_analytics_for_rust_laravel::{Direction, NewTrade, TradingAnalyticsServiceProvider, trading_analytics};

Application::configure().with_providers(|providers| {
    providers.add(TradingAnalyticsServiceProvider);
});

// Anywhere in a request, job or command:
let trades = vec![
    NewTrade::new("BTC", "USD", "40000", "44000", "0.5", Direction::Buy, "2026-01-05 09:30:00")
        .commission("12.5")
        .close_time("2026-01-06 15:00:00")
        .build()?,
    NewTrade::new("ETH", "USD", "2500", "2600", "4", Direction::Sell, "2026-01-07 11:00:00")
        .close_time("2026-01-08 10:00:00")
        .build()?,
];

let report = trading_analytics().await?.calculate(trades)?;

let realized = report.realized_profit_and_loss.as_ref().unwrap();
assert_eq!(realized.net.global.total.total.to_string(), "1587.5000000000");
assert_eq!(report.wins.as_ref().unwrap().win_ratio.global.total.to_string(), "0.50");
assert_eq!(report.profit_factor.as_ref().unwrap().total.to_string(), "5.00");

let json = report.to_json(); // the same bytes as the PHP package's toJson()
```

<!-- roundly-docs:start -->
## Documentation

The full documentation (configuration, every feature and its API, and testing) lives on our
website: **[roundly-consulting.com/open-source/docs/trading-analytics-for-rust-laravel](https://roundly-consulting.com/open-source/docs/trading-analytics-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=trading-analytics-for-rust-laravel)**

Release notes are in [CHANGELOG.md](CHANGELOG.md). To contribute, see the
[contributing guide](https://github.com/roundly-consulting/.github/blob/main/CONTRIBUTING.md).
<!-- roundly-docs:end -->

<!-- roundly-support:start -->
## Support our work

This crate is free and open source, built and maintained by
[Roundly Consulting](https://roundly-consulting.com/open-source?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=trading-analytics-for-rust-laravel).
If it saves you time, please consider supporting our open-source work — a one-time donation, a
monthly pledge on Patreon or a crypto donation helps fund maintenance, new features and new
packages.

<a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/Donate-Support%20Roundly%20open%20source-F24E29?style=for-the-badge&logo=stripe&logoColor=white" alt="Donate to Roundly open source"></a>
<a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/Patreon-Become%20a%20patron-F96854?style=for-the-badge&logo=patreon&logoColor=white" alt="Become a patron on Patreon"></a>
<a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=trading-analytics-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/Crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=for-the-badge&logo=bitcoin&logoColor=white" alt="Donate crypto: BTC, ETH, BNB or SOL"></a>
<!-- roundly-support:end -->

## License

The MIT License (MIT). See [LICENSE.md](LICENSE.md).
