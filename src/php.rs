//! The few PHP runtime behaviours the reports depend on: the `(string)` float cast, `round()`,
//! `sprintf('%.NF')`, `json_encode()` and how a PHP array becomes JSON.

use num_bigint::BigInt;
use serde_json::{Map, Value};

/// A finite float's exact decimal expansion: its significant digits (no leading zeros) and the
/// position of the decimal point relative to them (`0.0123` is `("123", -1)`). `None` for zero.
fn exact_digits(value: f64) -> Option<(String, i64)> {
    if value == 0.0 || !value.is_finite() {
        return None;
    }
    let bits = value.abs().to_bits();
    let exponent_bits = i64::try_from((bits >> 52) & 0x7ff).unwrap_or(0);
    let fraction = bits & ((1u64 << 52) - 1);
    let (mantissa, exponent) = if exponent_bits == 0 {
        (fraction, -1074)
    } else {
        (fraction | (1u64 << 52), exponent_bits - 1075)
    };
    // value = mantissa × 2^exponent = digits × 10^-decimals.
    let (int, decimals) = if exponent >= 0 {
        (BigInt::from(mantissa) << usize::try_from(exponent).unwrap_or(0), 0)
    } else {
        let down = u32::try_from(-exponent).unwrap_or(0);
        (
            BigInt::from(mantissa) * num_traits::pow(BigInt::from(5u8), down as usize),
            i64::from(down),
        )
    };
    let digits = int.to_str_radix(10);
    let decpt = i64::try_from(digits.len()).unwrap_or(i64::MAX) - decimals;
    let trimmed = digits.trim_end_matches('0').to_owned();
    Some((trimmed, decpt))
}

/// Rounds a digit string to `keep` digits, half to even on an exact tie (`zend_dtoa`). Returns
/// the digits (trailing zeros dropped) and how far the point moved (1 when `999…` carried).
fn round_digits(digits: &str, keep: usize) -> (String, i64) {
    if digits.len() <= keep {
        return (digits.to_owned(), 0);
    }
    let (head, tail) = digits.split_at(keep);
    let first = tail.as_bytes()[0];
    let rest_non_zero = tail.bytes().skip(1).any(|byte| byte != b'0');
    let last_odd = head.bytes().last().is_some_and(|byte| (byte - b'0') % 2 == 1);
    let round_up = first > b'5' || (first == b'5' && (rest_non_zero || last_odd));
    if !round_up {
        return (head.trim_end_matches('0').to_owned(), 0);
    }
    let mut bytes = head.as_bytes().to_vec();
    let mut index = bytes.len();
    loop {
        if index == 0 {
            bytes.insert(0, b'1');
            let text = String::from_utf8(bytes).unwrap_or_default();
            return (text.trim_end_matches('0').to_owned(), 1);
        }
        index -= 1;
        if bytes[index] == b'9' {
            bytes[index] = b'0';
        } else {
            bytes[index] += 1;
            break;
        }
    }
    let text = String::from_utf8(bytes).unwrap_or_default();
    (text.trim_end_matches('0').to_owned(), 0)
}

/// PHP's `(string) $float` (`precision` = 14, `%.14G` through `php_gcvt`): `0.1`, `1.0E+25`,
/// `1.5E-7`, `-0`, `INF`, `NAN`.
pub fn float_to_string(value: f64) -> String {
    if value.is_nan() {
        return "NAN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "INF" } else { "-INF" }.to_owned();
    }
    let sign = if value.is_sign_negative() { "-" } else { "" };
    let Some((digits, decpt)) = exact_digits(value) else {
        return format!("{sign}0");
    };
    let (digits, carried) = round_digits(&digits, 14);
    let decpt = decpt + carried;

    if !(-3..=14).contains(&decpt) {
        let exponent = decpt - 1;
        let (first, rest) = digits.split_at(1);
        let rest = if rest.is_empty() { "0" } else { rest };
        let exponent_sign = if exponent < 0 { '-' } else { '+' };
        return format!("{sign}{first}.{rest}E{exponent_sign}{}", exponent.unsigned_abs());
    }
    if decpt <= 0 {
        let zeros = "0".repeat(usize::try_from(-decpt).unwrap_or(0));
        return format!("{sign}0.{zeros}{digits}");
    }
    let point = usize::try_from(decpt).unwrap_or(0);
    if digits.len() <= point {
        let zeros = "0".repeat(point - digits.len());
        format!("{sign}{digits}{zeros}")
    } else {
        let (integer, fraction) = digits.split_at(point);
        format!("{sign}{integer}.{fraction}")
    }
}

/// PHP's `sprintf('%.{decimals}F', $value)` for a finite, non-negative value (`php_fcvt`: the
/// exact binary value rounded half to even).
pub(crate) fn fixed(value: f64, decimals: u32) -> String {
    let places = decimals as usize;
    let zero = || {
        if places == 0 {
            "0".to_owned()
        } else {
            format!("0.{}", "0".repeat(places))
        }
    };
    let Some((digits, decpt)) = exact_digits(value) else {
        return zero();
    };
    let keep = decpt + i64::from(decimals);
    if keep < 0 {
        return zero();
    }
    // Round to `keep` digits; with none kept, a leading 0 takes the rounding.
    let (digits, decpt) = if keep == 0 {
        let (rounded, _) = round_digits(&format!("0{digits}"), 1);
        if rounded.is_empty() {
            return zero();
        }
        (rounded, decpt + 1)
    } else {
        let (rounded, carried) = round_digits(&digits, usize::try_from(keep).unwrap_or(usize::MAX));
        (rounded, decpt + carried)
    };
    // The kept digits as an integer count of 10^-decimals.
    let shift = decpt + i64::from(decimals) - i64::try_from(digits.len()).unwrap_or(0);
    let mut text = digits;
    text.push_str(&"0".repeat(usize::try_from(shift).unwrap_or(0)));
    if text.len() <= places {
        text = format!("{}{text}", "0".repeat(places + 1 - text.len()));
    }
    let (integer, fraction) = text.split_at(text.len() - places);
    if places == 0 {
        integer.to_owned()
    } else {
        format!("{integer}.{fraction}")
    }
}

/// PHP's `(int)` cast of a numeric string: an integer that fits is read as is; anything else is
/// read as a float, truncated toward zero, capped at the `i64` bounds, and `0` past a float's
/// range (`zend_dval_to_lval_cap`).
pub(crate) fn string_to_int(text: &str) -> i64 {
    if let Ok(value) = text.parse::<i64>() {
        return value;
    }
    let float: f64 = text.parse().unwrap_or(0.0);
    if !float.is_finite() {
        return 0;
    }
    #[allow(clippy::cast_precision_loss)] // 2^63 is exact as a float.
    let bound = i64::MAX as f64;
    if float >= bound {
        i64::MAX
    } else if float < -bound {
        i64::MIN
    } else {
        #[allow(clippy::cast_possible_truncation)] // In range: truncation toward zero is PHP's.
        let truncated = float as i64;
        truncated
    }
}

/// `pow(10.0, power)` with PHP's lookup table for 0–22.
fn intpow10(power: i32) -> f64 {
    if (0..=22).contains(&power) {
        // Exact powers of ten.
        let mut result = 1.0;
        for _ in 0..power {
            result *= 10.0;
        }
        result
    } else {
        10f64.powi(power)
    }
}

/// PHP's `round($value, $places)` (`PHP_ROUND_HALF_UP`, PHP 8.4+ `_php_math_round`).
pub fn round(value: f64, places: i32) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    let places = places.max(i32::MIN + 1);
    let exponent = intpow10(places.abs());
    let scaled = if places > 0 { value * exponent } else { value / exponent };
    let (mut integral, next) = if value >= 0.0 {
        let floor = scaled.floor();
        (floor, floor + 1.0)
    } else {
        let ceil = scaled.ceil();
        (ceil, ceil - 1.0)
    };
    let back = if places > 0 { next / exponent } else { next * exponent };
    #[allow(clippy::float_cmp)] // PHP compares exactly: the correction applies only to an exact hit.
    if back == value {
        integral = next;
    }
    if integral.abs() >= 1e16 {
        return value;
    }
    let edge = if places > 0 {
        ((integral + 0.5f64.copysign(integral)) / exponent).abs()
    } else {
        ((integral + 0.5f64.copysign(integral)) * exponent).abs()
    };
    if value.abs() >= edge {
        integral += 1.0f64.copysign(integral);
    }
    if places.abs() < 23 {
        if places > 0 {
            integral / exponent
        } else {
            integral * exponent
        }
    } else {
        let text = format!("{integral:15.6}e{}", -places);
        text.trim().parse().unwrap_or(value)
    }
}

/// A PHP array as JSON: `[]` when empty, a list when its keys are `0, 1, …` in order (PHP turns
/// the key `"0"` into the integer 0), an object otherwise.
pub(crate) fn array(entries: Vec<(String, Value)>) -> Value {
    let is_list = entries
        .iter()
        .enumerate()
        .all(|(index, (key, _))| *key == index.to_string());
    if is_list {
        return Value::Array(entries.into_iter().map(|(_, value)| value).collect());
    }
    let mut map = Map::with_capacity(entries.len());
    for (key, value) in entries {
        map.insert(key, value);
    }
    Value::Object(map)
}

/// PHP's `json_encode($value)` with the default flags: `/` and every non-ASCII character
/// escaped (`\/`, `é`), no spaces.
pub fn json_encode(value: &Value) -> String {
    let mut out = String::new();
    write_json(value, &mut out);
    out
}

fn write_json(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => out.push_str(&number.to_string()),
        Value::String(text) => write_string(text, out),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            for (index, (key, item)) in map.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_string(key, out);
                out.push(':');
                write_json(item, out);
            }
            out.push('}');
        }
    }
}

fn write_string(text: &str, out: &mut String) {
    use std::fmt::Write;

    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            character if u32::from(character) < 0x20 || u32::from(character) > 0x7f => {
                let mut units = [0u16; 2];
                for unit in character.encode_utf16(&mut units) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
            character => out.push(character),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_cast_like_php() {
        assert_eq!(float_to_string(0.1 + 0.2), "0.3");
        assert_eq!(float_to_string(1e25), "1.0E+25");
        assert_eq!(float_to_string(1.5e-7), "1.5E-7");
        assert_eq!(float_to_string(-0.0), "-0");
        assert_eq!(float_to_string(2f64.powi(-21)), "4.7683715820312E-7");
        assert_eq!(float_to_string(0.0001), "0.0001");
        assert_eq!(float_to_string(1e14), "1.0E+14");
    }

    #[test]
    fn fixed_decimals_round_half_to_even() {
        assert_eq!(fixed(1.5, 0), "2");
        assert_eq!(fixed(2.5, 0), "2");
        assert_eq!(fixed(0.125, 2), "0.12");
        assert_eq!(fixed(9.999, 2), "10.00");
        assert_eq!(fixed(1.0, 3), "1.000");
        assert_eq!(fixed(0.0004, 3), "0.000");
        assert_eq!(fixed(0.0006, 3), "0.001");
        assert_eq!(fixed(0.6, 0), "1");
        assert_eq!(fixed(123.456, 1), "123.5");
    }

    #[test]
    fn integer_casts_saturate() {
        assert_eq!(string_to_int("42"), 42);
        assert_eq!(string_to_int("+1001"), 1001);
        assert_eq!(string_to_int("-12.9"), -12);
        assert_eq!(string_to_int("9223372036854775808"), i64::MAX);
        assert_eq!(string_to_int("-9223372036854775809.0"), i64::MIN);
        assert_eq!(string_to_int(&"9".repeat(400)), 0);
    }

    #[test]
    fn round_matches_php() {
        assert!((round(2.25, 1) - 2.3).abs() < f64::EPSILON);
        assert!((round(0.285, 2) - 0.29).abs() < f64::EPSILON);
        assert!((round(-1.45, 1) + 1.5).abs() < f64::EPSILON);
    }

    #[test]
    fn arrays_follow_php_rules() {
        assert_eq!(array(vec![]), Value::Array(vec![]));
        assert!(array(vec![("0".into(), Value::Null), ("1".into(), Value::Null)]).is_array());
        assert!(array(vec![("1".into(), Value::Null)]).is_object());
        assert_eq!(
            json_encode(&Value::String("é/😀".into())),
            "\"\\u00e9\\/\\ud83d\\ude00\""
        );
    }
}
