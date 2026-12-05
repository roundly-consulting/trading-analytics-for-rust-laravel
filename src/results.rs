//! The figures a run reports (the PHP `DataTransferObjects` and `Results`).
//!
//! Each `to_array()` gives PHP's `toArray()` shape: the same keys in the same order, and PHP's
//! array rules for the per-key maps (an empty map is `[]`, keys `0`, `1`, … in order are a list).

use std::collections::HashMap;

use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::numeric::NumericValue;
use crate::{Period, php};

/// A keyed map as PHP prints it.
fn map_to_array<T>(items: &IndexMap<String, T>, convert: impl Fn(&T) -> Value) -> Value {
    php::array(items.iter().map(|(key, item)| (key.clone(), convert(item))).collect())
}

/// The value as PHP's `(string)` cast prints it: prefix, digits, suffix.
fn text(value: &NumericValue) -> Value {
    Value::String(value.to_string())
}

/// A running total with its count, average and extremes (the PHP `NumericAggregates`).
#[derive(Debug, Clone, PartialEq)]
pub struct NumericAggregates {
    /// The sum (the compounded growth, for cumulative returns).
    pub total: NumericValue,
    /// How many values were recorded.
    pub count: u64,
    /// The average.
    pub average: NumericValue,
    /// The power of ten the compounded average's mantissa is scaled by (cumulative returns).
    pub(crate) average_exponent: i64,
    /// The highest value.
    pub highest: NumericValue,
    /// The pair the highest value came from.
    pub highest_pair: String,
    /// The lowest value.
    pub lowest: NumericValue,
    /// The pair the lowest value came from.
    pub lowest_pair: String,
    has_extremes: bool,
}

impl NumericAggregates {
    pub(crate) fn new(scale: u32) -> Self {
        Self {
            total: NumericValue::zero_at(scale),
            count: 0,
            average: NumericValue::zero_at(scale),
            average_exponent: 0,
            highest: NumericValue::zero_at(scale),
            highest_pair: String::new(),
            lowest: NumericValue::zero_at(scale),
            lowest_pair: String::new(),
            has_extremes: false,
        }
    }

    /// Adds `value` from `pair`.
    pub(crate) fn record(&mut self, value: &NumericValue, pair: &str) {
        self.count += 1;
        self.total.add_mut(value);
        self.track_extremes(value, pair);
    }

    pub(crate) fn track_extremes(&mut self, value: &NumericValue, pair: &str) {
        if !self.has_extremes || value.gt(&self.highest) {
            self.highest.set(value);
            pair.clone_into(&mut self.highest_pair);
        }
        if !self.has_extremes || value.lt(&self.lowest) {
            self.lowest.set(value);
            pair.clone_into(&mut self.lowest_pair);
        }
        self.has_extremes = true;
    }

    /// `{total, average, highest: {value, pair}, lowest: {value, pair}}`.
    pub fn to_array(&self) -> Value {
        json!({
            "total": text(&self.total),
            "average": text(&self.average),
            "highest": {"value": text(&self.highest), "pair": self.highest_pair},
            "lowest": {"value": text(&self.lowest), "pair": self.lowest_pair},
        })
    }
}

/// A figure overall, per pair, per base and per quote currency (the PHP `NumericByCurrency`).
#[derive(Debug, Clone, PartialEq)]
pub struct NumericByCurrency {
    scale: u32,
    /// Over every trade.
    pub total: NumericValue,
    /// Per base currency.
    pub per_base_currency: IndexMap<String, NumericValue>,
    /// Per quote currency.
    pub per_quote_currency: IndexMap<String, NumericValue>,
    /// Per pair (`BASE/QUOTE`).
    pub per_pair: IndexMap<String, NumericValue>,
}

impl NumericByCurrency {
    pub(crate) fn new(scale: u32) -> Self {
        Self {
            scale,
            total: NumericValue::zero_at(scale),
            per_base_currency: IndexMap::new(),
            per_quote_currency: IndexMap::new(),
            per_pair: IndexMap::new(),
        }
    }

    /// The figure for one pair (`BASE/QUOTE`), added at zero when no trade fed it yet (PHP's
    /// `forPair()`).
    pub fn for_pair(&mut self, pair: &str) -> &mut NumericValue {
        let scale = self.scale;
        self.per_pair
            .entry(pair.to_owned())
            .or_insert_with(|| NumericValue::zero_at(scale))
    }

    /// The figure for one base currency, added at zero when no trade fed it yet (PHP's
    /// `forBaseCurrency()`).
    pub fn for_base_currency(&mut self, currency: &str) -> &mut NumericValue {
        let scale = self.scale;
        self.per_base_currency
            .entry(currency.to_owned())
            .or_insert_with(|| NumericValue::zero_at(scale))
    }

    /// The figure for one quote currency, added at zero when no trade fed it yet (PHP's
    /// `forQuoteCurrency()`).
    pub fn for_quote_currency(&mut self, currency: &str) -> &mut NumericValue {
        let scale = self.scale;
        self.per_quote_currency
            .entry(currency.to_owned())
            .or_insert_with(|| NumericValue::zero_at(scale))
    }

    /// `{total, per_pair, per_base_currency, per_quote_currency}`, each value printed.
    pub fn to_array(&self) -> Value {
        json!({
            "total": text(&self.total),
            "per_pair": map_to_array(&self.per_pair, text),
            "per_base_currency": map_to_array(&self.per_base_currency, text),
            "per_quote_currency": map_to_array(&self.per_quote_currency, text),
        })
    }
}

/// A figure in total and per direction (the PHP `NumericByDirections`).
#[derive(Debug, Clone, PartialEq)]
pub struct NumericByDirections {
    /// Both directions.
    pub total: NumericValue,
    /// Buys.
    pub buy: NumericValue,
    /// Sells.
    pub sell: NumericValue,
}

impl NumericByDirections {
    pub(crate) fn new(scale: u32) -> Self {
        Self {
            total: NumericValue::zero_at(scale),
            buy: NumericValue::zero_at(scale),
            sell: NumericValue::zero_at(scale),
        }
    }

    pub(crate) fn side(&mut self, buy: bool) -> &mut NumericValue {
        if buy { &mut self.buy } else { &mut self.sell }
    }

    /// `{total, buy, sell}`.
    pub fn to_array(&self) -> Value {
        json!({"total": text(&self.total), "buy": text(&self.buy), "sell": text(&self.sell)})
    }
}

/// Aggregates in total and per direction (the PHP `NumericDirectionalAggregates`).
#[derive(Debug, Clone, PartialEq)]
pub struct NumericDirectionalAggregates {
    /// Both directions.
    pub total: NumericAggregates,
    /// Buys.
    pub buy: NumericAggregates,
    /// Sells.
    pub sell: NumericAggregates,
}

impl NumericDirectionalAggregates {
    pub(crate) fn new(scale: u32) -> Self {
        Self {
            total: NumericAggregates::new(scale),
            buy: NumericAggregates::new(scale),
            sell: NumericAggregates::new(scale),
        }
    }

    pub(crate) fn side(&mut self, buy: bool) -> &mut NumericAggregates {
        if buy { &mut self.buy } else { &mut self.sell }
    }

    /// `{total, buy, sell}`.
    pub fn to_array(&self) -> Value {
        json!({"total": self.total.to_array(), "buy": self.buy.to_array(), "sell": self.sell.to_array()})
    }
}

/// Directional aggregates overall, per pair, per base and per quote currency (the PHP
/// `NumericDirectionalAggregatesByCurrency`: volume, value, commission, P&L, durations and
/// cumulative returns).
#[derive(Debug, Clone, PartialEq)]
pub struct NumericDirectionalAggregatesByCurrency {
    scale: u32,
    /// Over every trade.
    pub global: NumericDirectionalAggregates,
    /// Per base currency.
    pub per_base_currency: IndexMap<String, NumericDirectionalAggregates>,
    /// Per quote currency.
    pub per_quote_currency: IndexMap<String, NumericDirectionalAggregates>,
    /// Per pair.
    pub per_pair: IndexMap<String, NumericDirectionalAggregates>,
}

impl NumericDirectionalAggregatesByCurrency {
    pub(crate) fn new(scale: u32) -> Self {
        Self {
            scale,
            global: NumericDirectionalAggregates::new(scale),
            per_base_currency: IndexMap::new(),
            per_quote_currency: IndexMap::new(),
            per_pair: IndexMap::new(),
        }
    }

    /// The aggregates for one pair (`BASE/QUOTE`), added empty when no trade fed it yet (PHP's
    /// `forPair()`).
    pub fn for_pair(&mut self, pair: &str) -> &mut NumericDirectionalAggregates {
        let scale = self.scale;
        self.per_pair
            .entry(pair.to_owned())
            .or_insert_with(|| NumericDirectionalAggregates::new(scale))
    }

    /// The aggregates for one base currency, added empty when no trade fed it yet (PHP's
    /// `forBaseCurrency()`).
    pub fn for_base_currency(&mut self, currency: &str) -> &mut NumericDirectionalAggregates {
        let scale = self.scale;
        self.per_base_currency
            .entry(currency.to_owned())
            .or_insert_with(|| NumericDirectionalAggregates::new(scale))
    }

    /// The aggregates for one quote currency, added empty when no trade fed it yet (PHP's
    /// `forQuoteCurrency()`).
    pub fn for_quote_currency(&mut self, currency: &str) -> &mut NumericDirectionalAggregates {
        let scale = self.scale;
        self.per_quote_currency
            .entry(currency.to_owned())
            .or_insert_with(|| NumericDirectionalAggregates::new(scale))
    }

    /// The four aggregates a trade feeds: overall, its pair, its base and its quote currency.
    pub(crate) fn scopes(&mut self, pair: &str, base: &str, quote: &str) -> [&mut NumericDirectionalAggregates; 4] {
        let scale = self.scale;
        let fresh = || NumericDirectionalAggregates::new(scale);
        [
            &mut self.global,
            self.per_pair.entry(pair.to_owned()).or_insert_with(fresh),
            self.per_base_currency.entry(base.to_owned()).or_insert_with(fresh),
            self.per_quote_currency.entry(quote.to_owned()).or_insert_with(fresh),
        ]
    }

    /// Every aggregate: overall, then per pair, base and quote currency.
    pub(crate) fn every_mut(&mut self) -> impl Iterator<Item = &mut NumericDirectionalAggregates> {
        std::iter::once(&mut self.global)
            .chain(self.per_pair.values_mut())
            .chain(self.per_base_currency.values_mut())
            .chain(self.per_quote_currency.values_mut())
    }

    /// `{global, per_pair, per_base_currency, per_quote_currency}`; a key no trade fed is left
    /// out.
    pub fn to_array(&self) -> Value {
        let recorded = |items: &IndexMap<String, NumericDirectionalAggregates>| {
            php::array(
                items
                    .iter()
                    .filter(|(_, aggregates)| aggregates.total.count > 0)
                    .map(|(key, aggregates)| (key.clone(), aggregates.to_array()))
                    .collect(),
            )
        };
        json!({
            "global": self.global.to_array(),
            "per_pair": recorded(&self.per_pair),
            "per_base_currency": recorded(&self.per_base_currency),
            "per_quote_currency": recorded(&self.per_quote_currency),
        })
    }
}

/// Directional figures overall, per pair, per base and per quote currency (the PHP
/// `NumericDirectionalByCurrency`: counts, wins and streaks).
#[derive(Debug, Clone, PartialEq)]
pub struct NumericDirectionalByCurrency {
    scale: u32,
    /// Over every trade.
    pub global: NumericByDirections,
    /// Per base currency.
    pub per_base_currency: IndexMap<String, NumericByDirections>,
    /// Per quote currency.
    pub per_quote_currency: IndexMap<String, NumericByDirections>,
    /// Per pair.
    pub per_pair: IndexMap<String, NumericByDirections>,
}

impl NumericDirectionalByCurrency {
    pub(crate) fn new(scale: u32) -> Self {
        Self {
            scale,
            global: NumericByDirections::new(scale),
            per_base_currency: IndexMap::new(),
            per_quote_currency: IndexMap::new(),
            per_pair: IndexMap::new(),
        }
    }

    /// The figure for one pair (`BASE/QUOTE`), added at zero when no trade fed it yet (PHP's
    /// `forPair()`).
    pub fn for_pair(&mut self, pair: &str) -> &mut NumericByDirections {
        let scale = self.scale;
        self.per_pair
            .entry(pair.to_owned())
            .or_insert_with(|| NumericByDirections::new(scale))
    }

    /// The figure for one base currency, added at zero when no trade fed it yet (PHP's
    /// `forBaseCurrency()`).
    pub fn for_base_currency(&mut self, currency: &str) -> &mut NumericByDirections {
        let scale = self.scale;
        self.per_base_currency
            .entry(currency.to_owned())
            .or_insert_with(|| NumericByDirections::new(scale))
    }

    /// The figure for one quote currency, added at zero when no trade fed it yet (PHP's
    /// `forQuoteCurrency()`).
    pub fn for_quote_currency(&mut self, currency: &str) -> &mut NumericByDirections {
        let scale = self.scale;
        self.per_quote_currency
            .entry(currency.to_owned())
            .or_insert_with(|| NumericByDirections::new(scale))
    }

    /// The four figures a trade feeds.
    pub(crate) fn scopes(&mut self, pair: &str, base: &str, quote: &str) -> [&mut NumericByDirections; 4] {
        let scale = self.scale;
        let fresh = || NumericByDirections::new(scale);
        [
            &mut self.global,
            self.per_pair.entry(pair.to_owned()).or_insert_with(fresh),
            self.per_base_currency.entry(base.to_owned()).or_insert_with(fresh),
            self.per_quote_currency.entry(quote.to_owned()).or_insert_with(fresh),
        ]
    }

    /// `{global, per_base_currency, per_quote_currency, per_pair}`; a key whose total is zero is
    /// left out.
    pub fn to_array(&self) -> Value {
        let non_zero = |items: &IndexMap<String, NumericByDirections>| {
            php::array(
                items
                    .iter()
                    .filter(|(_, figures)| !figures.total.is_zero())
                    .map(|(key, figures)| (key.clone(), figures.to_array()))
                    .collect(),
            )
        };
        json!({
            "global": self.global.to_array(),
            "per_base_currency": non_zero(&self.per_base_currency),
            "per_quote_currency": non_zero(&self.per_quote_currency),
            "per_pair": non_zero(&self.per_pair),
        })
    }
}

/// Winning trades, closed trades and the win ratio (the PHP `Results\Wins`).
#[derive(Debug, Clone, PartialEq)]
pub struct Wins {
    /// Winning trades.
    pub wins: NumericDirectionalByCurrency,
    /// Closed trades.
    pub closed: NumericDirectionalByCurrency,
    /// Wins ÷ closed trades, at 2 decimals.
    pub win_ratio: NumericDirectionalByCurrency,
}

impl Wins {
    pub(crate) fn new() -> Self {
        Self {
            wins: NumericDirectionalByCurrency::new(0),
            closed: NumericDirectionalByCurrency::new(0),
            win_ratio: NumericDirectionalByCurrency::new(2),
        }
    }

    /// The win counts, then `win_ratio` for every key with a closed trade (a 0.00 included).
    pub fn to_array(&self) -> Value {
        let ratios = |ratios: &IndexMap<String, NumericByDirections>,
                      closed: &IndexMap<String, NumericByDirections>| {
            php::array(
                ratios
                    .iter()
                    .filter(|(key, _)| closed.contains_key(*key))
                    .map(|(key, ratio)| (key.clone(), ratio.to_array()))
                    .collect(),
            )
        };
        let mut array = self.wins.to_array();
        if let Value::Object(map) = &mut array {
            map.insert(
                "win_ratio".to_owned(),
                json!({
                    "global": self.win_ratio.global.to_array(),
                    "per_base_currency": ratios(&self.win_ratio.per_base_currency, &self.closed.per_base_currency),
                    "per_quote_currency": ratios(&self.win_ratio.per_quote_currency, &self.closed.per_quote_currency),
                    "per_pair": ratios(&self.win_ratio.per_pair, &self.closed.per_pair),
                }),
            );
        }
        array
    }
}

/// Unrealized or realized profit and loss (the PHP `Results\ProfitAndLoss`).
#[derive(Debug, Clone, PartialEq)]
pub struct ProfitAndLoss {
    /// Gross P&L aggregates.
    pub gross: NumericDirectionalAggregatesByCurrency,
    /// Sum of the gross profits.
    pub gross_profits: NumericByCurrency,
    /// Sum of the gross losses.
    pub gross_losses: NumericByCurrency,
    /// Net P&L aggregates (commission subtracted).
    pub net: NumericDirectionalAggregatesByCurrency,
    /// Sum of the net profits.
    pub net_profits: NumericByCurrency,
    /// Sum of the net losses.
    pub net_losses: NumericByCurrency,
}

impl ProfitAndLoss {
    pub(crate) fn new(scale: u32) -> Self {
        Self {
            gross: NumericDirectionalAggregatesByCurrency::new(scale),
            gross_profits: NumericByCurrency::new(scale),
            gross_losses: NumericByCurrency::new(scale),
            net: NumericDirectionalAggregatesByCurrency::new(scale),
            net_profits: NumericByCurrency::new(scale),
            net_losses: NumericByCurrency::new(scale),
        }
    }

    /// `{gross: {pnl, profits, losses}, net: {pnl, profits, losses}}`.
    pub fn to_array(&self) -> Value {
        json!({
            "gross": {
                "pnl": self.gross.to_array(),
                "profits": self.gross_profits.to_array(),
                "losses": self.gross_losses.to_array(),
            },
            "net": {
                "pnl": self.net.to_array(),
                "profits": self.net_profits.to_array(),
                "losses": self.net_losses.to_array(),
            },
        })
    }
}

/// The gross and net cumulative return, in percent (the PHP `Results\CumulativeReturn`).
#[derive(Debug, Clone, PartialEq)]
pub struct CumulativeReturn {
    /// Before commission.
    pub gross: NumericDirectionalAggregatesByCurrency,
    /// After commission.
    pub net: NumericDirectionalAggregatesByCurrency,
}

impl CumulativeReturn {
    pub(crate) fn new() -> Self {
        Self {
            gross: NumericDirectionalAggregatesByCurrency::new(10),
            net: NumericDirectionalAggregatesByCurrency::new(10),
        }
    }

    /// `{gross, net}`.
    pub fn to_array(&self) -> Value {
        json!({"gross": self.gross.to_array(), "net": self.net.to_array()})
    }
}

/// How often trades open, as a rate per hour, day, week, month or year (the PHP
/// `Results\TradingFrequency`).
#[derive(Debug, Clone, PartialEq)]
pub struct TradingFrequency {
    /// The rates, at 1 decimal, each with its unit as the suffix (`3.5 per day`).
    pub rates: NumericByCurrency,
    opens: IndexMap<String, u64>,
    earliest: HashMap<String, i64>,
    latest: HashMap<String, i64>,
}

impl TradingFrequency {
    pub(crate) fn new() -> Self {
        Self {
            rates: NumericByCurrency::new(1),
            opens: IndexMap::new(),
            earliest: HashMap::new(),
            latest: HashMap::new(),
        }
    }

    pub(crate) fn record(&mut self, key: String, timestamp: i64) {
        *self.opens.entry(key.clone()).or_insert(0) += 1;
        let earliest = self.earliest.entry(key.clone()).or_insert(timestamp);
        *earliest = (*earliest).min(timestamp);
        let latest = self.latest.entry(key).or_insert(timestamp);
        *latest = (*latest).max(timestamp);
    }

    pub(crate) fn opens(&self, key: &str) -> u64 {
        self.opens.get(key).copied().unwrap_or(0)
    }

    pub(crate) fn span(&self, key: &str) -> i64 {
        let latest = self.latest.get(key).copied().unwrap_or(0);
        let earliest = self.earliest.get(key).copied().unwrap_or(0);
        latest.saturating_sub(earliest)
    }

    /// The keys recorded under `breakdown` (`pair`, `base`, `quote`), in the order first seen.
    pub(crate) fn keys_of(&self, breakdown: &str) -> Vec<String> {
        let prefix = format!("{breakdown}:");
        self.opens
            .keys()
            .filter_map(|key| key.strip_prefix(&prefix).map(str::to_owned))
            .collect()
    }

    /// `{total, per_pair, per_base_currency, per_quote_currency}`, each rate as its full
    /// `{value, scale, prefix, suffix, formatted}` shape.
    pub fn to_array(&self) -> Value {
        json!({
            "total": self.rates.total.to_array(),
            "per_pair": map_to_array(&self.rates.per_pair, NumericValue::to_array),
            "per_base_currency": map_to_array(&self.rates.per_base_currency, NumericValue::to_array),
            "per_quote_currency": map_to_array(&self.rates.per_quote_currency, NumericValue::to_array),
        })
    }
}

/// The longest winning and losing streaks (the PHP `Results\Streaks`).
#[derive(Debug, Clone, PartialEq)]
pub struct Streaks {
    /// The longest run of wins.
    pub wins: NumericDirectionalByCurrency,
    /// The longest run of losses.
    pub losses: NumericDirectionalByCurrency,
    current: HashMap<String, i64>,
}

impl Streaks {
    pub(crate) fn new() -> Self {
        Self {
            wins: NumericDirectionalByCurrency::new(0),
            losses: NumericDirectionalByCurrency::new(0),
            current: HashMap::new(),
        }
    }

    fn key(key: &str, is_win: bool) -> String {
        format!("{key}_{}", if is_win { "win" } else { "loss" })
    }

    pub(crate) fn current(&self, key: &str, is_win: bool) -> i64 {
        self.current.get(&Self::key(key, is_win)).copied().unwrap_or(0)
    }

    pub(crate) fn increment_current(&mut self, key: &str, is_win: bool) {
        let next = self.current(key, is_win).saturating_add(1);
        self.current.insert(Self::key(key, is_win), next);
    }

    pub(crate) fn reset_current(&mut self, key: &str, is_win: bool) {
        self.current.insert(Self::key(key, is_win), 0);
    }

    /// `{wins, losses}`.
    pub fn to_array(&self) -> Value {
        json!({"wins": self.wins.to_array(), "losses": self.losses.to_array()})
    }
}

/// The expected profit per closed trade (the PHP `Results\Expectancy`).
#[derive(Debug, Clone, PartialEq)]
pub struct Expectancy {
    /// Winning closed trades.
    pub winning_trades: u64,
    /// Losing closed trades.
    pub losing_trades: u64,
    /// Break-even closed trades.
    pub break_even_trades: u64,
    /// (gross profits − |gross losses|) ÷ closed trades.
    pub value: NumericValue,
    /// Gross profits ÷ winning trades.
    pub average_win: NumericValue,
    /// |Gross losses| ÷ losing trades.
    pub average_loss: NumericValue,
    /// Winning ÷ closed trades, at 4 decimals.
    pub win_rate: NumericValue,
    /// Losing ÷ closed trades, at 4 decimals.
    pub loss_rate: NumericValue,
}

impl Expectancy {
    pub(crate) fn new(scale: u32) -> Self {
        Self {
            winning_trades: 0,
            losing_trades: 0,
            break_even_trades: 0,
            value: NumericValue::zero_at(scale),
            average_win: NumericValue::zero_at(scale),
            average_loss: NumericValue::zero_at(scale),
            win_rate: NumericValue::zero_at(4),
            loss_rate: NumericValue::zero_at(4),
        }
    }

    /// `{value, average_win, average_loss, win_rate, loss_rate}`.
    pub fn to_array(&self) -> Value {
        json!({
            "value": text(&self.value),
            "average_win": text(&self.average_win),
            "average_loss": text(&self.average_loss),
            "win_rate": text(&self.win_rate),
            "loss_rate": text(&self.loss_rate),
        })
    }
}

/// The average win over the average loss (the PHP `Results\RiskRewardRatio`).
#[derive(Debug, Clone, PartialEq)]
pub struct RiskRewardRatio {
    /// Winning closed trades.
    pub winning_trades: u64,
    /// Losing closed trades.
    pub losing_trades: u64,
    /// Average win ÷ average loss, at 4 decimals.
    pub value: NumericValue,
    /// Gross profits ÷ winning trades.
    pub average_win: NumericValue,
    /// |Gross losses| ÷ losing trades.
    pub average_loss: NumericValue,
}

impl RiskRewardRatio {
    pub(crate) fn new(amount_scale: u32) -> Self {
        Self {
            winning_trades: 0,
            losing_trades: 0,
            value: NumericValue::zero_at(4),
            average_win: NumericValue::zero_at(amount_scale),
            average_loss: NumericValue::zero_at(amount_scale),
        }
    }

    /// `{value, average_win, average_loss}`.
    pub fn to_array(&self) -> Value {
        json!({
            "value": text(&self.value),
            "average_win": text(&self.average_win),
            "average_loss": text(&self.average_loss),
        })
    }
}

/// Win rates per day, ISO week or month (the PHP `Results\WinRateByPeriod`).
#[derive(Debug, Clone, PartialEq)]
pub struct WinRateByPeriod {
    /// The bucket size.
    pub period: Period,
    /// Winning closed trades per bucket.
    pub wins: IndexMap<String, u64>,
    /// Closed trades per bucket.
    pub totals: IndexMap<String, u64>,
    /// Wins ÷ closed trades per bucket, at 4 decimals.
    pub rates: IndexMap<String, NumericValue>,
}

impl WinRateByPeriod {
    pub(crate) fn new(period: Period) -> Self {
        Self {
            period,
            wins: IndexMap::new(),
            totals: IndexMap::new(),
            rates: IndexMap::new(),
        }
    }

    pub(crate) fn record(&mut self, bucket: String, is_win: bool) {
        if is_win {
            *self.wins.entry(bucket.clone()).or_insert(0) += 1;
        }
        // PHP counts the total first; the order of `wins` follows the first win per bucket.
        *self.totals.entry(bucket).or_insert(0) += 1;
    }

    /// `{period, wins, totals, rates}`.
    pub fn to_array(&self) -> Value {
        json!({
            "period": self.period.as_str(),
            "wins": map_to_array(&self.wins, |count| json!(count)),
            "totals": map_to_array(&self.totals, |count| json!(count)),
            "rates": map_to_array(&self.rates, text),
        })
    }
}

/// The largest fall of the running net P&L from its peak (the PHP `Results\MaxDrawdown`).
#[derive(Debug, Clone, PartialEq)]
pub struct MaxDrawdown {
    /// The running net P&L after the last closed trade.
    pub equity: NumericValue,
    /// Its highest point.
    pub peak: NumericValue,
    /// The largest fall from a peak.
    pub value: NumericValue,
    /// That fall as a percentage of its peak, at 4 decimals.
    pub percentage: NumericValue,
}

impl MaxDrawdown {
    pub(crate) fn new(scale: u32) -> Self {
        Self {
            equity: NumericValue::zero_at(scale),
            peak: NumericValue::zero_at(scale),
            value: NumericValue::zero_at(scale),
            percentage: NumericValue::zero_at(4),
        }
    }

    /// `{value, percentage, equity, peak}`.
    pub fn to_array(&self) -> Value {
        json!({
            "value": text(&self.value),
            "percentage": text(&self.percentage),
            "equity": text(&self.equity),
            "peak": text(&self.peak),
        })
    }
}

/// The Sharpe and Sortino ratios of the closed trades' net returns (the PHP
/// `Results\RiskAdjustedReturns`).
#[derive(Debug, Clone, PartialEq)]
pub struct RiskAdjustedReturns {
    /// Closed trades counted.
    pub sample_size: u64,
    pub(crate) sum_of_returns: NumericValue,
    pub(crate) sum_of_squared_returns: NumericValue,
    pub(crate) sum_of_squared_shortfalls: NumericValue,
    /// The mean return.
    pub mean_return: NumericValue,
    /// The population standard deviation of the returns.
    pub standard_deviation: NumericValue,
    /// The deviation of the returns below the risk-free rate.
    pub downside_deviation: NumericValue,
    /// (mean − risk-free rate) ÷ standard deviation, at 4 decimals.
    pub sharpe_ratio: NumericValue,
    /// (mean − risk-free rate) ÷ downside deviation, at 4 decimals.
    pub sortino_ratio: NumericValue,
    /// The per-trade risk-free rate.
    pub risk_free_rate: NumericValue,
}

/// The scale returns are summed at.
pub(crate) const WORK_SCALE: u32 = 20;

/// The scale squared returns are summed at.
pub(crate) const SQUARE_SCALE: u32 = 2 * WORK_SCALE;

impl RiskAdjustedReturns {
    pub(crate) fn new(risk_free_rate: NumericValue) -> Self {
        Self {
            sample_size: 0,
            sum_of_returns: NumericValue::zero_at(WORK_SCALE),
            sum_of_squared_returns: NumericValue::zero_at(SQUARE_SCALE),
            sum_of_squared_shortfalls: NumericValue::zero_at(WORK_SCALE),
            mean_return: NumericValue::zero_at(10),
            standard_deviation: NumericValue::zero_at(10),
            downside_deviation: NumericValue::zero_at(10),
            sharpe_ratio: NumericValue::zero_at(4),
            sortino_ratio: NumericValue::zero_at(4),
            risk_free_rate,
        }
    }

    pub(crate) fn record_return(&mut self, value: &NumericValue) -> crate::error::Result<()> {
        let value = value.clone_with_scale(WORK_SCALE);
        self.sample_size += 1;
        self.sum_of_returns.add_mut(&value);
        self.sum_of_squared_returns
            .add_mut(&value.clone_with_scale(SQUARE_SCALE).mul_new(&value)?);
        let shortfall = value.sub_new(&self.risk_free_rate);
        if shortfall.lt_int(0) {
            self.sum_of_squared_shortfalls.add_mut(&shortfall.mul_new(&shortfall)?);
        }
        Ok(())
    }

    /// `{sharpe_ratio, sortino_ratio, mean_return, standard_deviation, downside_deviation,
    /// risk_free_rate, sample_size}`.
    pub fn to_array(&self) -> Value {
        json!({
            "sharpe_ratio": text(&self.sharpe_ratio),
            "sortino_ratio": text(&self.sortino_ratio),
            "mean_return": text(&self.mean_return),
            "standard_deviation": text(&self.standard_deviation),
            "downside_deviation": text(&self.downside_deviation),
            "risk_free_rate": text(&self.risk_free_rate),
            "sample_size": self.sample_size,
        })
    }
}
