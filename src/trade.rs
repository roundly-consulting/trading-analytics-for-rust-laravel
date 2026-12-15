//! [`Trade`]: one validated trade, built from a [`NewTrade`] or a row.

use laravel::time::ZonedDateTime;
use laravel::time::tz::TimeZone;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};

use crate::bcmath::Dec;
use crate::config::TradingAnalyticsConfig;
use crate::error::{Result, TradingAnalyticsError};
use crate::numeric::{MAX_EXPONENT, MAX_SCALE, Numeric, NumericValue};
use crate::time::{TimeInput, date_time_string};
use crate::{Direction, php};

/// The fewest decimals an amount is kept at: the package's default scale.
const MIN_AMOUNT_SCALE: u32 = 10;

/// One trade: a pair, a direction, its amounts and times. Built with [`NewTrade`],
/// [`Trade::from_row`] or a host type's [`IntoTrade`], and validated on the way: currencies are
/// set, the size and open price are above zero, the close price isn't negative and the close
/// isn't before the open.
///
/// Every amount keeps its own decimals (at least 10), so a trade's figures are exact.
#[derive(Debug, Clone, PartialEq)]
pub struct Trade {
    base_currency: String,
    quote_currency: String,
    open_price: NumericValue,
    close_price: NumericValue,
    size: NumericValue,
    direction: Direction,
    open_time: ZonedDateTime,
    commission: Option<NumericValue>,
    close_time: Option<ZonedDateTime>,
}

/// Which way a [`NewTrade`] went: a [`Direction`] or its text (`buy`, `sell`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirectionInput {
    /// The direction itself.
    Direction(Direction),
    /// `buy` or `sell`.
    Text(String),
}

impl From<Direction> for DirectionInput {
    fn from(value: Direction) -> Self {
        Self::Direction(value)
    }
}

impl From<&str> for DirectionInput {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for DirectionInput {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

/// The values of a trade, checked into a [`Trade`] by [`NewTrade::build`].
///
/// ```
/// use trading_analytics_for_rust_laravel::{Direction, NewTrade};
///
/// let trade = NewTrade::new("BTC", "USD", "30000", "31000", "0.5", Direction::Buy, "2026-01-01 10:00:00")
///     .commission("5")
///     .close_time("2026-01-02 10:00:00")
///     .build()?;
///
/// assert_eq!(trade.profit_and_loss(true).to_string(), "495.0000000000");
/// # Ok::<(), trading_analytics_for_rust_laravel::TradingAnalyticsError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct NewTrade {
    base_currency: String,
    quote_currency: String,
    open_price: Numeric,
    close_price: Numeric,
    size: Numeric,
    direction: DirectionInput,
    open_time: TimeInput,
    commission: Option<Numeric>,
    close_time: Option<TimeInput>,
}

impl NewTrade {
    /// A trade's required values; an open trade's close price is its current price.
    #[allow(clippy::too_many_arguments)] // The seven values every trade has, as in PHP's `make()`.
    pub fn new(
        base_currency: impl Into<String>,
        quote_currency: impl Into<String>,
        open_price: impl Into<Numeric>,
        close_price: impl Into<Numeric>,
        size: impl Into<Numeric>,
        direction: impl Into<DirectionInput>,
        open_time: impl Into<TimeInput>,
    ) -> Self {
        Self {
            base_currency: base_currency.into(),
            quote_currency: quote_currency.into(),
            open_price: open_price.into(),
            close_price: close_price.into(),
            size: size.into(),
            direction: direction.into(),
            open_time: open_time.into(),
            commission: None,
            close_time: None,
        }
    }

    /// The commission paid (negative for a rebate).
    #[must_use]
    pub fn commission(mut self, commission: impl Into<Numeric>) -> Self {
        self.commission = Some(commission.into());
        self
    }

    /// When the trade closed; without one the trade is open.
    #[must_use]
    pub fn close_time(mut self, close_time: impl Into<TimeInput>) -> Self {
        self.close_time = Some(close_time.into());
        self
    }

    /// The checked trade; zone-less time text is read in `TRADING_ANALYTICS_TIMEZONE` (UTC when
    /// unset).
    ///
    /// # Errors
    ///
    /// The first problem found, in PHP's order: an amount that isn't a number, an unknown
    /// direction, an unreadable time, then a blank currency, a close before the open, a size or
    /// open price of zero or less, or a negative close price.
    pub fn build(self) -> Result<Trade> {
        self.build_in(&TradingAnalyticsConfig::current().time_zone())
    }

    /// [`NewTrade::build`] with zone-less time text read in `timezone`.
    ///
    /// # Errors
    ///
    /// As [`NewTrade::build`].
    pub fn build_in(self, timezone: &TimeZone) -> Result<Trade> {
        let open_price = amount(&self.open_price)?;
        let close_price = amount(&self.close_price)?;
        let size = amount(&self.size)?;
        let direction = match self.direction {
            DirectionInput::Direction(direction) => direction,
            DirectionInput::Text(text) => text.parse()?,
        };
        let open_time = self.open_time.resolve(timezone)?;
        let commission = self.commission.as_ref().map(amount).transpose()?;
        let close_time = self.close_time.map(|time| time.resolve(timezone)).transpose()?;
        Trade::checked(Trade {
            base_currency: self.base_currency,
            quote_currency: self.quote_currency,
            open_price,
            close_price,
            size,
            direction,
            open_time,
            commission,
            close_time,
        })
    }
}

/// An amount at the scale that keeps it exact: its own decimals, at least 10, at most 1000.
fn amount(value: &Numeric) -> Result<NumericValue> {
    NumericValue::at(value, scale_of(value))
}

fn scale_of(value: &Numeric) -> u32 {
    let text = match value {
        Numeric::Value(value) => return value.scale().max(MIN_AMOUNT_SCALE),
        Numeric::Int(value) => value.to_string(),
        Numeric::Float(value) => php::float_to_string(*value),
        Numeric::Text(text) => text.clone(),
    };
    // `^\s*[+-]?\d*(?:\.(\d*))?(?:[eE]([+-]?\d+))?\s*$`: anything else keeps the minimum and
    // is left to the number reader to refuse.
    let body = text.trim_matches([' ', '\t', '\n', '\r', '\u{b}', '\u{c}']);
    let body = body.strip_prefix(['+', '-']).unwrap_or(body);
    let mantissa_end = body.find(['e', 'E']).unwrap_or(body.len());
    let (mantissa, exponent) = body.split_at(mantissa_end);
    let (integer, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(integer) || !digits(fraction) {
        return MIN_AMOUNT_SCALE;
    }
    let exponent = if exponent.is_empty() {
        0
    } else {
        let signed = &exponent[1..];
        let unsigned = signed.strip_prefix(['+', '-']).unwrap_or(signed);
        if unsigned.is_empty() || !digits(unsigned) {
            return MIN_AMOUNT_SCALE;
        }
        php::string_to_int(signed)
    };
    let decimals = i128::try_from(fraction.len()).unwrap_or(i128::MAX) - i128::from(exponent);
    let maximum = i128::from(MAX_SCALE.min(u32::try_from(MAX_EXPONENT).unwrap_or(MAX_SCALE)));
    u32::try_from(decimals.clamp(i128::from(MIN_AMOUNT_SCALE), maximum)).unwrap_or(MIN_AMOUNT_SCALE)
}

impl Trade {
    /// Runs the PHP constructor's checks.
    fn checked(trade: Self) -> Result<Self> {
        let blank = |text: &str| text.trim_matches([' ', '\t', '\n', '\r', '\0', '\u{b}']).is_empty();
        if blank(&trade.base_currency) {
            return Err(TradingAnalyticsError::EmptyCurrency { field: "base currency" });
        }
        if blank(&trade.quote_currency) {
            return Err(TradingAnalyticsError::EmptyCurrency {
                field: "quote currency",
            });
        }
        if let Some(close) = &trade.close_time
            && close.timestamp() < trade.open_time.timestamp()
        {
            return Err(TradingAnalyticsError::CloseBeforeOpen);
        }
        if !trade.size.is_positive_non_zero() {
            return Err(TradingAnalyticsError::NonPositiveSize {
                size: trade.size.to_raw_string(),
            });
        }
        if !trade.open_price.is_positive_non_zero() {
            return Err(TradingAnalyticsError::NonPositiveOpenPrice {
                price: trade.open_price.to_raw_string(),
            });
        }
        if trade.close_price.lt_int(0) {
            return Err(TradingAnalyticsError::NegativeClosePrice {
                price: trade.close_price.to_raw_string(),
            });
        }
        Ok(trade)
    }

    /// A trade from a row of fields (`base_currency`, `quote_currency`, `open_price`,
    /// `close_price`, `size`, `direction`, `open_time`, and the optional `commission` and
    /// `close_time`), zone-less times read in `timezone`, as the PHP `Trade::fromRow` reads an
    /// array.
    ///
    /// Amounts may be strings or numbers, times strings; `null` counts as absent.
    ///
    /// # Errors
    ///
    /// [`TradingAnalyticsError::MissingField`] for a required field that is absent or `null`,
    /// [`TradingAnalyticsError::InvalidField`] for one of the wrong type, then everything
    /// [`NewTrade::build`] checks.
    pub fn from_row(row: &Value, timezone: &TimeZone) -> Result<Self> {
        const REQUIRED: [&str; 7] = [
            "base_currency",
            "quote_currency",
            "open_price",
            "close_price",
            "size",
            "direction",
            "open_time",
        ];
        let empty = Map::new();
        let fields = row.as_object().unwrap_or(&empty);
        let get = |field: &str| fields.get(field).filter(|value| !value.is_null());
        for field in REQUIRED {
            if get(field).is_none() {
                return Err(TradingAnalyticsError::MissingField { field });
            }
        }
        let field = |name: &'static str| get(name).unwrap_or(&Value::Null);
        let mut trade = NewTrade::new(
            text(field("base_currency"), "base_currency")?,
            text(field("quote_currency"), "quote_currency")?,
            number(field("open_price"), "open_price")?,
            number(field("close_price"), "close_price")?,
            number(field("size"), "size")?,
            direction(field("direction"))?,
            time(field("open_time"), "open_time")?,
        );
        if let Some(commission) = get("commission") {
            trade = trade.commission(number(commission, "commission")?);
        }
        if let Some(close_time) = get("close_time") {
            trade = trade.close_time(time(close_time, "close_time")?);
        }
        trade.build_in(timezone)
    }

    /// The base currency (`BTC` in `BTC/USD`).
    pub fn base_currency(&self) -> &str {
        &self.base_currency
    }

    /// The quote currency (`USD` in `BTC/USD`).
    pub fn quote_currency(&self) -> &str {
        &self.quote_currency
    }

    /// The price the trade opened at.
    pub fn open_price(&self) -> &NumericValue {
        &self.open_price
    }

    /// The price the trade closed at (its current price while open).
    pub fn close_price(&self) -> &NumericValue {
        &self.close_price
    }

    /// The size.
    pub fn size(&self) -> &NumericValue {
        &self.size
    }

    /// Which way the trade went.
    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// When the trade opened, in the timezone it was given in.
    pub fn open_time(&self) -> &ZonedDateTime {
        &self.open_time
    }

    /// The commission paid, if any.
    pub fn commission(&self) -> Option<&NumericValue> {
        self.commission.as_ref()
    }

    /// When the trade closed; `None` while it is open.
    pub fn close_time(&self) -> Option<&ZonedDateTime> {
        self.close_time.as_ref()
    }

    /// `BASE/QUOTE`.
    pub fn pair(&self) -> String {
        format!("{}/{}", self.base_currency, self.quote_currency)
    }

    /// Whether the trade closed.
    pub fn is_realized(&self) -> bool {
        self.close_time.is_some()
    }

    /// Whether the trade is still open.
    pub fn is_open(&self) -> bool {
        !self.is_realized()
    }

    /// The widest scale among the trade's amounts.
    fn amount_scale(&self) -> u32 {
        self.open_price
            .scale()
            .max(self.close_price.scale())
            .max(self.size.scale())
            .max(self.commission.as_ref().map_or(0, NumericValue::scale))
    }

    /// The profit or loss, exact (`net` subtracts the commission): at the trade's amount scale,
    /// widened to every decimal the product needs.
    pub fn profit_and_loss(&self, net: bool) -> NumericValue {
        let scale = self.amount_scale();
        let (open, close) = (&self.open_price.value, &self.close_price.value);
        let movement = if self.direction.is_buy() {
            close.sub(open, scale)
        } else {
            open.sub(close, scale)
        };
        let mut pnl = movement.mul(&self.size.value, 2 * scale);
        if net && let Some(commission) = &self.commission {
            pnl = pnl.sub(&commission.value, 2 * scale);
        }
        let decimals = significant_decimals(&pnl);
        NumericValue::from_dec(pnl.at(scale.max(decimals)))
    }

    /// The return on the value at entry (open price × size), at `scale` decimals (at least the
    /// trade's amount scale); as a percentage it is ×100 and rounded to 2 decimals.
    pub fn roi(&self, net: bool, as_percentage: bool, scale: Option<u32>) -> NumericValue {
        let amount_scale = self.amount_scale();
        // At most `MAX_SCALE` decimals, as everywhere else: a larger scale overflowed.
        let scale = scale.unwrap_or(0).min(MAX_SCALE).max(amount_scale);
        let entry = self.open_price.value.mul(&self.size.value, 2 * amount_scale);
        let roi = self
            .profit_and_loss(net)
            .value
            .div(&entry, scale)
            .map_or_else(|| NumericValue::zero_at(scale), NumericValue::from_dec);
        if !as_percentage {
            return roi;
        }
        // ×100 moves the point two places, exactly as `bcmul` does at the ROI's scale. It runs
        // outside the product bound: the ROI itself already passed it, and two more digits
        // must never drop the ×100.
        let mut percentage = NumericValue::from_dec(roi.value.mul(&Dec::from_i64(100), roi.scale()));
        percentage.round_mut(2);
        percentage
    }

    /// The PHP `toArray()` shape: the amounts, times (`Y-m-d H:i:s` in their own timezone),
    /// state, gross and net P&L and ROI.
    pub fn to_array(&self) -> Value {
        json!({
            "base_currency": self.base_currency,
            "quote_currency": self.quote_currency,
            "open_price": self.open_price.to_string(),
            "close_price": self.close_price.to_string(),
            "size": self.size.to_string(),
            "direction": self.direction.as_str(),
            "open_time": date_time_string(&self.open_time),
            "close_time": self.close_time.as_ref().map(date_time_string),
            "commission": self.commission.as_ref().map(ToString::to_string),
            "is_realized": self.is_realized(),
            "is_open": self.is_open(),
            "pnl": {
                "gross": self.profit_and_loss(false).to_string(),
                "net": self.profit_and_loss(true).to_string(),
            },
            "roi": {
                "gross": self.roi(false, true, None).to_string(),
                "net": self.roi(true, true, None).to_string(),
            },
        })
    }

    /// [`Trade::to_array`] as PHP's `json_encode` prints it.
    pub fn to_json(&self) -> String {
        php::json_encode(&self.to_array())
    }
}

/// The decimals a value needs, trailing zeros dropped.
fn significant_decimals(value: &Dec) -> u32 {
    value.normalized().scale
}

impl Serialize for Trade {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        self.to_array().serialize(serializer)
    }
}

/// The type name PHP's `get_debug_type` gives a decoded JSON value.
fn debug_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(number) if number.is_i64() => "int",
        Value::Number(_) => "float",
        Value::String(_) => "string",
        Value::Array(_) | Value::Object(_) => "array",
    }
}

fn text(value: &Value, field: &'static str) -> Result<String> {
    match value {
        Value::String(text) => Ok(text.clone()),
        other => Err(TradingAnalyticsError::InvalidField {
            field,
            expected: "a string",
            got: debug_type(other),
        }),
    }
}

fn number(value: &Value, field: &'static str) -> Result<Numeric> {
    match value {
        Value::String(text) => Ok(Numeric::Text(text.clone())),
        Value::Number(number) => Ok(number
            .as_i64()
            .map_or_else(|| Numeric::Float(number.as_f64().unwrap_or(f64::NAN)), Numeric::Int)),
        other => Err(TradingAnalyticsError::InvalidField {
            field,
            expected: "a number or numeric string",
            got: debug_type(other),
        }),
    }
}

fn direction(value: &Value) -> Result<DirectionInput> {
    match value {
        Value::String(text) => Ok(DirectionInput::Text(text.clone())),
        other => Err(TradingAnalyticsError::InvalidField {
            field: "direction",
            expected: "'buy', 'sell' or a string-backed enum",
            got: debug_type(other),
        }),
    }
}

fn time(value: &Value, field: &'static str) -> Result<TimeInput> {
    match value {
        Value::String(text) => Ok(TimeInput::Text(text.clone())),
        other => Err(TradingAnalyticsError::InvalidField {
            field,
            expected: "a date string or DateTimeInterface",
            got: debug_type(other),
        }),
    }
}

/// A type the engine reads trades from: a [`Trade`], a [`NewTrade`], a JSON row, or a host's own
/// row or model (implement it to map your columns).
///
/// ```
/// use laravel::time::tz::TimeZone;
/// use trading_analytics_for_rust_laravel::{Direction, IntoTrade, NewTrade, Trade, TradingAnalyticsError};
///
/// struct Fill {
///     symbol: (String, String),
///     entry: String,
///     exit: Option<String>,
///     quantity: String,
///     opened_at: String,
/// }
///
/// impl IntoTrade for Fill {
///     fn into_trade(self, timezone: &TimeZone) -> Result<Trade, TradingAnalyticsError> {
///         let price = self.exit.clone().unwrap_or_else(|| self.entry.clone());
///         NewTrade::new(self.symbol.0, self.symbol.1, self.entry, price, self.quantity, Direction::Buy, self.opened_at)
///             .build_in(timezone)
///     }
/// }
/// ```
pub trait IntoTrade {
    /// The trade, zone-less time text read in `timezone` (the run's timezone).
    ///
    /// # Errors
    ///
    /// When the values don't make a valid trade.
    fn into_trade(self, timezone: &TimeZone) -> Result<Trade>;
}

impl IntoTrade for Trade {
    fn into_trade(self, _: &TimeZone) -> Result<Trade> {
        Ok(self)
    }
}

impl IntoTrade for &Trade {
    fn into_trade(self, _: &TimeZone) -> Result<Trade> {
        Ok(self.clone())
    }
}

impl IntoTrade for NewTrade {
    fn into_trade(self, timezone: &TimeZone) -> Result<Trade> {
        self.build_in(timezone)
    }
}

impl IntoTrade for Value {
    fn into_trade(self, timezone: &TimeZone) -> Result<Trade> {
        Trade::from_row(&self, timezone)
    }
}

impl IntoTrade for &Value {
    fn into_trade(self, timezone: &TimeZone) -> Result<Trade> {
        Trade::from_row(self, timezone)
    }
}

impl<T: IntoTrade, E: Into<TradingAnalyticsError>> IntoTrade for std::result::Result<T, E> {
    fn into_trade(self, timezone: &TimeZone) -> Result<Trade> {
        self.map_err(Into::into)?.into_trade(timezone)
    }
}
