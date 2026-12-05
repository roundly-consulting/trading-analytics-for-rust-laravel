//! Regressions from the wave-5a bug hunt and the docs pass, each failing on the code before its fix.

use laravel::time::tz::TimeZone;
use trading_analytics_for_rust_laravel::{
    Analytics, Direction, Helpers, Metric, NewTrade, Period, TimeInput, TradingAnalyticsError, async_trait,
};

#[test]
fn a_roi_percentage_is_always_times_a_hundred() {
    // A33: a ROI past the product bound used to skip the ×100 and print the plain ROI.
    let close = format!("1{}", "0".repeat(20_000));
    let trade = NewTrade::new(
        "BTC",
        "USD",
        "1",
        close.as_str(),
        "1",
        Direction::Buy,
        "2026-01-01 00:00:00",
    )
    .close_time("2026-01-02 00:00:00")
    .build_in(&TimeZone::UTC)
    .unwrap();
    let percentage = trade.roi(false, true, None).to_string();
    let integer = percentage.split('.').next().unwrap();
    assert_eq!(integer.len(), 20_002, "{}…", &percentage[..20]);
    assert!(integer.starts_with("9999"));
}

#[test]
fn losses_below_the_scale_read_a_zero_risk_reward_ratio() {
    // B7: the 0.001 loss is 0.00 at scale 2, which used to fail the run with a division by zero.
    let trades = [("110", "2026-01-01"), ("99.999", "2026-01-02")].map(|(close, day)| {
        NewTrade::new(
            "BTC",
            "USD",
            "100",
            close,
            "1",
            Direction::Buy,
            format!("{day} 10:00:00"),
        )
        .close_time(format!("{day} 11:00:00"))
        .build_in(&TimeZone::UTC)
        .unwrap()
    });
    let report = Analytics::new().scale(2).calculate(trades).unwrap();
    let ratio = report.risk_reward_ratio.unwrap();
    assert_eq!(ratio.value.to_string(), "0.0000");
    assert_eq!(ratio.average_win.to_string(), "10.00");
    assert_eq!(ratio.average_loss.to_string(), "0.00");
}

#[test]
fn a_time_in_a_dst_fold_resolves_as_php_does() {
    // B6: PHP takes the standard (later) offset east of UTC and the summer (earlier) one west of it.
    for (text, zone, unix) in [
        ("2024-10-27 02:30:00", "Europe/Bratislava", 1_729_992_600),
        ("2024-04-07 02:30:00", "Australia/Sydney", 1_712_421_000),
        ("2024-11-03 01:30:00", "America/New_York", 1_730_611_800),
        ("2024-03-31 02:30:00", "Europe/Bratislava", 1_711_848_600),
        ("2024-03-10 02:30:00", "America/New_York", 1_710_055_800),
    ] {
        let trade = NewTrade::new(
            "BTC",
            "USD",
            "1",
            "1",
            "1",
            Direction::Buy,
            TimeInput::Text(text.to_owned()),
        )
        .build_in(&TimeZone::get(zone).unwrap())
        .unwrap();
        assert_eq!(trade.open_time().timestamp().as_second(), unix, "{text} in {zone}");
    }
}

#[test]
fn an_unknown_period_names_the_period_not_a_setting() {
    let error = "yearly".parse::<Period>().unwrap_err();
    assert!(
        matches!(error, TradingAnalyticsError::InvalidPeriod { .. }),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "'yearly' is not a valid win-rate period; expected one of: daily, weekly, monthly."
    );
}

#[async_trait]
trait Probe {
    async fn probe(&self) -> usize;
}

#[async_trait]
impl Probe for Metric {
    async fn probe(&self) -> usize {
        Metric::ALL.len()
    }
}

#[tokio::test]
async fn the_enum_helpers_and_async_trait_come_with_the_crate() {
    assert_eq!(Direction::values().len(), 2);
    assert_eq!(Period::cases().len(), 3);
    assert_eq!(Metric::ProfitFactor.probe().await, 20);
}

#[test]
fn hooks_reach_the_figures_by_pair_and_currency() {
    let trade = NewTrade::new("BTC", "USD", "100", "110", "1", Direction::Buy, "2026-01-01 00:00:00")
        .close_time("2026-01-01 01:00:00")
        .build_in(&TimeZone::UTC)
        .unwrap();
    let mut report = Analytics::new().calculate([trade]).unwrap();
    let realized = report.realized_profit_and_loss.as_mut().unwrap();
    assert_eq!(realized.gross_profits.for_pair("BTC/USD").to_string(), "10.0000000000");
    assert_eq!(
        realized.gross_profits.for_base_currency("ETH").to_string(),
        "0.0000000000"
    );
    assert!(realized.gross_profits.per_base_currency.contains_key("ETH"));
    let volume = report.volume.as_mut().unwrap();
    assert_eq!(volume.for_quote_currency("USD").total.total.to_string(), "1.0000000000");
    assert_eq!(volume.for_pair("SOL/USD").total.count, 0);
    let counts = report.counts.as_mut().unwrap();
    assert_eq!(counts.for_base_currency("BTC").buy.to_string(), "1");
}
