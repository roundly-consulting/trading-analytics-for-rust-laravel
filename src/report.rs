//! [`Report`]: every figure a run computed.

use serde::{Serialize, Serializer};
use serde_json::Value;

use crate::php;
use crate::results::{
    CumulativeReturn, Expectancy, MaxDrawdown, NumericByCurrency, NumericDirectionalAggregatesByCurrency,
    NumericDirectionalByCurrency, ProfitAndLoss, RiskAdjustedReturns, RiskRewardRatio, Streaks, TradingFrequency,
    WinRateByPeriod, Wins,
};

/// The figures of one run (the PHP `Analytics` results). A figure no selected metric computes is
/// `None`, and left out of [`Report::to_array`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    /// Trades per direction and currency.
    pub counts: Option<NumericDirectionalByCurrency>,
    /// Winning trades and the win ratio.
    pub wins: Option<Wins>,
    /// Summed sizes.
    pub volume: Option<NumericDirectionalAggregatesByCurrency>,
    /// Summed value at entry.
    pub value: Option<NumericDirectionalAggregatesByCurrency>,
    /// Summed commissions.
    pub commission: Option<NumericDirectionalAggregatesByCurrency>,
    /// The open trades' P&L.
    pub unrealized_profit_and_loss: Option<ProfitAndLoss>,
    /// The closed trades' P&L.
    pub realized_profit_and_loss: Option<ProfitAndLoss>,
    /// Gross profits ÷ |gross losses|, at 2 decimals.
    pub profit_factor: Option<NumericByCurrency>,
    /// The compounded gross and net return, in percent.
    pub cumulative_return: Option<CumulativeReturn>,
    /// How often trades open.
    pub frequency: Option<TradingFrequency>,
    /// How long closed trades lasted, in seconds.
    pub duration: Option<NumericDirectionalAggregatesByCurrency>,
    /// The longest winning and losing streaks.
    pub streaks: Option<Streaks>,
    /// The expected profit per closed trade.
    pub expectancy: Option<Expectancy>,
    /// The average win over the average loss.
    pub risk_reward_ratio: Option<RiskRewardRatio>,
    /// Win rates per day, week or month.
    pub win_rate_by_period: Option<WinRateByPeriod>,
    /// The largest fall from a peak.
    pub max_drawdown: Option<MaxDrawdown>,
    /// The Sharpe and Sortino ratios.
    pub risk_adjusted_returns: Option<RiskAdjustedReturns>,
}

impl Report {
    /// The PHP `Analytics::toArray()` shape: every computed figure under its key, in PHP's order.
    pub fn to_array(&self) -> Value {
        let mut entries: Vec<(String, Value)> = Vec::new();
        let mut put = |key: &str, value: Option<Value>| {
            if let Some(value) = value {
                entries.push((key.to_owned(), value));
            }
        };
        put(
            "counts",
            self.counts.as_ref().map(NumericDirectionalByCurrency::to_array),
        );
        put("wins", self.wins.as_ref().map(Wins::to_array));
        put(
            "volume",
            self.volume
                .as_ref()
                .map(NumericDirectionalAggregatesByCurrency::to_array),
        );
        put(
            "value",
            self.value
                .as_ref()
                .map(NumericDirectionalAggregatesByCurrency::to_array),
        );
        put(
            "commission",
            self.commission
                .as_ref()
                .map(NumericDirectionalAggregatesByCurrency::to_array),
        );
        let mut profit_and_loss = Vec::new();
        if let Some(unrealized) = &self.unrealized_profit_and_loss {
            profit_and_loss.push(("unrealized".to_owned(), unrealized.to_array()));
        }
        if let Some(realized) = &self.realized_profit_and_loss {
            profit_and_loss.push(("realized".to_owned(), realized.to_array()));
        }
        put(
            "profit_and_loss",
            (!profit_and_loss.is_empty()).then(|| php::array(profit_and_loss)),
        );
        put(
            "profit_factor",
            self.profit_factor.as_ref().map(NumericByCurrency::to_array),
        );
        put(
            "cumulative_return",
            self.cumulative_return.as_ref().map(CumulativeReturn::to_array),
        );
        put("frequency", self.frequency.as_ref().map(TradingFrequency::to_array));
        put(
            "duration",
            self.duration
                .as_ref()
                .map(NumericDirectionalAggregatesByCurrency::to_array),
        );
        put("streaks", self.streaks.as_ref().map(Streaks::to_array));
        put("expectancy", self.expectancy.as_ref().map(Expectancy::to_array));
        put(
            "risk_reward_ratio",
            self.risk_reward_ratio.as_ref().map(RiskRewardRatio::to_array),
        );
        put(
            "win_rate_by_period",
            self.win_rate_by_period.as_ref().map(WinRateByPeriod::to_array),
        );
        put("max_drawdown", self.max_drawdown.as_ref().map(MaxDrawdown::to_array));
        put(
            "risk_adjusted_returns",
            self.risk_adjusted_returns.as_ref().map(RiskAdjustedReturns::to_array),
        );
        php::array(entries)
    }

    /// [`Report::to_array`] as PHP's `json_encode` prints it, byte for byte.
    pub fn to_json(&self) -> String {
        php::json_encode(&self.to_array())
    }
}

impl Serialize for Report {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_array().serialize(serializer)
    }
}
