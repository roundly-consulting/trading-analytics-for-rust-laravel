use laravel::config::Section;
use laravel::context::Context;
use laravel::time::tz::TimeZone;

use crate::Period;
use crate::error::{Result, TradingAnalyticsError};
use crate::numeric::MAX_SCALE;

/// The package's settings, read from the environment (the PHP twin's `config/trading-analytics.php`).
#[derive(Clone, Debug, Section)]
pub struct TradingAnalyticsConfig {
    /// The decimals amounts are kept at (`TRADING_ANALYTICS_SCALE`): a whole number from 0 to
    /// 1000; unset or blank means 10.
    #[env("TRADING_ANALYTICS_SCALE")]
    pub scale: Option<String>,

    /// The win-rate bucket (`TRADING_ANALYTICS_WIN_RATE_PERIOD`): `daily`, `weekly` or
    /// `monthly`; unset or blank means `daily`.
    #[env("TRADING_ANALYTICS_WIN_RATE_PERIOD")]
    pub win_rate_period: Option<String>,

    /// The timezone win-rate buckets and zone-less time text are read in
    /// (`TRADING_ANALYTICS_TIMEZONE`, PHP's app timezone); unset or blank means UTC.
    #[env("TRADING_ANALYTICS_TIMEZONE")]
    pub timezone: Option<String>,
}

impl TradingAnalyticsConfig {
    /// The running application's settings; the defaults outside one.
    pub fn current() -> Self {
        Context::current()
            .and_then(|_| laravel::config().get::<Self>().cloned())
            .unwrap_or_default()
    }

    /// The scale: 10 when unset or blank.
    ///
    /// # Errors
    ///
    /// [`TradingAnalyticsError::InvalidConfiguration`] for anything but a whole number from 0
    /// to 1000 (`08` and ` 8 ` read 8; `+8`, `1e1` and `10.5` don't).
    pub fn scale(&self) -> Result<u32> {
        const KEY: &str = "trading-analytics.scale";
        let Some(raw) = self.scale.as_deref().filter(|raw| !raw.trim().is_empty()) else {
            return Ok(10);
        };
        let trimmed = raw.trim();
        let unsigned = trimmed.strip_prefix('-').unwrap_or(trimmed);
        let value = (!unsigned.is_empty() && unsigned.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| trimmed.parse::<i64>().ok())
            .flatten()
            .ok_or_else(|| {
                invalid(format!(
                    "Configuration value [{KEY}] must be an integer, [{raw}] given."
                ))
            })?;
        if value < 0 {
            return Err(invalid(format!(
                "Configuration value [{KEY}] must be at least 0, [{raw}] given."
            )));
        }
        u32::try_from(value)
            .ok()
            .filter(|scale| *scale <= MAX_SCALE)
            .ok_or_else(|| {
                invalid(format!(
                    "Configuration value [{KEY}] must be at most {MAX_SCALE}, [{raw}] given."
                ))
            })
    }

    /// The win-rate period: daily when unset or blank.
    ///
    /// # Errors
    ///
    /// [`TradingAnalyticsError::InvalidConfiguration`] for anything but `daily`, `weekly` or
    /// `monthly`, exactly.
    pub fn win_rate_period(&self) -> Result<Period> {
        match self.win_rate_period.as_deref().filter(|raw| !raw.trim().is_empty()) {
            None => Ok(Period::Daily),
            Some(raw) => raw.parse().map_err(|_| {
                invalid(format!(
                    "Configuration value [trading-analytics.win_rate_period] must be one of [daily, weekly, monthly], [{raw}] given."
                ))
            }),
        }
    }

    /// The timezone: UTC when unset, blank or unknown ([`TradingAnalyticsConfig::validate`]
    /// refuses an unknown one at boot).
    pub fn time_zone(&self) -> TimeZone {
        self.timezone_name()
            .and_then(|name| TimeZone::get(name).ok())
            .unwrap_or(TimeZone::UTC)
    }

    fn timezone_name(&self) -> Option<&str> {
        self.timezone.as_deref().map(str::trim).filter(|name| !name.is_empty())
    }

    /// Checks every setting.
    ///
    /// # Errors
    ///
    /// [`TradingAnalyticsError::InvalidConfiguration`] naming the first setting that doesn't read.
    pub fn validate(&self) -> Result<()> {
        self.scale()?;
        self.win_rate_period()?;
        if let Some(name) = self.timezone_name()
            && TimeZone::get(name).is_err()
        {
            return Err(invalid(format!(
                "Configuration value [trading-analytics.timezone] must be a timezone name, [{name}] given."
            )));
        }
        Ok(())
    }
}

fn invalid(message: String) -> TradingAnalyticsError {
    TradingAnalyticsError::InvalidConfiguration(message)
}
