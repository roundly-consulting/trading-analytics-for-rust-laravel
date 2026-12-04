//! [`Metric`]: the twenty calculators a run can select.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::TradingAnalyticsError;

/// A calculator (the PHP `Analytics\*` classes), in the canonical run order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Metric {
    /// Trades per direction and currency.
    Counts,
    /// Summed sizes.
    TradingVolume,
    /// Summed value at entry (size × open price).
    TradingValue,
    /// Summed commissions.
    Commissions,
    /// The open trades' gross P&L.
    UnrealizedGrossProfitAndLoss,
    /// The open trades' net P&L.
    UnrealizedNetProfitAndLoss,
    /// The closed trades' gross P&L.
    RealizedGrossProfitAndLoss,
    /// The closed trades' net P&L.
    RealizedNetProfitAndLoss,
    /// Winning trades and the win ratio.
    Wins,
    /// Gross profits ÷ |gross losses|.
    ProfitFactor,
    /// The compounded gross return.
    GrossCumulativeReturn,
    /// The compounded net return.
    NetCumulativeReturn,
    /// How often trades open.
    TradingFrequency,
    /// How long closed trades lasted.
    TradesDuration,
    /// The longest winning and losing streaks.
    Streaks,
    /// The expected profit per closed trade.
    Expectancy,
    /// The average win over the average loss.
    RiskRewardRatio,
    /// Win rates per day, week or month.
    WinRateByPeriod,
    /// The largest fall from a peak.
    MaxDrawdown,
    /// The Sharpe and Sortino ratios.
    RiskAdjustedReturns,
}

impl Metric {
    /// Every metric, in the order a run computes them.
    pub const ALL: [Self; 20] = [
        Self::Counts,
        Self::TradingVolume,
        Self::TradingValue,
        Self::Commissions,
        Self::UnrealizedGrossProfitAndLoss,
        Self::UnrealizedNetProfitAndLoss,
        Self::RealizedGrossProfitAndLoss,
        Self::RealizedNetProfitAndLoss,
        Self::Wins,
        Self::ProfitFactor,
        Self::GrossCumulativeReturn,
        Self::NetCumulativeReturn,
        Self::TradingFrequency,
        Self::TradesDuration,
        Self::Streaks,
        Self::Expectancy,
        Self::RiskRewardRatio,
        Self::WinRateByPeriod,
        Self::MaxDrawdown,
        Self::RiskAdjustedReturns,
    ];

    /// The metric's name, as PHP's class basename (`ProfitFactor`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Counts => "Counts",
            Self::TradingVolume => "TradingVolume",
            Self::TradingValue => "TradingValue",
            Self::Commissions => "Commissions",
            Self::UnrealizedGrossProfitAndLoss => "UnrealizedGrossProfitAndLoss",
            Self::UnrealizedNetProfitAndLoss => "UnrealizedNetProfitAndLoss",
            Self::RealizedGrossProfitAndLoss => "RealizedGrossProfitAndLoss",
            Self::RealizedNetProfitAndLoss => "RealizedNetProfitAndLoss",
            Self::Wins => "Wins",
            Self::ProfitFactor => "ProfitFactor",
            Self::GrossCumulativeReturn => "GrossCumulativeReturn",
            Self::NetCumulativeReturn => "NetCumulativeReturn",
            Self::TradingFrequency => "TradingFrequency",
            Self::TradesDuration => "TradesDuration",
            Self::Streaks => "Streaks",
            Self::Expectancy => "Expectancy",
            Self::RiskRewardRatio => "RiskRewardRatio",
            Self::WinRateByPeriod => "WinRateByPeriod",
            Self::MaxDrawdown => "MaxDrawdown",
            Self::RiskAdjustedReturns => "RiskAdjustedReturns",
        }
    }

    /// Whether the metric follows the order trades close in (so the run refuses trades that
    /// arrive out of that order).
    pub fn is_sequential(self) -> bool {
        matches!(
            self,
            Self::GrossCumulativeReturn | Self::NetCumulativeReturn | Self::Streaks | Self::MaxDrawdown
        )
    }

    /// The metrics this one is computed from, which selecting it pulls in.
    pub fn dependencies(self) -> &'static [Self] {
        match self {
            Self::ProfitFactor | Self::Expectancy | Self::RiskRewardRatio => &[Self::RealizedGrossProfitAndLoss],
            _ => &[],
        }
    }
}

impl fmt::Display for Metric {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

impl FromStr for Metric {
    type Err = TradingAnalyticsError;

    /// A metric by its name (`ProfitFactor`).
    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|metric| metric.name() == name)
            .ok_or_else(|| TradingAnalyticsError::UnknownMetric { name: name.to_owned() })
    }
}
