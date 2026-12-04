//! The PHP-generated goldens for the internals: bcmath, PHP's float handling and the numeric
//! value (`tests/goldens/contract/{bcmath,floats,numeric}.json`).

use serde_json::Value;

use crate::bcmath::{self, Dec, RootError};
use crate::calculators::{frequency_for_gap, seconds};
use crate::numeric::{Numeric, NumericValue};
use crate::time::TimeInput;
use crate::{TradingAnalyticsError, php};

fn golden(name: &str) -> Value {
    testing_for_rust_laravel::goldens::json(env!("CARGO_MANIFEST_DIR"), &format!("contract/{name}"))
}

fn list<'a>(value: &'a Value, key: &str) -> &'a Vec<Value> {
    value[key].as_array().unwrap_or_else(|| panic!("{key} is a list"))
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_else(|| panic!("{value} is a string"))
}

fn uint(value: &Value) -> u32 {
    u32::try_from(value.as_u64().unwrap()).unwrap()
}

fn float(bits: &Value) -> f64 {
    f64::from_bits(u64::from_str_radix(text(bits), 16).unwrap())
}

fn bits(value: f64) -> String {
    format!("{:016x}", value.to_bits())
}

/// PHP's exception class name for a Rust error.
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

/// Asserts a PHP outcome (`{value}` or `{error, message}`) against a Rust one.
#[track_caller]
fn assert_outcome(expected: &Value, actual: Result<Value, TradingAnalyticsError>, context: &str) {
    match (expected.get("error"), actual) {
        (None, Ok(value)) => assert_eq!(&expected["value"], &value, "{context}"),
        (Some(error), Err(actual)) => {
            let error = text(error);
            // PHP's engine throws its own DivisionByZeroError for a negative power of zero.
            let error = if error == "DivisionByZeroError" {
                "DivisionByZeroException"
            } else {
                error
            };
            assert_eq!(error, class(&actual), "{context}");
            if let Some(message) = expected.get("message") {
                assert_eq!(text(message), actual.to_string(), "{context}");
            }
        }
        (_, actual) => panic!("{context}: expected {expected}, got {actual:?}"),
    }
}

#[test]
fn nth_roots_match_php() {
    let golden = golden("bcmath.json");
    for case in list(&golden, "nth_root") {
        let input = text(&case["input"]);
        let n = case["n"].as_i64().unwrap();
        let scale = uint(&case["scale"]);
        let actual = bcmath::nth_root(&Dec::parse(input).unwrap(), n, scale)
            .map(|root| Value::String(root.to_bc_string(scale)))
            .map_err(|error| match error {
                RootError::Degree => TradingAnalyticsError::FractionalExponent {
                    exponent: n.to_string(),
                },
                RootError::Negative => TradingAnalyticsError::NonNumericValue {
                    value: input.to_owned(),
                },
            });
        assert_outcome(case, actual, &format!("nth_root({input}, {n}, {scale})"));
    }
}

#[test]
fn square_roots_match_php() {
    let golden = golden("bcmath.json");
    // The first 72 cases (18 values × 4 scales) read their value as a scale-40 numeric value
    // first; the rest are raw bcmath numbers.
    for (index, case) in list(&golden, "sqrt").iter().enumerate() {
        let input = text(&case["input"]);
        let scale = uint(&case["scale"]);
        let value = if index < 72 {
            crate::numeric::parse_text(input, 40).unwrap()
        } else {
            Dec::parse(input).unwrap()
        };
        let root = bcmath::sqrt(&value, scale);
        assert_eq!(text(&case["value"]), root.to_bc_string(scale), "sqrt({input}, {scale})");
    }
}

#[test]
fn exponents_and_shifts_match_php() {
    let golden = golden("bcmath.json");
    for case in list(&golden, "exponent") {
        let value = text(&case["value"]);
        assert_eq!(
            case["exponent"].as_i64().unwrap(),
            bcmath::exponent_of(value),
            "{value}"
        );
        assert_eq!(
            case["exponent"].as_i64().unwrap(),
            Dec::parse(value).unwrap().exponent(),
            "{value}"
        );
    }
    for case in list(&golden, "shift") {
        let value = text(&case["value"]);
        let places = case["places"].as_i64().unwrap();
        assert_eq!(
            text(&case["shifted"]),
            bcmath::shift_text(value, places),
            "{value} {places}"
        );
        let shifted = Dec::parse(value).unwrap().shift(places);
        assert_eq!(
            Dec::parse(text(&case["shifted"])).unwrap().normalized(),
            shifted.normalized(),
            "{value} {places}"
        );
    }
}

#[test]
fn floats_print_and_round_like_php() {
    let golden = golden("floats.json");
    for case in list(&golden, "to_string") {
        assert_eq!(
            text(&case["string"]),
            php::float_to_string(float(&case["bits"])),
            "{case}"
        );
    }
    for case in list(&golden, "round") {
        let rounded = php::round(float(&case["bits"]), 1);
        assert_eq!(text(&case["rounded"]), bits(rounded), "{case}");
        assert_eq!(text(&case["string"]), php::float_to_string(rounded), "{case}");
    }
}

#[test]
fn trading_frequencies_match_php() {
    let golden = golden("floats.json");
    for case in list(&golden, "frequency") {
        let rate = frequency_for_gap(float(&case["gap"])).map(|rate| rate.to_array());
        assert_outcome(
            &serde_json::json!({"value": case["frequency"]}),
            rate,
            &case.to_string(),
        );
    }
}

#[test]
fn trade_durations_match_carbon() {
    let golden = golden("floats.json");
    let utc = laravel::time::tz::TimeZone::UTC;
    for case in list(&golden, "durations") {
        let open = TimeInput::from(text(&case["open_time"])).resolve(&utc).unwrap();
        let close = TimeInput::from(text(&case["close_time"])).resolve(&utc).unwrap();
        let micros = close.timestamp().as_microsecond() - open.timestamp().as_microsecond();
        let duration = seconds(micros);
        assert_eq!(text(&case["seconds"]), bits(duration), "{case}");
        let value = NumericValue::at(&Numeric::Float(duration), 2).unwrap();
        assert_eq!(text(&case["value"]), value.to_raw_string(), "{case}");
    }
}

fn numeric(input: &Value) -> Numeric {
    match input {
        Value::String(text) => Numeric::Text(text.clone()),
        Value::Number(number) => Numeric::Int(number.as_i64().unwrap()),
        other => panic!("unexpected input {other}"),
    }
}

#[test]
fn numeric_values_construct_like_php() {
    let golden = golden("numeric.json");
    for key in ["construct", "integers"] {
        for case in list(&golden, key) {
            let scale = uint(&case["scale"]);
            let value =
                NumericValue::of(numeric(&case["input"]), scale).map(|value| Value::String(value.to_raw_string()));
            assert_outcome(case, value, &case.to_string());
        }
    }
    for case in list(&golden, "floats") {
        let scale = uint(&case["scale"]);
        let value = NumericValue::of(float(&case["bits"]), scale).map(|value| Value::String(value.to_raw_string()));
        assert_outcome(case, value, &case.to_string());
    }
}

fn outcome(result: Result<NumericValue, TradingAnalyticsError>) -> Value {
    match result {
        Ok(value) => serde_json::json!({"value": value.to_raw_string()}),
        Err(error) => serde_json::json!({"error": class(&error), "message": error.to_string()}),
    }
}

#[test]
fn arithmetic_matches_php() {
    let golden = golden("numeric.json");
    for case in list(&golden, "arithmetic") {
        let base = NumericValue::of(text(&case["base"]), uint(&case["scale"])).unwrap();
        let operand = text(&case["operand"]);
        let results = serde_json::json!({
            "add": outcome(base.add(operand)),
            "subtract": outcome(base.subtract(operand)),
            "multiply": outcome(base.multiply(operand)),
            "divide": outcome(base.divide(operand)),
        });
        assert_eq!(case["results"], results, "{case}");
        let comparisons = serde_json::json!({
            "isGreaterThan": base.is_greater_than(operand).unwrap(),
            "isLessThan": base.is_less_than(operand).unwrap(),
            "isGreaterThanOrEqualTo": base.is_greater_than_or_equal_to(operand).unwrap(),
            "isLessThanOrEqualTo": base.is_less_than_or_equal_to(operand).unwrap(),
            "equals": base.equals(operand).unwrap(),
        });
        assert_eq!(case["comparisons"], comparisons, "{case}");
    }
    for case in list(&golden, "powers") {
        let base = NumericValue::of(text(&case["base"]), uint(&case["scale"])).unwrap();
        let power = base
            .pow(text(&case["exponent"]))
            .map(|value| Value::String(value.to_raw_string()));
        assert_outcome(case, power, &case.to_string());
    }
}

#[test]
fn unary_operations_match_php() {
    let golden = golden("numeric.json");
    for case in list(&golden, "unary") {
        let value = NumericValue::of(text(&case["value"]), uint(&case["scale"])).unwrap();
        assert_eq!(text(&case["abs"]), value.abs().to_raw_string(), "{case}");
        for (scale, rounded) in case["round"].as_object().unwrap() {
            let rounded_value = value.round(scale.parse().unwrap()).unwrap();
            assert_eq!(text(rounded), rounded_value.to_raw_string(), "{case} round {scale}");
        }
        assert_eq!(case["is_zero"], value.is_zero(), "{case}");
        assert_eq!(case["is_non_zero"], value.is_non_zero(), "{case}");
        assert_eq!(case["is_positive_non_zero"], value.is_positive_non_zero(), "{case}");
        assert_eq!(case["to_int"], value.to_int(), "{case}");
        assert_eq!(text(&case["to_float"]), bits(value.to_float()), "{case}");
        for (scale, cloned) in case["clone_with_scale"].as_object().unwrap() {
            let cloned_value = value.with_scale(scale.parse().unwrap()).unwrap();
            assert_eq!(text(cloned), cloned_value.to_raw_string(), "{case} clone {scale}");
        }
    }
}

#[test]
fn formatting_matches_php() {
    let golden = golden("numeric.json");
    for case in list(&golden, "formatting") {
        let value = NumericValue::of("-12.5", 2)
            .unwrap()
            .with_prefix(text(&case["prefix"]))
            .with_suffix(text(&case["suffix"]));
        assert_eq!(text(&case["string"]), value.to_string(), "{case}");
        assert_eq!(case["array"], value.to_array(), "{case}");
        assert_eq!(text(&case["json"]), value.to_json(), "{case}");
        assert_eq!(text(&case["with_prefix"]), value.with_prefix("~").to_string(), "{case}");
        assert_eq!(text(&case["with_suffix"]), value.with_suffix("x").to_string(), "{case}");
    }
}

#[test]
fn the_change_flag_matches_php() {
    let golden = golden("numeric.json");
    let flags = &golden["was_changed"];
    let fresh = NumericValue::of("1", 2).unwrap();
    assert_eq!(flags["new"], fresh.was_changed());
    let mut set = fresh.clone();
    set.set(&NumericValue::of("2", 2).unwrap());
    assert_eq!(flags["after_set"], set.was_changed());
    let added = fresh.add("1").unwrap();
    assert_eq!(flags["after_add"], added.was_changed());
    assert_eq!(
        flags["immutable_add"],
        fresh.php_clone().add("1").unwrap().was_changed()
    );
    assert_eq!(flags["clone"], added.php_clone().was_changed());
}
