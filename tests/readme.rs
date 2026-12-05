//! The README's usage example, run as written, and the provider's boot checks.

use laravel::testing::prelude::*;
use trading_analytics_for_rust_laravel::{
    Direction, Metric, NewTrade, Period, TradingAnalyticsConfig, TradingAnalyticsError,
    TradingAnalyticsServiceProvider, trading_analytics,
};

fn create() -> Application {
    testing_for_rust_laravel::app::configure(env!("CARGO_MANIFEST_DIR"), TradingAnalyticsServiceProvider).create()
}

fn create_weekly_at_four() -> Application {
    testing_for_rust_laravel::app::configure(env!("CARGO_MANIFEST_DIR"), TradingAnalyticsServiceProvider)
        .with_envs([
            ("TRADING_ANALYTICS_SCALE", "4"),
            ("TRADING_ANALYTICS_WIN_RATE_PERIOD", "weekly"),
            ("TRADING_ANALYTICS_TIMEZONE", "Europe/Bratislava"),
        ])
        .create()
}

#[laravel::test(app = create)]
async fn the_readme_example_works(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let trades = vec![
        NewTrade::new(
            "BTC",
            "USD",
            "40000",
            "44000",
            "0.5",
            Direction::Buy,
            "2026-01-05 09:30:00",
        )
        .commission("12.5")
        .close_time("2026-01-06 15:00:00")
        .build()?,
        NewTrade::new(
            "ETH",
            "USD",
            "2500",
            "2600",
            "4",
            Direction::Sell,
            "2026-01-07 11:00:00",
        )
        .close_time("2026-01-08 10:00:00")
        .build()?,
    ];

    let report = trading_analytics().await?.calculate(trades)?;

    let realized = report.realized_profit_and_loss.as_ref().unwrap();
    assert_eq!(realized.net.global.total.total.to_string(), "1587.5000000000");
    assert_eq!(report.wins.as_ref().unwrap().win_ratio.global.total.to_string(), "0.50");
    assert_eq!(report.profit_factor.as_ref().unwrap().total.to_string(), "5.00");
    assert!(report.to_json().starts_with(r#"{"counts":{"global":{"total":"2""#));
    Ok(())
}

#[laravel::test(app = create_weekly_at_four)]
async fn the_configuration_sets_the_engine(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = trading_analytics().await?;
    let trade = NewTrade::new("BTC", "USD", "100", "110", "1", Direction::Buy, "2026-01-04 23:30:00")
        .close_time("2026-01-05 01:00:00")
        .build()?;

    let report = api.calculate_only(vec![trade.clone()], &[Metric::WinRateByPeriod, Metric::TradingVolume])?;

    // Read in Bratislava, so the zone-less time is 22:30 UTC on a Sunday: ISO week 1.
    assert_eq!(trade.open_time().offset().seconds(), 3600);
    assert_eq!(
        report.win_rate_by_period.unwrap().rates.keys().collect::<Vec<_>>(),
        ["2026-W01"]
    );
    assert_eq!(report.volume.unwrap().global.total.total.to_string(), "1.0000");
    assert_eq!(api.metrics().len(), 20);
    Ok(())
}

#[laravel::test(app = create)]
async fn a_stream_reads_in_close_order(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let trades = [("2026-01-02 00:00:00", "110"), ("2026-01-01 00:00:00", "90")].map(|(close, price)| {
        NewTrade::new("BTC", "USD", "100", price, "1", Direction::Buy, "2025-12-31 00:00:00")
            .close_time(close)
            .build()
    });

    let ordered = trading_analytics()
        .await?
        .calculate_stream(Box::pin(laravel::stream::iter(vec![
            trades[1].clone(),
            trades[0].clone(),
        ])))
        .await?;
    assert_eq!(ordered.counts.unwrap().global.total.to_string(), "2");

    let error = trading_analytics()
        .await?
        .calculate_stream(Box::pin(laravel::stream::iter(trades.to_vec())))
        .await
        .unwrap_err();
    assert!(matches!(error, TradingAnalyticsError::OutOfOrder { .. }), "{error}");
    Ok(())
}

async fn boot_error(name: &str, value: &str) -> String {
    let app = testing_for_rust_laravel::app::configure(env!("CARGO_MANIFEST_DIR"), TradingAnalyticsServiceProvider)
        .with_envs([(name, value)])
        .create();
    app.boot().await.expect_err("booted").to_string()
}

#[tokio::test]
async fn invalid_settings_stop_the_boot() {
    for (name, value, message) in [
        (
            "TRADING_ANALYTICS_SCALE",
            "+8",
            "Configuration value [trading-analytics.scale] must be an integer, [+8] given.",
        ),
        (
            "TRADING_ANALYTICS_SCALE",
            "1001",
            "Configuration value [trading-analytics.scale] must be at most 1000, [1001] given.",
        ),
        (
            "TRADING_ANALYTICS_WIN_RATE_PERIOD",
            "yearly",
            "Configuration value [trading-analytics.win_rate_period] must be one of [daily, weekly, monthly], [yearly] given.",
        ),
        (
            "TRADING_ANALYTICS_TIMEZONE",
            "Mars/Olympus",
            "Configuration value [trading-analytics.timezone] must be a timezone name, [Mars/Olympus] given.",
        ),
    ] {
        let error = boot_error(name, value).await;
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn outside_an_application_the_defaults_apply() {
    let config = TradingAnalyticsConfig::current();
    assert_eq!(config.scale().unwrap(), 10);
    assert_eq!(config.win_rate_period().unwrap(), Period::Daily);
    assert_eq!(config.time_zone(), laravel::time::tz::TimeZone::UTC);
}

#[laravel::test(app = create)]
async fn a_stream_can_compute_only_some_metrics(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let trade = NewTrade::new("BTC", "USD", "100", "110", "1", Direction::Buy, "2026-01-01 00:00:00")
        .close_time("2026-01-01 01:00:00")
        .build();
    let report = trading_analytics()
        .await?
        .calculate_only_stream(Box::pin(laravel::stream::iter(vec![trade])), &[Metric::ProfitFactor])
        .await?;
    assert!(report.profit_factor.is_some());
    assert!(
        report.realized_profit_and_loss.is_some(),
        "a dependency of the profit factor"
    );
    assert!(report.streaks.is_none());
    Ok(())
}
