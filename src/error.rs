//! The package's errors (the PHP `TradingAnalyticsException` family).

/// Everything the package can fail with.
#[derive(Debug, Clone, thiserror::Error, laravel::errors::Status)]
pub enum TradingAnalyticsError {
    /// Text that isn't a number, or a NaN/INF float (the PHP
    /// `InvalidNumericOperationException::nonNumericValue`).
    #[error("The value [{value}] is not numeric and cannot be used in a numeric operation.")]
    #[status(422)]
    NonNumericValue {
        /// The refused value.
        value: String,
    },

    /// An exponent above 1000 in `1e…` input (`InvalidNumericOperationException::outOfRange`).
    #[error("The value [{value}] is too large to expand into a decimal; exponents above 1000 are not supported.")]
    #[status(422)]
    OutOfRange {
        /// The refused value.
        value: String,
    },

    /// A fractional exponent (`InvalidNumericOperationException::fractionalExponent`).
    #[error("The exponent [{exponent}] must be an integer; fractional exponents are not supported by bcmath.")]
    #[status(422)]
    FractionalExponent {
        /// The refused exponent.
        exponent: String,
    },

    /// A division by zero (the PHP `DivisionByZeroException`).
    #[error("Cannot divide a numeric value by zero.")]
    #[status(422)]
    DivisionByZero,

    /// A scale above 1000 (PHP refuses only a negative scale, which `u32` can't hold).
    #[error("The scale [{scale}] must be between 0 and 1000.")]
    #[status(422)]
    InvalidScale {
        /// The refused scale.
        scale: u32,
    },

    /// Numeric text longer than [`crate::numeric::MAX_INPUT_LENGTH`] bytes (Rust only).
    #[error("A numeric value of {length} characters is too long; at most 100000 are accepted.")]
    #[status(422)]
    InputTooLong {
        /// The text's length in bytes.
        length: usize,
    },

    /// A product or power that would outgrow the digits the package computes (Rust only).
    #[error("The result is too large: {what}.")]
    #[status(422)]
    ResultTooLarge {
        /// What grew too large.
        what: String,
    },

    /// A blank currency symbol (`InvalidTradeException::emptyCurrency`).
    #[error("A trade's {field} must be a non-empty currency symbol.")]
    #[status(422)]
    EmptyCurrency {
        /// `base currency` or `quote currency`.
        field: &'static str,
    },

    /// A close before the open (`InvalidTradeException::closeBeforeOpen`).
    #[error("A trade's close time cannot be before its open time.")]
    #[status(422)]
    CloseBeforeOpen,

    /// A size of zero or less (`InvalidTradeException::nonPositiveSize`).
    #[error("A trade's size must be greater than 0; got '{size}'.")]
    #[status(422)]
    NonPositiveSize {
        /// The size, as read.
        size: String,
    },

    /// An open price of zero or less (`InvalidTradeException::nonPositiveOpenPrice`).
    #[error("A trade's open price must be greater than 0; got '{price}'.")]
    #[status(422)]
    NonPositiveOpenPrice {
        /// The price, as read.
        price: String,
    },

    /// A negative close price (`InvalidTradeException::negativeClosePrice`).
    #[error("A trade's close price cannot be negative; got '{price}'.")]
    #[status(422)]
    NegativeClosePrice {
        /// The price, as read.
        price: String,
    },

    /// A row without a required field (`InvalidTradeException::missingField`).
    #[error("A trade is missing the required '{field}' field.")]
    #[status(422)]
    MissingField {
        /// The field.
        field: &'static str,
    },

    /// A row field of the wrong type (`InvalidTradeException::invalidField`).
    #[error("A trade's '{field}' field must be {expected}; got {got}.")]
    #[status(422)]
    InvalidField {
        /// The field.
        field: &'static str,
        /// What it must be.
        expected: &'static str,
        /// The type it has, named as PHP's `get_debug_type` names it.
        got: &'static str,
    },

    /// A direction other than `buy` or `sell` (`InvalidTradeException::invalidDirection`).
    #[error("'{value}' is not a valid trade direction; expected one of: buy, sell.")]
    #[status(422)]
    InvalidDirection {
        /// The refused direction.
        value: String,
    },

    /// A win-rate period other than `daily`, `weekly` or `monthly` (PHP's `Period::from` throws a
    /// `ValueError`).
    #[error("'{value}' is not a valid win-rate period; expected one of: daily, weekly, monthly.")]
    #[status(422)]
    InvalidPeriod {
        /// The refused period.
        value: String,
    },

    /// A time text the package can't read (PHP throws Carbon's `InvalidFormatException`).
    #[error("Could not parse '{value}' as a date and time.")]
    #[status(422)]
    InvalidTime {
        /// The refused text.
        value: String,
    },

    /// Trades that don't arrive in the order they closed
    /// (`UnorderedTradeSourceException::outOfOrder`).
    #[error(
        "Trade analytics follow the order trades close in, but a trade closed at [{closed_at}] arrived after one closed at [{previous}]. Order the source by close time, e.g. ->orderBy('close_time')->orderBy('id'), or sort the collection with ->sortBy('close_time')."
    )]
    #[status(422)]
    OutOfOrder {
        /// When the earlier-read trade closed (`Y-m-d H:i:s`, in its own timezone).
        previous: String,
        /// When the late trade closed.
        closed_at: String,
    },

    /// A metric name that isn't one of the twenty (`UnknownCalculatorException`).
    #[error("The metric [{name}] is not a valid analytics calculator.")]
    #[status(422)]
    UnknownMetric {
        /// The refused name.
        name: String,
    },

    /// The configuration is invalid (PHP's `InvalidConfigurationException` messages).
    #[error("{0}")]
    InvalidConfiguration(String),

    /// A failure from the host's trade source.
    #[error("{0}")]
    Framework(laravel::Error),
}

impl From<laravel::Error> for TradingAnalyticsError {
    fn from(error: laravel::Error) -> Self {
        Self::lift(error)
    }
}

impl TradingAnalyticsError {
    /// The error as it is, when a framework error wraps one.
    #[must_use]
    pub fn lift(error: laravel::Error) -> Self {
        error.downcast_ref::<Self>().cloned().unwrap_or(Self::Framework(error))
    }

    /// The error as a framework error, for `?` in a handler, job or `boot`. A host source's
    /// own error comes back unwrapped, with its status and type.
    pub fn into_framework(self) -> laravel::Error {
        match self {
            Self::Framework(error) => error,
            other => laravel::Error::from(other),
        }
    }
}

/// The package's result.
pub type Result<T, E = TradingAnalyticsError> = std::result::Result<T, E>;
