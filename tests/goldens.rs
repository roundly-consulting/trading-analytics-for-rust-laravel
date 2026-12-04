//! The PHP twin's contract fixtures: trades, win-rate buckets, full reports and the settings,
//! byte for byte.

use laravel::time::tz::TimeZone;
use serde_json::Value;
use trading_analytics_for_rust_laravel::{
    Analytics, Metric, Period, TimeInput, Trade, TradingAnalyticsConfig, TradingAnalyticsError,
};

const DIR: &str = env!("CARGO_MANIFEST_DIR");

fn golden(name: &str) -> Value {
    testing_for_rust_laravel::goldens::json(DIR, &format!("contract/{name}"))
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_else(|| panic!("{value} is a string"))
}

/// PHP's exception class for a Rust error.
fn class(error: &TradingAnalyticsError) -> &'static str {
    match error {
        TradingAnalyticsError::NonNumericValue { .. }
        | TradingAnalyticsError::OutOfRange { .. }
        | TradingAnalyticsError::FractionalExponent { .. } => "InvalidNumericOperationException",
        TradingAnalyticsError::DivisionByZero => "DivisionByZeroException",
        TradingAnalyticsError::InvalidConfiguration(_) => "InvalidConfigurationException",
        TradingAnalyticsError::OutOfOrder { .. } => "UnorderedTradeSourceException",
        TradingAnalyticsError::InvalidTime { .. } => "InvalidFormatException",
        _ => "InvalidTradeException",
    }
}

#[track_caller]
fn assert_outcome(expected: &Value, actual: Result<Value, TradingAnalyticsError>, context: &str) {
    match (expected.get("error"), actual) {
        (None, Ok(value)) => assert!(
            expected["value"] == value,
            "{context}: expected {}\ngot {value}",
            expected["value"]
        ),
        (Some(error), Err(actual)) => {
            assert_eq!(text(error), class(&actual), "{context}");
            if let Some(message) = expected.get("message") {
                assert_eq!(text(message), actual.to_string(), "{context}");
            }
        }
        (_, actual) => panic!("{context}: expected {expected}, got {actual:?}"),
    }
}

#[test]
fn trades_read_and_print_like_php() {
    let golden = golden("trades.json");
    for case in golden["trades"].as_array().unwrap() {
        let trade = Trade::from_row(&case["row"], &TimeZone::UTC).map(|trade| Value::String(trade.to_json()));
        assert_outcome(case, trade, text(&case["name"]));
    }
}

#[test]
fn returns_match_php_at_every_scale() {
    let golden = golden("trades.json");
    for case in golden["returns"].as_array().unwrap() {
        let trade = Trade::from_row(&case["row"], &TimeZone::UTC).unwrap();
        for result in case["results"].as_array().unwrap() {
            let scale = result["scale"].as_u64().map(|scale| u32::try_from(scale).unwrap());
            let net = result["net"].as_bool().unwrap();
            let percentage = result["percentage"].as_bool().unwrap();
            let roi = trade.roi(net, percentage, scale);
            assert_eq!(text(&result["roi"]), roi.to_raw_string(), "{} {result}", case["name"]);
        }
    }
}

#[test]
fn win_rate_buckets_match_php() {
    let golden = golden("periods.json");
    for case in golden["buckets"].as_array().unwrap() {
        let moment = TimeInput::from(text(&case["moment"]));
        let zone = TimeZone::get(text(&case["timezone"])).unwrap();
        let Ok(moment) = trading_analytics_for_rust_laravel::NewTrade::new("A", "B", "1", "1", "1", "buy", moment)
            .build_in(&TimeZone::UTC)
        else {
            panic!("{case}");
        };
        let timestamp = moment.open_time().timestamp();
        for (key, period) in [
            ("daily", Period::Daily),
            ("weekly", Period::Weekly),
            ("monthly", Period::Monthly),
        ] {
            assert_eq!(text(&case[key]), period.bucket_for(timestamp, &zone), "{case}");
        }
    }
}

fn metrics(names: &Value) -> Vec<Metric> {
    names
        .as_array()
        .unwrap()
        .iter()
        .map(|name| text(name).parse().unwrap())
        .collect()
}

#[test]
fn reports_match_php_byte_for_byte() {
    let golden = golden("analytics.json");
    assert_eq!(
        golden["metrics"],
        Value::from(Metric::ALL.iter().map(|metric| metric.name()).collect::<Vec<_>>())
    );
    for case in golden["cases"].as_array().unwrap() {
        let name = text(&case["name"]);
        let options = &case["options"];
        let zone = options
            .get("timezone")
            .map_or(TimeZone::UTC, |zone| TimeZone::get(text(zone)).unwrap());
        let mut analytics = Analytics::new().timezone(zone);
        if let Some(scale) = options.get("scale") {
            analytics = analytics.scale(u32::try_from(scale.as_u64().unwrap()).unwrap());
        }
        if let Some(period) = options.get("period") {
            analytics = analytics.win_rate_period(text(period).parse().unwrap());
        }
        if let Some(only) = options.get("only") {
            analytics = analytics.only(metrics(only));
        }
        if let Some(except) = options.get("except") {
            analytics = analytics.except(metrics(except));
        }
        if let Some(rate) = options.get("risk_free_rate") {
            analytics = analytics.risk_free_rate(text(rate));
        }
        let rows = golden["datasets"][text(&case["dataset"])].as_array().unwrap();
        let report = analytics.calculate(rows).map(|report| Value::String(report.to_json()));
        assert_outcome(case, report, name);
    }
}

#[test]
fn the_risk_free_rate_reads_at_ten_decimals() {
    let golden = golden("analytics.json");
    let report = Analytics::new()
        .only([Metric::RiskAdjustedReturns])
        .risk_free_rate("0.0005")
        .calculate(Vec::<Trade>::new())
        .unwrap();
    assert_eq!(
        text(&golden["risk_free_rate"]),
        report.risk_adjusted_returns.unwrap().risk_free_rate.to_raw_string()
    );
}

#[test]
fn settings_read_like_php() {
    let golden = golden("config.json");
    for case in golden["scale"].as_array().unwrap() {
        let input = match &case["input"] {
            Value::Null => None,
            Value::String(text) => Some(text.clone()),
            // An environment variable is text: an integer reads as its digits; a float or a bool
            // can't be set.
            // (`10.0` was a PHP float; JSON prints it as `10`.)
            Value::Number(number) if !case["message"].as_str().is_some_and(|message| message.contains(".0]")) => {
                Some(number.to_string())
            }
            _ => continue,
        };
        let config = TradingAnalyticsConfig {
            scale: input,
            win_rate_period: None,
            timezone: None,
        };
        assert_outcome(case, config.scale().map(Value::from), &case.to_string());
    }
    for case in golden["win_rate_period"].as_array().unwrap() {
        let config = TradingAnalyticsConfig {
            scale: None,
            win_rate_period: case["input"].as_str().map(str::to_owned),
            timezone: None,
        };
        let period = config.win_rate_period().map(|period| Value::from(period.as_str()));
        assert_outcome(case, period, &case.to_string());
    }
}
