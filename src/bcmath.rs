//! Arbitrary-precision decimals with PHP's bcmath semantics (PHP 8.5's libbcmath).
//!
//! A [`Dec`] is an exact value `int / 10^scale`. The string-level operations (`add`, `sub`,
//! `mul`, `div`, `pow`) compute the exact result and truncate it toward zero to the requested
//! scale, as `bcadd()`, `bcsub()`, `bcmul()`, `bcdiv()` and `bcpow()` do; [`Dec::to_bc_string`]
//! prints exactly that many decimals and never a `-` on zero, as `bc_num2str_ex` does.
//!
//! `bcsqrt()` is not a truncation of the exact root: libbcmath runs a Newton loop whose working
//! scales follow every operand's own scale. [`bc_sqrt`] replays that loop with the same scale
//! bookkeeping (`n_scale`), so its digits are PHP's, not merely close to them.

use std::cmp::Ordering;

use num_bigint::{BigInt, Sign};
use num_integer::Integer;
use num_traits::{One, Signed, Zero};

/// `10^exponent`.
pub(crate) fn pow10(exponent: u32) -> BigInt {
    num_traits::pow(BigInt::from(10u8), exponent as usize)
}

/// An exact decimal: `int / 10^scale`. The scale is bcmath's `n_scale`, so a value may carry
/// trailing zeros (`1.50` has scale 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Dec {
    pub(crate) int: BigInt,
    pub(crate) scale: u32,
}

impl Dec {
    /// Zero at scale 0.
    pub(crate) fn zero() -> Self {
        Self::new(BigInt::zero(), 0)
    }

    pub(crate) fn new(int: BigInt, scale: u32) -> Self {
        Self { int, scale }
    }

    /// An integer at scale 0.
    pub(crate) fn from_i64(value: i64) -> Self {
        Self::new(BigInt::from(value), 0)
    }

    /// Parses a well-formed bcmath number (`[+-]?\d*(\.\d*)?`), as `bc_str2num` does: leading
    /// zeros and the fraction's trailing zeros are dropped, so the scale is the significant one.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (negative, unsigned) = match text.as_bytes().first() {
            Some(b'-') => (true, &text[1..]),
            Some(b'+') => (false, &text[1..]),
            _ => (false, text),
        };
        let (integer, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        if !integer.bytes().all(|byte| byte.is_ascii_digit()) || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let fraction = fraction.trim_end_matches('0');
        let digits = format!("{integer}{fraction}");
        let int = if digits.is_empty() {
            BigInt::zero()
        } else {
            digits.parse::<BigInt>().ok()?
        };
        let scale = u32::try_from(fraction.len()).ok()?;
        Some(Self::new(if negative { -int } else { int }, scale))
    }

    pub(crate) fn is_zero(&self) -> bool {
        self.int.is_zero()
    }

    pub(crate) fn is_negative(&self) -> bool {
        self.int.sign() == Sign::Minus
    }

    /// The value at `scale` decimals: truncated toward zero, or padded with zeros.
    pub(crate) fn at(&self, scale: u32) -> Self {
        match scale.cmp(&self.scale) {
            Ordering::Equal => self.clone(),
            Ordering::Greater => Self::new(&self.int * pow10(scale - self.scale), scale),
            Ordering::Less => Self::new(&self.int / pow10(self.scale - scale), scale),
        }
    }

    /// The value as a plain decimal with exactly `scale` decimals (`bc_num2str_ex`).
    pub(crate) fn to_bc_string(&self, scale: u32) -> String {
        let value = self.at(scale);
        let digits = value.int.magnitude().to_str_radix(10);
        let scale = scale as usize;
        let (integer, fraction) = if digits.len() > scale {
            digits.split_at(digits.len() - scale)
        } else {
            ("", digits.as_str())
        };
        let mut out = String::with_capacity(digits.len() + scale + 3);
        if value.is_negative() {
            out.push('-');
        }
        out.push_str(if integer.is_empty() { "0" } else { integer });
        if scale > 0 {
            out.push('.');
            for _ in fraction.len()..scale {
                out.push('0');
            }
            out.push_str(fraction);
        }
        out
    }

    /// The two values' integers at a common scale.
    fn aligned(&self, other: &Self) -> (BigInt, BigInt, u32) {
        let scale = self.scale.max(other.scale);
        (self.at(scale).int, other.at(scale).int, scale)
    }

    /// `bccomp()`: both values truncated to `scale`, then compared.
    pub(crate) fn cmp_at(&self, other: &Self, scale: u32) -> Ordering {
        self.at(scale).int.cmp(&other.at(scale).int)
    }

    /// The exact comparison.
    pub(crate) fn cmp_exact(&self, other: &Self) -> Ordering {
        let (left, right, _) = self.aligned(other);
        left.cmp(&right)
    }

    /// `bcadd()`.
    pub(crate) fn add(&self, other: &Self, scale: u32) -> Self {
        let (left, right, exact) = self.aligned(other);
        Self::new(left + right, exact).at(scale)
    }

    /// `bcsub()`.
    pub(crate) fn sub(&self, other: &Self, scale: u32) -> Self {
        let (left, right, exact) = self.aligned(other);
        Self::new(left - right, exact).at(scale)
    }

    /// `bcmul()`.
    pub(crate) fn mul(&self, other: &Self, scale: u32) -> Self {
        Self::new(&self.int * &other.int, self.scale + other.scale).at(scale)
    }

    /// `bcdiv()`: `None` for a zero divisor.
    pub(crate) fn div(&self, other: &Self, scale: u32) -> Option<Self> {
        if other.is_zero() {
            return None;
        }
        let numerator = &self.int * pow10(scale + other.scale);
        let denominator = &other.int * pow10(self.scale);
        Some(Self::new(numerator / denominator, scale))
    }

    /// The same value without trailing fraction zeros (how bcmath parses `1.500`).
    pub(crate) fn normalized(&self) -> Self {
        let mut value = self.clone();
        let ten = BigInt::from(10u8);
        while value.scale > 0 {
            let (quotient, remainder) = value.int.div_rem(&ten);
            if !remainder.is_zero() {
                break;
            }
            value = Self::new(quotient, value.scale - 1);
        }
        value
    }

    /// The absolute value.
    pub(crate) fn abs(&self) -> Self {
        Self::new(self.int.abs(), self.scale)
    }

    /// The number of digits of the integer behind the value (`0` has one).
    pub(crate) fn digit_count(&self) -> u64 {
        if self.int.is_zero() {
            return 1;
        }
        // bits × log10(2) bounds the digit count from above within one.
        let bits = self.int.bits();
        bits.saturating_mul(30_103) / 100_000 + 1
    }

    /// The power of ten of the leading digit, `floor(log10(|value|))`, for a non-zero value
    /// (`BcMath::exponent`).
    pub(crate) fn exponent(&self) -> i64 {
        let digits = self.int.magnitude().to_str_radix(10);
        i64::try_from(digits.len()).unwrap_or(i64::MAX) - 1 - i64::from(self.scale)
    }

    /// The value times `10^places`, exactly (`BcMath::shift`).
    pub(crate) fn shift(&self, places: i64) -> Self {
        if places >= 0 {
            let up = u32::try_from(places).unwrap_or(u32::MAX);
            if up <= self.scale {
                Self::new(self.int.clone(), self.scale - up)
            } else {
                Self::new(&self.int * pow10(up - self.scale), 0)
            }
        } else {
            let down = u32::try_from(places.unsigned_abs()).unwrap_or(u32::MAX);
            Self::new(self.int.clone(), self.scale.saturating_add(down))
        }
    }

    /// `bcpow()` for an integer exponent: the exact power truncated to `scale`, or for a negative
    /// exponent `1 / base^|exponent|` truncated to `scale` (`bc_raise`). `None` for a negative
    /// power of zero.
    pub(crate) fn pow(&self, exponent: u64, negative: bool, scale: u32) -> Option<Self> {
        if exponent == 0 {
            return Some(Self::new(BigInt::one(), 0).at(scale));
        }
        if self.is_zero() {
            return if negative { None } else { Some(Self::zero().at(scale)) };
        }
        let exact_scale = u32::try_from(u64::from(self.scale).saturating_mul(exponent)).ok()?;
        let power = Self::new(
            num_traits::pow(self.int.clone(), usize::try_from(exponent).ok()?),
            exact_scale,
        );
        if negative {
            Self::new(BigInt::one(), 0).div(&power, scale)
        } else {
            Some(power.at(scale))
        }
    }
}

/// A bcmath number with libbcmath's scale bookkeeping, for [`bc_sqrt`]: every operation sets
/// the result's `n_scale` as libbcmath does, because the Newton loop's working precision follows
/// it.
#[derive(Clone, Debug)]
struct Num {
    value: Dec,
}

impl Num {
    fn new(int: BigInt, scale: u32) -> Self {
        Self {
            value: Dec::new(int, scale),
        }
    }

    fn scale(&self) -> u32 {
        self.value.scale
    }

    /// `n_len`: the integer digits, at least one.
    fn len(&self) -> u32 {
        let integer = self.value.int.magnitude() / pow10(self.scale()).magnitude();
        if integer.is_zero() {
            1
        } else {
            u32::try_from(integer.to_str_radix(10).len()).unwrap_or(u32::MAX)
        }
    }

    /// Magnitudes compared on their digits down to `scale` decimals (`_bc_do_compare`).
    fn compare_magnitude(&self, other: &Self, scale: u32) -> Ordering {
        let left = self.value.abs().at(scale.min(self.scale()));
        let right = other.value.abs().at(scale.min(other.scale()));
        left.cmp_exact(&right)
    }

    /// `bc_add`: the exact sum at the wider scale, except that operands of opposite signs whose
    /// magnitudes compare equal at `scale_min` give a zero at `max(scale_min, s1, s2)`.
    fn add(&self, other: &Self, scale_min: u32) -> Self {
        let opposite = self.value.is_negative() != other.value.is_negative();
        self.combine(other, scale_min, opposite, |left, right| left + right)
    }

    /// `bc_sub`, with the same rule for operands of the same sign.
    fn sub(&self, other: &Self, scale_min: u32) -> Self {
        let same = self.value.is_negative() == other.value.is_negative();
        self.combine(other, scale_min, same, |left, right| left - right)
    }

    fn combine(&self, other: &Self, scale_min: u32, cancels: bool, operation: fn(BigInt, BigInt) -> BigInt) -> Self {
        let (left, right, scale) = self.value.aligned(&other.value);
        if cancels && self.compare_magnitude(other, scale_min) == Ordering::Equal {
            return Self::new(BigInt::zero(), scale_min.max(scale));
        }
        Self::new(operation(left, right), scale)
    }

    /// `bc_multiply`: the product truncated to `min(s1 + s2, max(scale, s1, s2))`; a zero
    /// product has scale 0.
    fn multiply(&self, other: &Self, scale: u32) -> Self {
        let full = self.scale() + other.scale();
        let product_scale = full.min(scale.max(self.scale()).max(other.scale()));
        let product = Dec::new(&self.value.int * &other.value.int, full).at(product_scale);
        if product.is_zero() {
            Self::new(BigInt::zero(), 0)
        } else {
            Self { value: product }
        }
    }

    /// `bc_divide` (the divisor is never zero here).
    fn divide(&self, divisor: &Self, scale: u32) -> Self {
        if self.value.is_zero() {
            return Self::new(BigInt::zero(), 0);
        }
        if divisor.value.abs().cmp_exact(&Dec::new(BigInt::one(), 0)) == Ordering::Equal {
            let quotient_scale = self.scale().min(scale);
            let quotient = self.value.at(quotient_scale);
            let int = if divisor.value.is_negative() {
                -quotient.int
            } else {
                quotient.int
            };
            return Self::new(int, quotient_scale);
        }
        let Some(quotient) = self.value.div(&divisor.value, scale) else {
            return Self::new(BigInt::zero(), 0);
        };
        if quotient.is_zero() {
            return Self::new(BigInt::zero(), 0);
        }
        // A divisor that is a power of ten only moves the point: the quotient keeps the digits
        // the numerator has (`bc_divide_by_pow_10`).
        if let Some(power) = power_of_ten(&divisor.value) {
            let natural = i64::from(self.scale()) + power;
            let quotient_scale = u32::try_from(natural.clamp(0, i64::from(scale))).unwrap_or(scale);
            return Self {
                value: quotient.at(quotient_scale),
            };
        }
        Self { value: quotient }
    }

    /// `bc_is_near_zero`: the value's digits down to `scale` decimals read 0 or 1.
    fn is_near_zero(&self, scale: u32) -> bool {
        let digits = self.value.abs().at(scale.min(self.scale())).int;
        digits <= BigInt::one()
    }
}

/// `k` when `|value| = 10^k`.
fn power_of_ten(value: &Dec) -> Option<i64> {
    let digits = value.int.magnitude().to_str_radix(10);
    let trimmed = digits.trim_end_matches('0');
    if trimmed != "1" {
        return None;
    }
    let zeros = i64::try_from(digits.len() - trimmed.len()).ok()?;
    Some(zeros - i64::from(value.scale))
}

/// `bcsqrt($value, $scale)` for a parsed, non-negative value, printed by the caller at `scale`.
/// `None` for a negative value.
pub(crate) fn bc_sqrt(value: &Dec, scale: u32) -> Option<Dec> {
    if value.is_negative() {
        return None;
    }
    if value.is_zero() {
        return Some(Dec::zero());
    }
    // `php_str2num` drops the fraction's trailing zeros, and the loop's scales follow the rest.
    let num = Num {
        value: value.normalized(),
    };
    let one = Num::new(BigInt::one(), 0);
    let compared = num.value.cmp_exact(&one.value);
    if compared == Ordering::Equal {
        return Some(Dec::new(BigInt::one(), 0));
    }

    let rscale = scale.max(num.scale());
    let point5 = Num::new(BigInt::from(5u8), 1);
    let (mut guess, mut cscale) = if compared == Ordering::Less {
        (one.clone(), num.scale())
    } else {
        // 10^floor(n_len / 2).
        (Num::new(pow10(num.len() / 2), 0), 3)
    };

    loop {
        let previous = guess.clone();
        guess = num.divide(&guess, cscale);
        guess = guess.add(&previous, 0);
        guess = guess.multiply(&point5, cscale);
        let diff = guess.sub(&previous, cscale + 1);
        if diff.is_near_zero(cscale) {
            if cscale < rscale + 1 {
                cscale = (cscale.saturating_mul(3)).min(rscale + 1);
            } else {
                break;
            }
        }
    }

    Some(guess.divide(&one, rscale).value)
}

/// Why [`nth_root`] refused its input.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RootError {
    /// The degree is below 1.
    Degree,
    /// The value is negative.
    Negative,
}

/// Guard digits on top of the digits a root needs, so truncation never reaches them.
const GUARD_DIGITS: u32 = 10;

#[cfg(test)]
/// `BcMath::nthRoot($value, $n, $scale)`: the nth root of a non-negative value, truncated to
/// `scale`, with every intermediate step PHP takes.
pub(crate) fn nth_root(value: &Dec, n: i64, scale: u32) -> Result<Dec, RootError> {
    if n < 1 {
        return Err(RootError::Degree);
    }
    if value.is_negative() {
        return Err(RootError::Negative);
    }
    if value.is_zero() {
        return Ok(Dec::zero().at(scale));
    }
    if n == 1 {
        return Ok(value.at(scale));
    }
    let exponent = value.exponent();
    let mantissa = value.shift(-exponent);
    Ok(nth_root_scientific(&mantissa, exponent, n, scale))
}

/// The nth root of `mantissa × 10^exponent`, for a mantissa in [1, 10) and `n` ≥ 2
/// (`BcMath::nthRoot` once it split the value).
pub(crate) fn nth_root_scientific(mantissa: &Dec, exponent: i64, n: i64, scale: u32) -> Dec {
    let (q, r) = (exponent.div_euclid(n), exponent.rem_euclid(n));
    // The root is below 10^(q + 1) ≤ 10^-(scale + 1): 0 at this scale.
    if q <= -i64::from(scale) - 2 {
        return Dec::zero().at(scale);
    }
    let digits = u32::try_from(n.to_string().len()).unwrap_or(u32::MAX);
    let lifted = (i64::from(scale) + q).max(0);
    let work_scale = u32::try_from(lifted)
        .unwrap_or(u32::MAX)
        .saturating_add(GUARD_DIGITS)
        .saturating_add(digits);
    let mut root = newton(mantissa, n, work_scale);
    if r > 0 {
        let ten = newton(&Dec::from_i64(10), n, work_scale);
        root = root.mul(&power(&ten, r.unsigned_abs(), work_scale), work_scale);
    }
    let root = root.shift(q);
    // Half a unit of the (scale + 6)th decimal lifts a root computed a hair below a digit
    // boundary back onto it before the truncation.
    let nudge = Dec::new(BigInt::from(5u8), scale + 7);
    root.add(&nudge, scale)
}

/// Newton's method for the nth root of a value between 1 and 10, to `scale` decimals.
fn newton(value: &Dec, n: i64, scale: u32) -> Dec {
    let work_scale = scale + 5;
    let degree = Dec::from_i64(n);
    let previous_degree = Dec::from_i64(n - 1);
    let mut guess = seed(value, n, work_scale);
    for _ in 0..100 {
        // The iterate stays at or above 1, so its power is never 0.
        let raised = power(&guess, (n - 1).unsigned_abs(), work_scale);
        let Some(quotient) = value.div(&raised, work_scale) else {
            break;
        };
        let sum = previous_degree.mul(&guess, work_scale).add(&quotient, work_scale);
        let Some(next) = sum.div(&degree, work_scale) else {
            break;
        };
        let converged = next.cmp_at(&guess, scale) == Ordering::Equal;
        guess = next;
        if converged {
            break;
        }
    }
    guess.at(scale)
}

/// The float estimate Newton's method starts from, a hair above the root
/// (`10 ** (log10((float) $value) / $n) * (1 + 1e-12)`, printed with `%.{min(scale, 50)}F`).
fn seed(value: &Dec, n: i64, scale: u32) -> Dec {
    let float: f64 = value.to_bc_string(value.scale).parse().unwrap_or(1.0);
    #[allow(clippy::cast_precision_loss)] // PHP divides by the int as a float too.
    let estimate = 10f64.powf(float.log10() / n as f64) * (1.0 + 1e-12);
    Dec::parse(&crate::php::fixed(estimate, scale.min(50))).unwrap_or_else(|| Dec::from_i64(1))
}

/// `base^exponent` by square-and-multiply, every product truncated to twice the scale.
fn power(base: &Dec, exponent: u64, scale: u32) -> Dec {
    let guard = scale.saturating_mul(2);
    let mut result = Dec::from_i64(1);
    let mut base = base.clone();
    let mut exponent = exponent;
    while exponent > 0 {
        if exponent & 1 == 1 {
            result = result.mul(&base, guard);
        }
        exponent >>= 1;
        if exponent > 0 {
            base = base.mul(&base, guard);
        }
    }
    result.at(scale)
}

/// `BcMath::sqrt`: `bcsqrt()` for a positive value, `0` at `scale` otherwise.
pub(crate) fn sqrt(value: &Dec, scale: u32) -> Dec {
    if value.is_negative() || value.is_zero() {
        return Dec::zero().at(scale);
    }
    bc_sqrt(value, scale).unwrap_or_else(Dec::zero).at(scale)
}

/// `BcMath::exponent` on the digits of a numeric string.
#[cfg(test)]
pub(crate) fn exponent_of(value: &str) -> i64 {
    let unsigned = value.trim_start_matches(['+', '-']);
    let (integer, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let integer = integer.trim_start_matches('0');
    let length = |text: &str| i64::try_from(text.len()).unwrap_or(i64::MAX);
    if !integer.is_empty() {
        return length(integer) - 1;
    }
    length(fraction.trim_start_matches('0')) - length(fraction) - 1
}

/// `BcMath::shift` on the digits of a numeric string.
#[cfg(test)]
pub(crate) fn shift_text(value: &str, places: i64) -> String {
    let sign = if value.starts_with('-') { "-" } else { "" };
    let unsigned = value.trim_start_matches(['+', '-']);
    let (integer, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let (mut integer, mut fraction) = (integer.to_owned(), fraction.to_owned());
    let count = usize::try_from(places.unsigned_abs()).unwrap_or(usize::MAX);
    if places >= 0 {
        while fraction.len() < count {
            fraction.push('0');
        }
        integer.push_str(&fraction[..count]);
        fraction = fraction[count..].to_owned();
    } else {
        while integer.len() < count + 1 {
            integer.insert(0, '0');
        }
        let split = integer.len() - count;
        fraction = format!("{}{fraction}", &integer[split..]);
        integer.truncate(split);
    }
    let integer = integer.trim_start_matches('0');
    let integer = if integer.is_empty() { "0" } else { integer };
    if fraction.is_empty() {
        format!("{sign}{integer}")
    } else {
        format!("{sign}{integer}.{fraction}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing_drops_insignificant_zeros() {
        let value = Dec::parse("-007.2500").unwrap();
        assert_eq!(value.scale, 2);
        assert_eq!(value.to_bc_string(4), "-7.2500");
        assert_eq!(Dec::parse("-0.000").unwrap().to_bc_string(2), "0.00");
        assert_eq!(Dec::parse(".5").unwrap().to_bc_string(1), "0.5");
        assert_eq!(Dec::parse("5.").unwrap().to_bc_string(0), "5");
        assert!(Dec::parse("1e5").is_none());
    }

    #[test]
    fn operations_truncate_toward_zero() {
        let a = Dec::parse("-1").unwrap();
        let b = Dec::parse("3").unwrap();
        assert_eq!(a.div(&b, 3).unwrap().to_bc_string(3), "-0.333");
        assert_eq!(Dec::parse("-0.001").unwrap().mul(&b, 2).to_bc_string(2), "0.00");
        assert!(a.div(&Dec::zero(), 2).is_none());
    }

    #[test]
    fn square_roots_follow_libbcmath() {
        let root = bc_sqrt(&Dec::parse("2").unwrap(), 20).unwrap();
        assert_eq!(root.to_bc_string(20), "1.41421356237309504880");
        assert!(bc_sqrt(&Dec::parse("-1").unwrap(), 2).is_none());
    }
}
