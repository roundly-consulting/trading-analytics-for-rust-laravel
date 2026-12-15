//! [`NumericValue`]: an exact decimal at a fixed scale (the PHP `NumericValueAsString`).

use std::cmp::Ordering;
use std::fmt;

use num_bigint::BigInt;
use serde::{Serialize, Serializer};
use serde_json::{Value, json};

use crate::bcmath::{Dec, pow10};
use crate::error::{Result, TradingAnalyticsError};
use crate::php;

/// The largest exponent `1e…` input is expanded for: far past any amount, yet bounded.
pub const MAX_EXPONENT: i64 = 1000;

/// The most decimals a value may be built with ([`NumericValue::of`], [`crate::Analytics::scale`]).
pub const MAX_SCALE: u32 = 1000;

/// The longest numeric text accepted, in bytes: it keeps parsing linear-ish in practice.
pub const MAX_INPUT_LENGTH: usize = 100_000;

/// The most integer digits a product or power may grow to before the run stops: a compounded
/// return over a long run of extreme trades would otherwise grow without bound.
pub const MAX_INTEGER_DIGITS: u64 = 10_000;

/// A number a [`NumericValue`] reads: text (`"12.50"`, `" 1e-3 "`), an integer, a float or
/// another value.
#[derive(Debug, Clone, PartialEq)]
pub enum Numeric {
    /// Numeric text: an optional sign, digits with an optional fraction, an optional exponent,
    /// padded with whitespace or not.
    Text(String),
    /// An integer.
    Int(i64),
    /// A float, read as PHP casts it to a string (14 significant digits).
    Float(f64),
    /// Another value, read at its own scale.
    Value(NumericValue),
}

impl From<&str> for Numeric {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for Numeric {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<&String> for Numeric {
    fn from(value: &String) -> Self {
        Self::Text(value.clone())
    }
}

impl From<i64> for Numeric {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<i32> for Numeric {
    fn from(value: i32) -> Self {
        Self::Int(i64::from(value))
    }
}

impl From<u32> for Numeric {
    fn from(value: u32) -> Self {
        Self::Int(i64::from(value))
    }
}

impl From<f64> for Numeric {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<NumericValue> for Numeric {
    fn from(value: NumericValue) -> Self {
        Self::Value(value)
    }
}

impl From<&NumericValue> for Numeric {
    fn from(value: &NumericValue) -> Self {
        Self::Value(value.clone())
    }
}

impl Numeric {
    /// The input as PHP's `(string)` cast reads it.
    fn text(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Int(value) => value.to_string(),
            Self::Float(value) => php::float_to_string(*value),
            Self::Value(value) => value.to_raw_string(),
        }
    }

    /// The input read at `scale` decimals, truncated toward zero.
    pub(crate) fn read(&self, scale: u32) -> Result<Dec> {
        match self {
            Self::Value(value) => Ok(value.value.at(scale)),
            Self::Int(value) => Ok(Dec::from_i64(*value).at(scale)),
            Self::Float(value) if !value.is_finite() => Err(TradingAnalyticsError::NonNumericValue {
                value: php::float_to_string(*value),
            }),
            _ => parse_text(&self.text(), scale),
        }
    }
}

/// Reads numeric text as `NumericValueAsString::value()` does: trims PHP's whitespace, checks
/// `is_numeric`, expands an exponent and truncates to `scale`.
pub(crate) fn parse_text(text: &str, scale: u32) -> Result<Dec> {
    if text.len() > MAX_INPUT_LENGTH {
        return Err(TradingAnalyticsError::InputTooLong { length: text.len() });
    }
    let trimmed = text.trim_matches([' ', '\t', '\n', '\r', '\u{b}', '\u{c}']);
    let Some(parts) = numeric_parts(trimmed) else {
        return Err(TradingAnalyticsError::NonNumericValue { value: text.to_owned() });
    };
    let expanded = expand(trimmed, &parts, scale)?;
    Dec::parse(&expanded)
        .map(|value| value.at(scale))
        .ok_or_else(|| TradingAnalyticsError::NonNumericValue { value: text.to_owned() })
}

/// The pieces of a string PHP's `is_numeric` accepts (once trimmed).
struct Parts<'a> {
    negative: bool,
    integer: &'a str,
    fraction: &'a str,
    exponent: Option<&'a str>,
}

fn numeric_parts(text: &str) -> Option<Parts<'_>> {
    let (negative, rest) = match text.as_bytes().first()? {
        b'-' => (true, &text[1..]),
        b'+' => (false, &text[1..]),
        _ => (false, text),
    };
    let mantissa_end = rest.find(['e', 'E']).unwrap_or(rest.len());
    let (mantissa, exponent) = rest.split_at(mantissa_end);
    let (integer, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(integer) || !digits(fraction) || (integer.is_empty() && fraction.is_empty()) {
        return None;
    }
    let exponent = if exponent.is_empty() {
        None
    } else {
        let body = &exponent[1..];
        let unsigned = body.strip_prefix(['+', '-']).unwrap_or(body);
        if unsigned.is_empty() || !digits(unsigned) {
            return None;
        }
        Some(body)
    };
    Some(Parts {
        negative,
        integer,
        fraction,
        exponent,
    })
}

/// Rewrites `1.5e-3` as `0.0015` by moving the point in the digit string, refusing exponents
/// above [`MAX_EXPONENT`] (`expandExponent`).
fn expand(trimmed: &str, parts: &Parts<'_>, scale: u32) -> Result<String> {
    let Some(exponent) = parts.exponent else {
        return Ok(trimmed.to_owned());
    };
    let exponent = php::string_to_int(exponent);
    if exponent > MAX_EXPONENT {
        return Err(TradingAnalyticsError::OutOfRange {
            value: trimmed.to_owned(),
        });
    }
    let sign = if parts.negative { "-" } else { "" };
    let digits = format!("{}{}", parts.integer, parts.fraction);
    let point = i128::from(i64::try_from(parts.integer.len()).unwrap_or(i64::MAX)) + i128::from(exponent);
    if point < -i128::from(scale) {
        return Ok("0".to_owned());
    }
    let length = i128::try_from(digits.len()).unwrap_or(i128::MAX);
    let zeros = |count: i128| "0".repeat(usize::try_from(count).unwrap_or(0));
    Ok(if point <= 0 {
        format!("{sign}0.{}{digits}", zeros(-point))
    } else if point >= length {
        format!("{sign}{digits}{}", zeros(point - length))
    } else {
        let split = usize::try_from(point).unwrap_or(0);
        format!("{sign}{}.{}", &digits[..split], &digits[split..])
    })
}

/// An exact decimal at a fixed number of decimals, with an optional display prefix and suffix
/// (the PHP `NumericValueAsString`).
///
/// Every operation runs on bcmath's rules: the exact result truncated toward zero to the value's
/// scale, printed with exactly that many decimals. Operations return a new value; the original
/// never changes.
///
/// ```
/// use trading_analytics_for_rust_laravel::NumericValue;
///
/// let price = NumericValue::of("12.5", 2)?;
/// assert_eq!(price.multiply(3)?.to_string(), "37.50");
/// assert_eq!(price.divide(3)?.to_string(), "4.16");
/// assert_eq!(price.with_suffix("USD").to_string(), "12.50 USD");
/// # Ok::<(), trading_analytics_for_rust_laravel::TradingAnalyticsError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumericValue {
    pub(crate) value: Dec,
    prefix: String,
    suffix: String,
    changed: bool,
}

impl NumericValue {
    /// The value at `scale` decimals (truncated toward zero), without prefix or suffix.
    ///
    /// # Errors
    ///
    /// [`TradingAnalyticsError::NonNumericValue`] for text that isn't a number (or a NaN/INF
    /// float), [`TradingAnalyticsError::OutOfRange`] for an exponent above 1000,
    /// [`TradingAnalyticsError::InvalidScale`] for a scale above [`MAX_SCALE`].
    pub fn of(value: impl Into<Numeric>, scale: u32) -> Result<Self> {
        check_scale(scale)?;
        Self::at(&value.into(), scale)
    }

    /// Zero at `scale` decimals.
    ///
    /// # Errors
    ///
    /// [`TradingAnalyticsError::InvalidScale`] for a scale above [`MAX_SCALE`].
    pub fn zero(scale: u32) -> Result<Self> {
        check_scale(scale)?;
        Ok(Self::zero_at(scale))
    }

    /// The value at any scale (the package's own, unbounded constructor).
    pub(crate) fn at(value: &Numeric, scale: u32) -> Result<Self> {
        Ok(Self::from_dec(value.read(scale)?))
    }

    pub(crate) fn zero_at(scale: u32) -> Self {
        Self::from_dec(Dec::zero().at(scale))
    }

    pub(crate) fn from_dec(value: Dec) -> Self {
        Self {
            value,
            prefix: String::new(),
            suffix: String::new(),
            changed: false,
        }
    }

    /// An integer at `scale` decimals.
    pub(crate) fn int(value: i64, scale: u32) -> Self {
        Self::from_dec(Dec::from_i64(value).at(scale))
    }

    /// The decimals the value keeps.
    pub fn scale(&self) -> u32 {
        self.value.scale
    }

    /// The display prefix (`""` when none).
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// The display suffix (`""` when none).
    pub fn suffix(&self) -> &str {
        &self.suffix
    }

    /// The value with `prefix` shown before it.
    #[must_use]
    pub fn with_prefix(&self, prefix: impl Into<String>) -> Self {
        Self {
            prefix: prefix.into(),
            ..self.clone()
        }
    }

    /// The value with `suffix` shown after it.
    #[must_use]
    pub fn with_suffix(&self, suffix: impl Into<String>) -> Self {
        Self {
            suffix: suffix.into(),
            ..self.clone()
        }
    }

    /// The value at another scale: truncated toward zero, or padded with zeros.
    ///
    /// # Errors
    ///
    /// [`TradingAnalyticsError::InvalidScale`] for a scale above [`MAX_SCALE`].
    pub fn with_scale(&self, scale: u32) -> Result<Self> {
        check_scale(scale)?;
        Ok(self.clone_with_scale(scale))
    }

    /// Whether an arithmetic operation produced this value.
    pub fn was_changed(&self) -> bool {
        self.changed
    }

    /// `self + value`.
    ///
    /// # Errors
    ///
    /// When `value` isn't a number (see [`NumericValue::of`]).
    pub fn add(&self, value: impl Into<Numeric>) -> Result<Self> {
        let operand = value.into().read(self.scale())?;
        Ok(self.changed_to(self.value.add(&operand, self.scale())))
    }

    /// `self - value`.
    ///
    /// # Errors
    ///
    /// When `value` isn't a number (see [`NumericValue::of`]).
    pub fn subtract(&self, value: impl Into<Numeric>) -> Result<Self> {
        let operand = value.into().read(self.scale())?;
        Ok(self.changed_to(self.value.sub(&operand, self.scale())))
    }

    /// `self × value`.
    ///
    /// # Errors
    ///
    /// When `value` isn't a number (see [`NumericValue::of`]), or the product outgrows
    /// [`MAX_INTEGER_DIGITS`].
    pub fn multiply(&self, value: impl Into<Numeric>) -> Result<Self> {
        let operand = value.into().read(self.scale())?;
        Ok(self.changed_to(bounded(self.value.mul(&operand, self.scale()))?))
    }

    /// `self ÷ value`.
    ///
    /// # Errors
    ///
    /// [`TradingAnalyticsError::DivisionByZero`] when `value` is zero at this scale, or when
    /// `value` isn't a number.
    pub fn divide(&self, value: impl Into<Numeric>) -> Result<Self> {
        let divisor = value.into().read(self.scale())?;
        let quotient = self
            .value
            .div(&divisor, self.scale())
            .ok_or(TradingAnalyticsError::DivisionByZero)?;
        Ok(self.changed_to(bounded(quotient)?))
    }

    /// `self ^ exponent` for a whole exponent (read at this value's scale, so `2.00001` at
    /// scale 4 reads `2`).
    ///
    /// # Errors
    ///
    /// [`TradingAnalyticsError::FractionalExponent`] for a fractional exponent,
    /// [`TradingAnalyticsError::DivisionByZero`] for a negative power of zero,
    /// [`TradingAnalyticsError::ResultTooLarge`] for a power past [`MAX_INTEGER_DIGITS`] or with
    /// more than 100,000 exact digits.
    pub fn pow(&self, exponent: impl Into<Numeric>) -> Result<Self> {
        let exponent = exponent.into();
        let normalized = exponent.read(self.scale())?;
        if normalized.cmp_exact(&normalized.at(0)) != Ordering::Equal {
            return Err(TradingAnalyticsError::FractionalExponent {
                exponent: exponent.text(),
            });
        }
        let whole = normalized.at(0).int;
        let too_large = || TradingAnalyticsError::ResultTooLarge {
            what: format!("the power ^{whole} needs more than 100000 digits"),
        };
        let magnitude = u64::try_from(whole.magnitude()).map_err(|_| too_large())?;
        let negative = whole.sign() == num_bigint::Sign::Minus;
        let base = self.value.normalized();
        // ±1 to any power is ±1: no digits to bound.
        if base.scale == 0 && *base.int.magnitude() == num_bigint::BigUint::from(1u8) {
            let sign = if base.int.sign() == num_bigint::Sign::Minus && magnitude % 2 == 1 {
                -1
            } else {
                1
            };
            return Ok(self.changed_to(Dec::from_i64(sign).at(self.scale())));
        }
        // A negative power of |base| ≥ 2 shrinks toward zero: once |base|^n passes
        // 10^(scale + 1) the result truncates to zero at the scale, whatever the digit count.
        if negative && tiny_beyond_scale(&base, magnitude, self.scale()) {
            return Ok(self.changed_to(Dec::zero().at(self.scale())));
        }
        if !self.value.is_zero() && self.value.normalized().digit_count().saturating_mul(magnitude) > 100_000 {
            return Err(too_large());
        }
        let power = base
            .pow(magnitude, negative, self.scale())
            .ok_or(TradingAnalyticsError::DivisionByZero)?;
        Ok(self.changed_to(bounded(power)?))
    }

    /// `|self|`.
    #[must_use]
    pub fn abs(&self) -> Self {
        self.changed_to(self.value.abs())
    }

    /// The value rounded half away from zero to `scale` decimals.
    ///
    /// # Errors
    ///
    /// [`TradingAnalyticsError::InvalidScale`] for a scale above [`MAX_SCALE`].
    pub fn round(&self, scale: u32) -> Result<Self> {
        check_scale(scale)?;
        let mut rounded = self.clone();
        rounded.round_mut(scale);
        Ok(rounded)
    }

    /// Whether the value is zero.
    pub fn is_zero(&self) -> bool {
        self.value.is_zero()
    }

    /// Whether the value isn't zero.
    pub fn is_non_zero(&self) -> bool {
        !self.is_zero()
    }

    /// Whether the value is above zero.
    pub fn is_positive_non_zero(&self) -> bool {
        !self.value.is_zero() && !self.value.is_negative()
    }

    /// The comparison with `value`, read at this value's scale.
    ///
    /// # Errors
    ///
    /// When `value` isn't a number.
    pub fn compare(&self, value: impl Into<Numeric>) -> Result<Ordering> {
        let operand = value.into().read(self.scale())?;
        Ok(self.value.int.cmp(&operand.int))
    }

    /// `self > value` at this value's scale.
    ///
    /// # Errors
    ///
    /// When `value` isn't a number.
    pub fn is_greater_than(&self, value: impl Into<Numeric>) -> Result<bool> {
        Ok(self.compare(value)? == Ordering::Greater)
    }

    /// `self < value` at this value's scale.
    ///
    /// # Errors
    ///
    /// When `value` isn't a number.
    pub fn is_less_than(&self, value: impl Into<Numeric>) -> Result<bool> {
        Ok(self.compare(value)? == Ordering::Less)
    }

    /// `self ≥ value` at this value's scale.
    ///
    /// # Errors
    ///
    /// When `value` isn't a number.
    pub fn is_greater_than_or_equal_to(&self, value: impl Into<Numeric>) -> Result<bool> {
        Ok(self.compare(value)? != Ordering::Less)
    }

    /// `self ≤ value` at this value's scale.
    ///
    /// # Errors
    ///
    /// When `value` isn't a number.
    pub fn is_less_than_or_equal_to(&self, value: impl Into<Numeric>) -> Result<bool> {
        Ok(self.compare(value)? != Ordering::Greater)
    }

    /// `self == value` at this value's scale.
    ///
    /// # Errors
    ///
    /// When `value` isn't a number.
    pub fn equals(&self, value: impl Into<Numeric>) -> Result<bool> {
        Ok(self.compare(value)? == Ordering::Equal)
    }

    /// The value as PHP's `(int)` cast reads it: truncated toward zero, saturating at the `i64`
    /// bounds (and `0` past a float's range).
    pub fn to_int(&self) -> i64 {
        php::string_to_int(&self.to_raw_string())
    }

    /// The nearest float.
    pub fn to_float(&self) -> f64 {
        self.to_raw_string().parse().unwrap_or(0.0)
    }

    /// The digits with exactly [`NumericValue::scale`] decimals, without prefix or suffix.
    pub fn to_raw_string(&self) -> String {
        self.value.to_bc_string(self.scale())
    }

    /// `{value, scale, prefix, suffix, formatted}`, the PHP `toArray()` shape.
    pub fn to_array(&self) -> Value {
        json!({
            "value": self.to_raw_string(),
            "scale": self.scale(),
            "prefix": self.prefix,
            "suffix": self.suffix,
            "formatted": self.to_string(),
        })
    }

    /// [`NumericValue::to_array`] as PHP's `json_encode` prints it.
    pub fn to_json(&self) -> String {
        php::json_encode(&self.to_array())
    }

    // The package's own mutable operations, with PHP's exact semantics: a calculator updates
    // its figures in place, and these keep the prefix, suffix and change flag as PHP does.

    fn changed_to(&self, value: Dec) -> Self {
        Self {
            value,
            prefix: self.prefix.clone(),
            suffix: self.suffix.clone(),
            changed: true,
        }
    }

    /// `clone()`: same value, scale and change flag, no prefix or suffix.
    pub(crate) fn php_clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            prefix: String::new(),
            suffix: String::new(),
            changed: self.changed,
        }
    }

    /// `cloneWithScale()`: like [`Self::php_clone`] at another scale.
    pub(crate) fn clone_with_scale(&self, scale: u32) -> Self {
        Self {
            value: self.value.at(scale),
            prefix: String::new(),
            suffix: String::new(),
            changed: self.changed,
        }
    }

    /// `set($value)`: the value read at this scale; clears the change flag.
    pub(crate) fn set(&mut self, value: &Self) {
        self.value = value.value.at(self.scale());
        self.changed = false;
    }

    /// `set($value, $scale)`.
    pub(crate) fn set_at(&mut self, value: &Self, scale: u32) {
        self.value = value.value.at(scale);
        self.changed = false;
    }

    /// `set($int)`.
    pub(crate) fn set_int(&mut self, value: i64) {
        self.value = Dec::from_i64(value).at(self.scale());
        self.changed = false;
    }

    /// `set($int, $scale)`.
    pub(crate) fn set_int_at(&mut self, value: i64, scale: u32) {
        self.value = Dec::from_i64(value).at(scale);
        self.changed = false;
    }

    pub(crate) fn set_suffix(&mut self, suffix: &str) {
        suffix.clone_into(&mut self.suffix);
    }

    /// `add($value)` in place.
    pub(crate) fn add_mut(&mut self, value: &Self) {
        self.value = self.value.add(&value.value.at(self.scale()), self.scale());
        self.changed = true;
    }

    /// `subtract($value)` in place.
    pub(crate) fn sub_mut(&mut self, value: &Self) {
        self.value = self.value.sub(&value.value.at(self.scale()), self.scale());
        self.changed = true;
    }

    /// `multiply($value)` in place.
    pub(crate) fn mul_mut(&mut self, value: &Self) -> Result<()> {
        self.value = bounded(self.value.mul(&value.value.at(self.scale()), self.scale()))?;
        self.changed = true;
        Ok(())
    }

    /// `divide($value)` in place.
    pub(crate) fn div_mut(&mut self, value: &Self) -> Result<()> {
        self.value = self
            .value
            .div(&value.value.at(self.scale()), self.scale())
            .ok_or(TradingAnalyticsError::DivisionByZero)?;
        self.changed = true;
        Ok(())
    }

    /// `abs()` in place.
    pub(crate) fn abs_mut(&mut self) {
        self.value = self.value.abs();
        self.changed = true;
    }

    /// The immutable forms (`add(…, immutable: true)` …): a fresh value without prefix or suffix.
    pub(crate) fn sub_new(&self, value: &Self) -> Self {
        let mut result = self.php_clone();
        result.sub_mut(value);
        result
    }

    pub(crate) fn mul_new(&self, value: &Self) -> Result<Self> {
        let mut result = self.php_clone();
        result.mul_mut(value)?;
        Ok(result)
    }

    pub(crate) fn div_new(&self, value: &Self) -> Result<Self> {
        let mut result = self.php_clone();
        result.div_mut(value)?;
        Ok(result)
    }

    pub(crate) fn abs_new(&self) -> Self {
        let mut result = self.php_clone();
        result.abs_mut();
        result
    }

    /// `round($scale)` in place: half away from zero, then the new scale; clears the flag.
    pub(crate) fn round_mut(&mut self, scale: u32) {
        let precision = scale + 1;
        let mut half = Dec::new(BigInt::from(5u8), precision);
        if self.value.cmp_at(&Dec::zero(), precision) == Ordering::Less {
            half = Dec::new(-half.int, precision);
        }
        self.value = self.value.add(&half, precision).at(scale);
        self.changed = false;
    }

    /// `isLessThan($int)`.
    pub(crate) fn lt_int(&self, value: i64) -> bool {
        self.value.cmp_exact(&Dec::from_i64(value)) == Ordering::Less
    }

    /// `isGreaterThan($other)`, `$other` read at this scale.
    pub(crate) fn gt(&self, other: &Self) -> bool {
        self.value.int > other.value.at(self.scale()).int
    }

    /// `isLessThan($other)`, `$other` read at this scale.
    pub(crate) fn lt(&self, other: &Self) -> bool {
        self.value.int < other.value.at(self.scale()).int
    }
}

/// A result whose integer part stays within [`MAX_INTEGER_DIGITS`].
/// Whether `1 / |base|^exponent` is below `10^-(scale + 1)`, judged from a lower bound of
/// `log10 |base|` (in 1/100000ths): the integer part's digits less one, or log10 2 for 2–9.
fn tiny_beyond_scale(base: &Dec, exponent: u64, scale: u32) -> bool {
    let integer = base.int.magnitude() / pow10(base.scale).magnitude();
    let digits = u64::try_from(integer.to_string().len()).unwrap_or(u64::MAX);
    let log_lower = if digits >= 2 {
        (digits - 1).saturating_mul(100_000)
    } else if integer >= num_bigint::BigUint::from(2u8) {
        30_102
    } else {
        return false;
    };
    log_lower.saturating_mul(exponent) >= (u64::from(scale) + 1).saturating_mul(100_000)
}

fn bounded(value: Dec) -> Result<Dec> {
    if value.digit_count().saturating_sub(u64::from(value.scale)) > MAX_INTEGER_DIGITS + 1 {
        return Err(TradingAnalyticsError::ResultTooLarge {
            what: format!("it would hold more than {MAX_INTEGER_DIGITS} integer digits"),
        });
    }
    Ok(value)
}

fn check_scale(scale: u32) -> Result<()> {
    if scale > MAX_SCALE {
        return Err(TradingAnalyticsError::InvalidScale { scale });
    }
    Ok(())
}

impl fmt::Display for NumericValue {
    /// The prefix, the value and the suffix joined by spaces (`$ 12.50 USD`); a prefix or suffix
    /// `"0"` counts as none, as PHP's `empty()` reads it.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let shown = |text: &str| !text.is_empty() && text != "0";
        if shown(&self.prefix) {
            write!(formatter, "{} ", self.prefix)?;
        }
        formatter.write_str(&self.to_raw_string())?;
        if shown(&self.suffix) {
            write!(formatter, " {}", self.suffix)?;
        }
        Ok(())
    }
}

impl Serialize for NumericValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        self.to_array().serialize(serializer)
    }
}
