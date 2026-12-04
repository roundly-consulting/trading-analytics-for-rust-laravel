//! The trade direction and the win-rate period.

use std::fmt;
use std::str::FromStr;

use enums_for_rust_laravel::Helpers;
use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::error::TradingAnalyticsError;

/// Which way a trade went (the PHP `Direction` enum).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Helpers)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Bought: profits when the price rises.
    Buy,
    /// Sold: profits when the price falls.
    Sell,
}

impl Direction {
    /// `buy` or `sell`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Buy => "buy",
            Self::Sell => "sell",
        }
    }

    /// Whether the trade bought.
    pub fn is_buy(self) -> bool {
        self == Self::Buy
    }

    /// Whether the trade sold.
    pub fn is_sell(self) -> bool {
        self == Self::Sell
    }
}

impl fmt::Display for Direction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for Direction {
    type Err = TradingAnalyticsError;

    /// `buy` or `sell`, exactly (`BUY` is refused, as in PHP).
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "buy" => Ok(Self::Buy),
            "sell" => Ok(Self::Sell),
            _ => Err(TradingAnalyticsError::InvalidDirection {
                value: value.to_owned(),
            }),
        }
    }
}

/// The buckets win rates are grouped into (the PHP `Period` enum).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Helpers)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    /// One bucket per day: `2024-01-31`.
    #[default]
    Daily,
    /// One bucket per ISO week: `2024-W05`.
    Weekly,
    /// One bucket per month: `2024-01`.
    Monthly,
}

impl Period {
    /// `daily`, `weekly` or `monthly`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }

    /// The bucket `moment` falls in, read in `timezone` (PHP's `Y-m-d`, `o-\WW` or `Y-m`).
    pub fn bucket_for(self, moment: Timestamp, timezone: &TimeZone) -> String {
        let local = moment.to_zoned_datetime(timezone.clone());
        let year = |year: i16| {
            let sign = if year < 0 { "-" } else { "" };
            format!("{sign}{:04}", year.unsigned_abs())
        };
        match self {
            Self::Daily => format!("{}-{:02}-{:02}", year(local.year()), local.month(), local.day()),
            Self::Weekly => {
                let week = local.iso_week_date();
                // PHP's `o` prints the ISO year unpadded (`999-W24`), unlike `Y`.
                format!("{}-W{:02}", week.year(), week.week())
            }
            Self::Monthly => format!("{}-{:02}", year(local.year()), local.month()),
        }
    }
}

impl fmt::Display for Period {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for Period {
    type Err = TradingAnalyticsError;

    /// `daily`, `weekly` or `monthly`, exactly.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "daily" => Ok(Self::Daily),
            "weekly" => Ok(Self::Weekly),
            "monthly" => Ok(Self::Monthly),
            _ => Err(TradingAnalyticsError::InvalidConfiguration(format!(
                "Configuration value [trading-analytics.win_rate_period] must be one of [daily, weekly, monthly], [{value}] given."
            ))),
        }
    }
}
