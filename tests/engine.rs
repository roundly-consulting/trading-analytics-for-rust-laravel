//! The engine around the calculators: metric selection, hooks, incremental runs, and the bounds
//! that keep every accepted input from panicking or blowing up.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use laravel::time::tz::TimeZone;
use trading_analytics_for_rust_laravel::actions::CalculateAnalytics;
use trading_analytics_for_rust_laravel::{
    Analytics, Direction, Metric, NewTrade, NumericValue, Period, Trade, TradeStep, TradingAnalyticsError,
};

fn trade(open: &str, close: &str, closed_at: &str) -> Trade {
    NewTrade::new("BTC", "USD", open, close, "1", Direction::Buy, "2026-01-01 00:00:00")
        .close_time(closed_at)
        .build_in(&TimeZone::UTC)
        .unwrap()
}

#[test]
fn only_adds_the_metrics_a_figure_is_computed_from() {
    let analytics = Analytics::new().only([Metric::Expectancy, Metric::Counts]);
    assert_eq!(
        analytics.active_metrics(),
        [Metric::Counts, Metric::RealizedGrossProfitAndLoss, Metric::Expectancy]
    );

    let analytics = Analytics::new().except([Metric::RealizedGrossProfitAndLoss, Metric::Streaks]);
    assert!(analytics.active_metrics().contains(&Metric::RealizedGrossProfitAndLoss));
    assert!(!analytics.active_metrics().contains(&Metric::Streaks));
    assert_eq!(analytics.active_metrics().len(), 19);
}

#[test]
fn metric_names_round_trip() {
    for metric in Metric::ALL {
        assert_eq!(metric.name().parse::<Metric>().unwrap(), metric);
        assert_eq!(metric.to_string(), metric.name());
    }
    let error = "Nope".parse::<Metric>().unwrap_err();
    assert_eq!(
        error.to_string(),
        "The metric [Nope] is not a valid analytics calculator."
    );
}

#[test]
fn a_hook_replaces_and_can_still_run_the_step() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    let report = Analytics::new()
        .only([Metric::Counts, Metric::TradingVolume])
        .on_each_trade(move |step| {
            log.lock().unwrap().push((step.metric(), step.trade().pair()));
            assert!(step.report().counts.is_some());
            // Counts run as usual; the volume step is skipped.
            if step.metric() == Metric::Counts {
                step.run_default()?;
            } else {
                step.report_mut().volume = None;
            }
            Ok(())
        })
        .after_trades(|step| {
            if step.metric() == Metric::Counts {
                let counts = step.report_mut().counts.as_mut().unwrap();
                counts.global.total = NumericValue::of("42", 0)?;
                assert!(step.report().counts.is_some());
                return Ok(());
            }
            step.run_default()
        })
        .calculate([trade("100", "110", "2026-01-02 00:00:00")])
        .unwrap();

    assert_eq!(
        *seen.lock().unwrap(),
        [
            (Metric::Counts, "BTC/USD".to_owned()),
            (Metric::TradingVolume, "BTC/USD".to_owned())
        ]
    );
    assert_eq!(report.counts.unwrap().global.total.to_string(), "42");
    assert!(report.volume.is_none());
}

#[test]
fn a_hook_error_stops_the_run() {
    let error = Analytics::new()
        .on_each_trade(|_| Err(TradingAnalyticsError::DivisionByZero))
        .calculate([trade("1", "1", "2026-01-02 00:00:00")])
        .unwrap_err();
    assert!(matches!(error, TradingAnalyticsError::DivisionByZero));
    let error = Analytics::new()
        .after_trades(|_| Err(TradingAnalyticsError::DivisionByZero))
        .calculate(Vec::<Trade>::new())
        .unwrap_err();
    assert!(matches!(error, TradingAnalyticsError::DivisionByZero));
}

#[test]
fn a_run_takes_trades_one_at_a_time() {
    let mut run = Analytics::new().only([Metric::Counts]).start().unwrap();
    run.push(trade("100", "110", "2026-01-02 00:00:00")).unwrap();
    let second = trade("100", "90", "2026-01-03 00:00:00");
    run.push(&second).unwrap();
    assert!(second.is_realized());
    assert_eq!(run.report().counts.as_ref().unwrap().global.total.to_string(), "2");
    assert!(format!("{run:?}").starts_with("Run"));
    let report = run.finish().unwrap();
    assert_eq!(report.counts.unwrap().global.buy.to_string(), "2");
}

#[test]
fn rows_and_results_feed_the_engine() {
    let row = serde_json::json!({
        "base_currency": "BTC", "quote_currency": "USD", "open_price": "100", "close_price": "120",
        "size": "2", "direction": "sell", "open_time": "2026-01-01 00:00:00",
    });
    let failing: Result<Trade, TradingAnalyticsError> = Err(TradingAnalyticsError::CloseBeforeOpen);
    let report = Analytics::new()
        .only([Metric::Counts])
        .calculate([row.clone()])
        .unwrap();
    assert_eq!(report.counts.unwrap().global.sell.to_string(), "1");
    assert!(Analytics::new().calculate([&row]).is_ok());
    assert!(matches!(
        Analytics::new().calculate([failing]).unwrap_err(),
        TradingAnalyticsError::CloseBeforeOpen
    ));
}

#[test]
fn order_matters_only_to_order_dependent_metrics() {
    let late = trade("100", "110", "2026-01-03 00:00:00");
    let early = trade("100", "90", "2026-01-02 00:00:00");
    assert!(
        Analytics::new()
            .only([Metric::Counts, Metric::Wins])
            .calculate([late.clone(), early.clone()])
            .is_ok()
    );
    let error = Analytics::new()
        .only([Metric::MaxDrawdown])
        .calculate([late, early])
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "Trade analytics follow the order trades close in, but a trade closed at [2026-01-02 00:00:00] arrived \
         after one closed at [2026-01-03 00:00:00]. Order the source by close time, e.g. \
         ->orderBy('close_time')->orderBy('id'), or sort the collection with ->sortBy('close_time')."
    );
}

#[test]
fn settings_out_of_bounds_are_refused() {
    let error = Analytics::new().scale(1001).start().unwrap_err();
    assert_eq!(error.to_string(), "The scale [1001] must be between 0 and 1000.");
    let error = Analytics::new().risk_free_rate("abc").start().unwrap_err();
    assert!(matches!(error, TradingAnalyticsError::NonNumericValue { .. }));
    let rate = NumericValue::of("0.01", 4).unwrap();
    let report = Analytics::new()
        .only([Metric::RiskAdjustedReturns])
        .risk_free_rate(&rate)
        .calculate(Vec::<Trade>::new())
        .unwrap();
    assert_eq!(
        report.risk_adjusted_returns.unwrap().risk_free_rate.to_raw_string(),
        "0.0100"
    );
}

#[test]
fn the_builder_prints_its_settings() {
    let analytics = Analytics::default()
        .win_rate_period(Period::Monthly)
        .timezone(TimeZone::get("Europe/Bratislava").unwrap())
        .on_each_trade(|step: &mut TradeStep<'_>| step.run_default());
    let debug = format!("{analytics:?}");
    assert!(
        debug.contains("Monthly") && debug.contains("on_each_trade: true"),
        "{debug}"
    );
}

#[test]
fn the_action_runs_an_engine() {
    let report = CalculateAnalytics::new()
        .execute(
            Analytics::new().only([Metric::Counts]),
            vec![trade("1", "2", "2026-01-02 00:00:00")],
        )
        .unwrap();
    assert_eq!(report.counts.unwrap().global.total.to_string(), "1");
}

#[test]
fn values_that_are_not_finite_numbers_are_refused() {
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let error = NumericValue::of(value, 2).unwrap_err();
        assert!(
            matches!(error, TradingAnalyticsError::NonNumericValue { .. }),
            "{error}"
        );
    }
    let error = NewTrade::new("BTC", "USD", f64::NAN, "1", "1", Direction::Buy, "2026-01-01")
        .build_in(&TimeZone::UTC)
        .unwrap_err();
    assert!(
        matches!(error, TradingAnalyticsError::NonNumericValue { .. }),
        "{error}"
    );
}

#[test]
fn oversized_input_is_refused_before_any_arithmetic() {
    let long = "9".repeat(100_001);
    assert!(matches!(
        NumericValue::of(long.as_str(), 2).unwrap_err(),
        TradingAnalyticsError::InputTooLong { length: 100_001 }
    ));
    assert!(matches!(
        NumericValue::of("1e1001", 2).unwrap_err(),
        TradingAnalyticsError::OutOfRange { .. }
    ));
    let huge = NumericValue::of("1e1000", 0).unwrap();
    assert!(matches!(
        huge.pow("1000").unwrap_err(),
        TradingAnalyticsError::ResultTooLarge { .. }
    ));
    let mut product = huge.clone();
    for _ in 0..20 {
        match product.multiply(&huge) {
            Ok(next) => product = next,
            Err(error) => {
                assert!(matches!(error, TradingAnalyticsError::ResultTooLarge { .. }), "{error}");
                return;
            }
        }
    }
    panic!("the product never grew too large");
}

#[test]
fn extreme_trades_compute_without_panicking() {
    let started = Instant::now();
    let trades: Vec<Trade> = (0..400)
        .map(|index| {
            let (open, close) = match index % 4 {
                0 => ("0.0000000001", "1e300"),
                1 => ("1e300", "0"),
                2 => ("1e-1000", "1e1000"),
                _ => ("99999999999999999999", "99999999999999999998.9999999999"),
            };
            NewTrade::new("A", "B", open, close, "1e10", Direction::Sell, "2026-01-01 00:00:00")
                .close_time(format!("2026-01-01 00:{:02}:{:02}", index / 60, index % 60))
                .build_in(&TimeZone::UTC)
                .unwrap()
        })
        .collect();
    let report = Analytics::new().scale(20).calculate(trades);
    match report {
        Ok(report) => assert!(report.to_json().starts_with("{\"counts\"")),
        Err(error) => assert!(matches!(error, TradingAnalyticsError::ResultTooLarge { .. }), "{error}"),
    }
    assert!(started.elapsed().as_secs() < 60, "took {:?}", started.elapsed());
}

#[test]
fn a_long_run_stays_fast() {
    let started = Instant::now();
    let trades = (0..5_000).map(|index| {
        let close = if index % 3 == 0 { "95.5" } else { "104.25" };
        NewTrade::new("BTC", "USD", "100", close, "0.5", Direction::Buy, "2026-01-01 00:00:00")
            .commission("0.1")
            .close_time(format!("2026-01-{:02} 00:00:00", 2 + index / 1000))
    });
    let report = Analytics::new().calculate(trades).unwrap();
    assert_eq!(report.counts.unwrap().global.total.to_string(), "5000");
    assert!(started.elapsed().as_secs() < 60, "took {:?}", started.elapsed());
}
