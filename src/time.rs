//! Trade times: a zoned or UTC moment, or text read the way the package documents.

use laravel::time::civil::DateTime;
use laravel::time::tz::{AmbiguousOffset, Offset, TimeZone};
use laravel::time::{Timestamp, ZonedDateTime};

use crate::error::{Result, TradingAnalyticsError};

/// A trade's open or close time.
///
/// Text is read as:
///
/// - ISO 8601 / RFC 3339 with an offset or `Z` (`2026-01-01T10:00:00+02:00`): kept in that
///   offset, as Carbon keeps it;
/// - `Y-m-d`, `Y-m-d H:i`, `Y-m-d H:i:s` or `Y-m-d H:i:s.u` (a `T` may stand for the space): in
///   the run's timezone;
/// - `@<unix seconds>` (with an optional fraction): in UTC.
///
/// Every time keeps microseconds; finer digits are dropped, as PHP drops them.
#[derive(Debug, Clone, PartialEq)]
pub enum TimeInput {
    /// A moment in its own timezone.
    Zoned(ZonedDateTime),
    /// A moment, shown in UTC.
    Timestamp(Timestamp),
    /// Text, read as above.
    Text(String),
}

impl From<ZonedDateTime> for TimeInput {
    fn from(value: ZonedDateTime) -> Self {
        Self::Zoned(value)
    }
}

impl From<&ZonedDateTime> for TimeInput {
    fn from(value: &ZonedDateTime) -> Self {
        Self::Zoned(value.clone())
    }
}

impl From<Timestamp> for TimeInput {
    fn from(value: Timestamp) -> Self {
        Self::Timestamp(value)
    }
}

impl From<&str> for TimeInput {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for TimeInput {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl TimeInput {
    /// The moment, zone-less text read in `timezone`, floored to microseconds.
    pub(crate) fn resolve(&self, timezone: &TimeZone) -> Result<ZonedDateTime> {
        let zoned = match self {
            Self::Zoned(zoned) => zoned.clone(),
            Self::Timestamp(timestamp) => timestamp.to_zoned_datetime(TimeZone::UTC),
            Self::Text(text) => parse(text, timezone)?,
        };
        floor_to_microseconds(&zoned).ok_or_else(|| invalid(&zoned.to_string()))
    }
}

fn invalid(text: &str) -> TradingAnalyticsError {
    TradingAnalyticsError::InvalidTime { value: text.to_owned() }
}

fn floor_to_microseconds(zoned: &ZonedDateTime) -> Option<ZonedDateTime> {
    let micros = zoned.timestamp().as_microsecond();
    let timestamp = Timestamp::from_microsecond(micros).ok()?;
    Some(timestamp.to_zoned_datetime(zoned.time_zone().clone()))
}

/// Reads `text` as [`TimeInput`] documents.
fn parse(text: &str, timezone: &TimeZone) -> Result<ZonedDateTime> {
    let trimmed = text.trim_matches([' ', '\t', '\n', '\r']);
    if let Some(unix) = trimmed.strip_prefix('@') {
        return parse_unix(unix).ok_or_else(|| invalid(text));
    }
    parse_datetime(trimmed, timezone).ok_or_else(|| invalid(text))
}

fn parse_unix(text: &str) -> Option<ZonedDateTime> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let (seconds, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if seconds.is_empty() || !all_digits(seconds) || !all_digits(fraction) {
        return None;
    }
    let seconds: i64 = seconds.parse().ok()?;
    let micros = fraction_micros(fraction);
    let total = seconds.checked_mul(1_000_000)?.checked_add(micros)?;
    let total = if negative { -total } else { total };
    Some(
        Timestamp::from_microsecond(total)
            .ok()?
            .to_zoned_datetime(TimeZone::UTC),
    )
}

fn all_digits(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The first six digits of a fraction as microseconds.
fn fraction_micros(fraction: &str) -> i64 {
    let mut micros = 0i64;
    for index in 0..6 {
        let digit = fraction.as_bytes().get(index).map_or(0, |byte| i64::from(byte - b'0'));
        micros = micros * 10 + digit;
    }
    micros
}

/// A cursor over ASCII text.
struct Cursor<'a> {
    text: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn number(&mut self, width: usize) -> Option<i64> {
        let end = self.at.checked_add(width)?;
        let digits = self.text.get(self.at..end)?;
        if !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        self.at = end;
        Some(
            digits
                .iter()
                .fold(0, |value, digit| value * 10 + i64::from(digit - b'0')),
        )
    }

    fn eat(&mut self, byte: u8) -> bool {
        if self.text.get(self.at) == Some(&byte) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    fn done(&self) -> bool {
        self.at == self.text.len()
    }
}

fn parse_datetime(text: &str, timezone: &TimeZone) -> Option<ZonedDateTime> {
    let mut cursor = Cursor {
        text: text.as_bytes(),
        at: 0,
    };
    let year = cursor.number(4)?;
    let month = if cursor.eat(b'-') {
        cursor.number(2)?
    } else {
        return None;
    };
    let day = if cursor.eat(b'-') {
        cursor.number(2)?
    } else {
        return None;
    };
    let (mut hour, mut minute, mut second, mut micros) = (0, 0, 0, 0);
    if cursor.eat(b' ') || cursor.eat(b'T') || cursor.eat(b't') {
        hour = cursor.number(2)?;
        if !cursor.eat(b':') {
            return None;
        }
        minute = cursor.number(2)?;
        if cursor.eat(b':') {
            second = cursor.number(2)?;
            if cursor.eat(b'.') || cursor.eat(b',') {
                let start = cursor.at;
                while cursor.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                    cursor.at += 1;
                }
                let fraction = std::str::from_utf8(&cursor.text[start..cursor.at]).ok()?;
                if fraction.is_empty() {
                    return None;
                }
                micros = fraction_micros(fraction);
            }
        }
    }
    let zone = parse_zone(&mut cursor)?;
    if !cursor.done() {
        return None;
    }
    let datetime = DateTime::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
        i8::try_from(hour).ok()?,
        i8::try_from(minute).ok()?,
        i8::try_from(second).ok()?,
        i32::try_from(micros * 1000).ok()?,
    )
    .ok()?;
    let zone = match zone {
        Zone::Absent => timezone.clone(),
        Zone::Written(zone) => zone,
    };
    in_zone_as_php(datetime, zone)
}

/// `datetime` on `zone`'s clock, resolved as PHP (timelib) resolves it. In a gap both take the
/// offset before it. In a fold PHP takes the offset in force at the instant whose UTC clock reads
/// `datetime`: the later (standard) one in zones east of UTC, the earlier one west of it. jiff
/// would always take the earlier one.
fn in_zone_as_php(datetime: DateTime, zone: TimeZone) -> Option<ZonedDateTime> {
    let ambiguous = zone.to_ambiguous_zoned_datetime(datetime);
    let AmbiguousOffset::Fold { before, after } = ambiguous.offset() else {
        return ambiguous.compatible().ok();
    };
    let read_as_utc = Offset::UTC.to_timestamp(datetime).ok()?;
    let offset = if zone.to_offset(read_as_utc) == after {
        after
    } else {
        before
    };
    Some(offset.to_timestamp(datetime).ok()?.to_zoned_datetime(zone))
}

/// The zone written after the time.
enum Zone {
    /// None: the run's timezone applies.
    Absent,
    /// `Z`, `±HH:MM`, `±HHMM` or `±HH`.
    Written(TimeZone),
}

/// Reads the zone after the time; `None` for text that isn't one.
fn parse_zone(cursor: &mut Cursor<'_>) -> Option<Zone> {
    if cursor.done() {
        return Some(Zone::Absent);
    }
    if cursor.eat(b'Z') || cursor.eat(b'z') {
        return Some(Zone::Written(TimeZone::UTC));
    }
    let sign = if cursor.eat(b'+') {
        1
    } else if cursor.eat(b'-') {
        -1
    } else {
        return None;
    };
    let hours = cursor.number(2)?;
    let minutes = if cursor.done() {
        0
    } else {
        cursor.eat(b':');
        cursor.number(2)?
    };
    if minutes >= 60 {
        return None;
    }
    let seconds = i32::try_from(sign * (hours * 3600 + minutes * 60)).ok()?;
    Some(Zone::Written(TimeZone::fixed(Offset::from_seconds(seconds).ok()?)))
}

/// `Y-m-d H:i:s` in the moment's own timezone (Carbon's `toDateTimeString`).
pub(crate) fn date_time_string(moment: &ZonedDateTime) -> String {
    let year = moment.year();
    let sign = if year < 0 { "-" } else { "" };
    format!(
        "{sign}{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        year.unsigned_abs(),
        moment.month(),
        moment.day(),
        moment.hour(),
        moment.minute(),
        moment.second()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<ZonedDateTime> {
        TimeInput::from(text).resolve(&TimeZone::get("Europe/Bratislava").unwrap())
    }

    #[test]
    fn text_reads_in_the_documented_shapes() {
        assert_eq!(
            date_time_string(&read("2026-01-01T10:00:00+02:00").unwrap()),
            "2026-01-01 10:00:00"
        );
        assert_eq!(read("2026-01-01 10:00").unwrap().offset().seconds(), 3600);
        assert_eq!(
            read("@1767261600.5").unwrap().timestamp().as_microsecond(),
            1_767_261_600_500_000
        );
        assert_eq!(
            read("2026-01-01 10:00:00.1234567").unwrap().subsec_nanosecond(),
            123_456_000
        );
        assert_eq!(read("2026-01-01").unwrap().hour(), 0);
        assert_eq!(read("2026-01-01T10:00:00-0530").unwrap().offset().seconds(), -19_800);
    }

    #[test]
    fn anything_else_is_refused() {
        for text in [
            "not a date",
            "2026-13-01",
            "2026-01-01 10",
            "2026-01-01 10:00:00+",
            "@",
            "@x",
            "2026-01-01X",
        ] {
            assert!(read(text).is_err(), "{text}");
        }
    }
}
