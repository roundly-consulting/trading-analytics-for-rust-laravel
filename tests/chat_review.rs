//! The claude.ai chat review findings (2026-12-15), each failing on the code before its fix.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::time::tz::TimeZone;
use trading_analytics_for_rust_laravel::{
    Analytics, Direction, Metric, NewTrade, NumericValue, Trade, TradingAnalyticsConfig, TradingAnalyticsError,
};

fn trade(close: &str, day: u32) -> Trade {
    NewTrade::new(
        "BTC",
        "USD",
        "1",
        close,
        "1",
        Direction::Buy,
        format!("2026-01-0{day} 00:00:00").as_str(),
    )
    .close_time(format!("2026-01-0{day} 12:00:00").as_str())
    .build_in(&TimeZone::UTC)
    .unwrap()
}

#[test]
fn f1_a_source_error_keeps_its_status_and_type() {
    let source: Vec<Result<Trade, laravel::Error>> = vec![Err(laravel::Error::new(404, std::io::Error::other("gone")))];
    let error = Analytics::new().calculate(source).unwrap_err();
    let framework = error.into_framework();
    assert_eq!(framework.status().as_u16(), 404);
    assert!(framework.is::<std::io::Error>());
}

#[test]
fn f2_a_peak_below_the_work_scale_still_gives_a_percentage() {
    let report = Analytics::new()
        .scale(25)
        .only([Metric::MaxDrawdown])
        .calculate([trade("1.0000000000000000000001", 1), trade("0.5", 2)])
        .unwrap();
    let drawdown = report.max_drawdown.unwrap();
    assert_eq!(drawdown.value.to_string(), "0.5000000000000000000000000");
    assert_eq!(drawdown.percentage.to_string(), "500000000000000000000000.0000");
}

#[test]
fn f3_a_run_whose_step_failed_refuses_more_work() {
    let steps = Arc::new(AtomicUsize::new(0));
    let counter = steps.clone();
    let mut run = Analytics::new()
        .only([Metric::MaxDrawdown, Metric::Counts])
        .on_each_trade(move |step| {
            // The second trade's second metric fails, after its first metric ran.
            if counter.fetch_add(1, Ordering::SeqCst) == 3 {
                return Err(TradingAnalyticsError::DivisionByZero);
            }
            step.run_default()
        })
        .start()
        .unwrap();
    run.push(trade("2", 1)).unwrap();
    assert!(matches!(
        run.push(trade("1.5", 2)),
        Err(TradingAnalyticsError::DivisionByZero)
    ));
    assert!(matches!(
        run.push(trade("3", 3)),
        Err(TradingAnalyticsError::DivisionByZero)
    ));
    assert!(matches!(run.finish(), Err(TradingAnalyticsError::DivisionByZero)));
}

#[test]
fn f4_configured_refuses_an_unknown_timezone() {
    let config = TradingAnalyticsConfig {
        scale: None,
        win_rate_period: None,
        timezone: Some("Mars/Olympus".to_owned()),
    };
    assert!(matches!(
        Analytics::configured(&config),
        Err(TradingAnalyticsError::InvalidConfiguration(_))
    ));
}

#[test]
fn f5_powers_of_one_and_tiny_negative_powers_compute() {
    assert_eq!(
        NumericValue::of("1", 2).unwrap().pow(200_000).unwrap().to_string(),
        "1.00"
    );
    assert_eq!(
        NumericValue::of("-1", 2).unwrap().pow(100_001).unwrap().to_string(),
        "-1.00"
    );
    assert_eq!(
        NumericValue::of("-1", 2).unwrap().pow(100_000).unwrap().to_string(),
        "1.00"
    );
    assert_eq!(
        NumericValue::of("2", 10).unwrap().pow(-200_000).unwrap().to_string(),
        "0.0000000000"
    );
    // Still refused: a result past the digit bound.
    assert!(NumericValue::of("2", 2).unwrap().pow(400_000).is_err());
    assert!(NumericValue::of("0.5", 2).unwrap().pow(-400_000).is_err());
}

#[test]
fn f6_a_roi_scale_past_the_limit_does_not_overflow() {
    let roi = trade("2", 1).roi(true, false, Some(u32::MAX));
    assert!(roi.to_string().starts_with("1."));
}
