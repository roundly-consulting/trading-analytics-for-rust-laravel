//! The twenty calculators' per-trade and after-trades steps (the PHP `Analytics\*` classes).
//!
//! Each step mirrors its PHP twin operation for operation (scales, truncations, which values
//! are copies and which are updated in place), because the reports are compared byte for byte.

use laravel::time::tz::TimeZone;

use crate::bcmath::{self, Dec};
use crate::error::Result;
use crate::numeric::{Numeric, NumericValue};
use crate::report::Report;
use crate::results::{
    CumulativeReturn, Expectancy, MaxDrawdown, NumericAggregates, NumericByCurrency, NumericByDirections,
    NumericDirectionalAggregatesByCurrency, NumericDirectionalByCurrency, ProfitAndLoss, RiskAdjustedReturns,
    RiskRewardRatio, SQUARE_SCALE, Streaks, TradingFrequency, WORK_SCALE, WinRateByPeriod, Wins,
};
use crate::{Metric, Period, Trade};

/// The settings a run computes with.
#[derive(Debug, Clone)]
pub(crate) struct Settings {
    pub(crate) scale: u32,
    pub(crate) period: Period,
    pub(crate) timezone: TimeZone,
    pub(crate) risk_free_rate: Option<NumericValue>,
}

/// `new NumericValueAsString(value: $count)`-style integer operand.
fn count(value: u64) -> NumericValue {
    NumericValue::int(i64::try_from(value).unwrap_or(i64::MAX), 0)
}

/// Creates the figures the active metrics write (`initializeAnalyticsResults`).
pub(crate) fn initialize(active: &[Metric], settings: &Settings) -> Report {
    let has = |metric: Metric| active.contains(&metric);
    let scale = settings.scale;
    let mut report = Report::default();
    if has(Metric::Counts) {
        report.counts = Some(NumericDirectionalByCurrency::new(0));
    }
    if has(Metric::Wins) {
        report.wins = Some(Wins::new());
    }
    if has(Metric::TradingVolume) {
        report.volume = Some(NumericDirectionalAggregatesByCurrency::new(scale));
    }
    if has(Metric::TradingValue) {
        report.value = Some(NumericDirectionalAggregatesByCurrency::new(scale));
    }
    if has(Metric::Commissions) {
        report.commission = Some(NumericDirectionalAggregatesByCurrency::new(scale));
    }
    if has(Metric::ProfitFactor) {
        report.profit_factor = Some(NumericByCurrency::new(2));
    }
    if has(Metric::TradingFrequency) {
        report.frequency = Some(TradingFrequency::new());
    }
    if has(Metric::TradesDuration) {
        report.duration = Some(NumericDirectionalAggregatesByCurrency::new(2));
    }
    if has(Metric::Streaks) {
        report.streaks = Some(Streaks::new());
    }
    if has(Metric::Expectancy) {
        report.expectancy = Some(Expectancy::new(scale));
    }
    if has(Metric::RiskRewardRatio) {
        report.risk_reward_ratio = Some(RiskRewardRatio::new(scale));
    }
    if has(Metric::WinRateByPeriod) {
        report.win_rate_by_period = Some(WinRateByPeriod::new(settings.period));
    }
    if has(Metric::MaxDrawdown) {
        report.max_drawdown = Some(MaxDrawdown::new(scale));
    }
    if has(Metric::RiskAdjustedReturns) {
        let rate = settings
            .risk_free_rate
            .clone()
            .unwrap_or_else(|| NumericValue::zero_at(10));
        report.risk_adjusted_returns = Some(RiskAdjustedReturns::new(rate));
    }
    if has(Metric::UnrealizedGrossProfitAndLoss) || has(Metric::UnrealizedNetProfitAndLoss) {
        report.unrealized_profit_and_loss = Some(ProfitAndLoss::new(scale));
    }
    if has(Metric::RealizedGrossProfitAndLoss) || has(Metric::RealizedNetProfitAndLoss) {
        report.realized_profit_and_loss = Some(ProfitAndLoss::new(scale));
    }
    if has(Metric::GrossCumulativeReturn) || has(Metric::NetCumulativeReturn) {
        report.cumulative_return = Some(CumulativeReturn::new());
    }
    report
}

/// A metric's per-trade step.
pub(crate) fn per_trade(metric: Metric, report: &mut Report, trade: &Trade, settings: &Settings) -> Result<()> {
    match metric {
        Metric::Counts => {
            if let Some(counts) = &mut report.counts {
                increment(counts, trade);
            }
        }
        Metric::TradingVolume => record(report.volume.as_mut(), trade, trade.size()),
        Metric::TradingValue => {
            let size = trade.size();
            let mut value = size.clone_with_scale(size.scale() + trade.open_price().scale());
            value.mul_mut(trade.open_price())?;
            record(report.value.as_mut(), trade, &value);
        }
        Metric::Commissions => {
            let zero = NumericValue::zero_at(10);
            record(report.commission.as_mut(), trade, trade.commission().unwrap_or(&zero));
        }
        Metric::UnrealizedGrossProfitAndLoss | Metric::UnrealizedNetProfitAndLoss => {
            if trade.is_open() {
                profit_and_loss(report.unrealized_profit_and_loss.as_mut(), trade, metric_is_net(metric));
            }
        }
        Metric::RealizedGrossProfitAndLoss | Metric::RealizedNetProfitAndLoss => {
            if trade.is_realized() {
                profit_and_loss(report.realized_profit_and_loss.as_mut(), trade, metric_is_net(metric));
            }
        }
        Metric::Wins => {
            if let Some(wins) = &mut report.wins
                && trade.is_realized()
            {
                increment(&mut wins.closed, trade);
                if trade.profit_and_loss(false).is_positive_non_zero() {
                    increment(&mut wins.wins, trade);
                }
            }
        }
        Metric::ProfitFactor => {}
        Metric::GrossCumulativeReturn | Metric::NetCumulativeReturn => {
            if let Some(cumulative) = &mut report.cumulative_return {
                let net = metric == Metric::NetCumulativeReturn;
                let dto = if net {
                    &mut cumulative.net
                } else {
                    &mut cumulative.gross
                };
                compound_trade(dto, trade, net)?;
            }
        }
        Metric::TradingFrequency => {
            if let Some(frequency) = &mut report.frequency {
                record_open(frequency, trade);
            }
        }
        Metric::TradesDuration => {
            if let Some(close) = trade.close_time() {
                let micros = close.timestamp().as_microsecond() - trade.open_time().timestamp().as_microsecond();
                let value = NumericValue::at(&Numeric::Float(seconds(micros)), 2)?;
                record(report.duration.as_mut(), trade, &value);
            }
        }
        _ => outcome_step(metric, report, trade, settings)?,
    }
    Ok(())
}

/// The per-trade steps of the metrics that read a closed trade's outcome.
fn outcome_step(metric: Metric, report: &mut Report, trade: &Trade, settings: &Settings) -> Result<()> {
    match metric {
        Metric::Streaks => {
            if let Some(streaks) = &mut report.streaks {
                streak(streaks, trade);
            }
        }
        Metric::Expectancy => {
            if let Some(expectancy) = &mut report.expectancy
                && trade.is_realized()
            {
                let (wins, losses, even) = outcome(trade);
                expectancy.winning_trades += wins;
                expectancy.losing_trades += losses;
                expectancy.break_even_trades += even;
            }
        }
        Metric::RiskRewardRatio => {
            if let Some(ratio) = &mut report.risk_reward_ratio
                && trade.is_realized()
            {
                let (wins, losses, _) = outcome(trade);
                ratio.winning_trades += wins;
                ratio.losing_trades += losses;
            }
        }
        Metric::WinRateByPeriod => {
            if let Some(rates) = &mut report.win_rate_by_period
                && trade.is_realized()
            {
                let bucket = rates
                    .period
                    .bucket_for(trade.open_time().timestamp(), &settings.timezone);
                rates.record(bucket, trade.profit_and_loss(false).is_positive_non_zero());
            }
        }
        Metric::MaxDrawdown => {
            if let Some(drawdown) = &mut report.max_drawdown
                && trade.is_realized()
            {
                max_drawdown(drawdown, trade)?;
            }
        }
        Metric::RiskAdjustedReturns => {
            if let Some(returns) = &mut report.risk_adjusted_returns
                && trade.is_realized()
            {
                let roi = trade
                    .roi(true, false, Some(settings.scale))
                    .clone_with_scale(WORK_SCALE);
                returns.record_return(&roi)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// A metric's after-trades step.
pub(crate) fn after_trades(metric: Metric, report: &mut Report) -> Result<()> {
    match metric {
        Metric::TradingVolume => averages(report.volume.as_mut())?,
        Metric::TradingValue => averages(report.value.as_mut())?,
        Metric::Commissions => averages(report.commission.as_mut())?,
        Metric::TradesDuration => averages(report.duration.as_mut())?,
        Metric::UnrealizedGrossProfitAndLoss => {
            averages(report.unrealized_profit_and_loss.as_mut().map(|pnl| &mut pnl.gross))?;
        }
        Metric::UnrealizedNetProfitAndLoss => {
            averages(report.unrealized_profit_and_loss.as_mut().map(|pnl| &mut pnl.net))?;
        }
        Metric::RealizedGrossProfitAndLoss => {
            averages(report.realized_profit_and_loss.as_mut().map(|pnl| &mut pnl.gross))?;
        }
        Metric::RealizedNetProfitAndLoss => {
            averages(report.realized_profit_and_loss.as_mut().map(|pnl| &mut pnl.net))?;
        }
        Metric::Wins => {
            if let Some(wins) = &mut report.wins {
                win_ratios(wins)?;
            }
        }
        Metric::ProfitFactor => profit_factor(report)?,
        Metric::GrossCumulativeReturn => {
            if let Some(cumulative) = &mut report.cumulative_return {
                cumulative_returns(&mut cumulative.gross)?;
            }
        }
        Metric::NetCumulativeReturn => {
            if let Some(cumulative) = &mut report.cumulative_return {
                cumulative_returns(&mut cumulative.net)?;
            }
        }
        Metric::TradingFrequency => {
            if let Some(frequency) = &mut report.frequency {
                frequencies(frequency)?;
            }
        }
        Metric::Expectancy => expectancy(report)?,
        Metric::RiskRewardRatio => risk_reward_ratio(report)?,
        Metric::WinRateByPeriod => {
            if let Some(rates) = &mut report.win_rate_by_period {
                for (bucket, total) in &rates.totals {
                    if *total == 0 {
                        continue;
                    }
                    let wins = rates.wins.get(bucket).copied().unwrap_or(0);
                    let rate = NumericValue::int(i64::try_from(wins).unwrap_or(i64::MAX), 4).div_new(&count(*total))?;
                    rates.rates.insert(bucket.clone(), rate);
                }
            }
        }
        Metric::RiskAdjustedReturns => {
            if let Some(returns) = &mut report.risk_adjusted_returns {
                risk_adjusted_returns(returns)?;
            }
        }
        Metric::Counts | Metric::Streaks | Metric::MaxDrawdown => {}
    }
    Ok(())
}

/// A closed trade as (win, loss, break-even) counts, by its gross P&L.
fn outcome(trade: &Trade) -> (u64, u64, u64) {
    let pnl = trade.profit_and_loss(false);
    if pnl.is_positive_non_zero() {
        (1, 0, 0)
    } else if pnl.lt_int(0) {
        (0, 1, 0)
    } else {
        (0, 0, 1)
    }
}

/// Records a trade's open second (floored) overall and per pair and currency.
fn record_open(frequency: &mut TradingFrequency, trade: &Trade) {
    let timestamp = trade.open_time().timestamp().as_microsecond().div_euclid(1_000_000);
    for key in [
        "global".to_owned(),
        format!("pair:{}", trade.pair()),
        format!("base:{}", trade.base_currency()),
        format!("quote:{}", trade.quote_currency()),
    ] {
        frequency.record(key, timestamp);
    }
}

fn metric_is_net(metric: Metric) -> bool {
    matches!(
        metric,
        Metric::UnrealizedNetProfitAndLoss | Metric::RealizedNetProfitAndLoss
    )
}

/// Carbon's `diffInSeconds`: microseconds ÷ 1000 ÷ 1000, as floats.
#[allow(clippy::cast_precision_loss)] // PHP divides the microseconds as a float too.
pub(crate) fn seconds(micros: i64) -> f64 {
    (micros as f64 / 1000.0) / 1000.0
}

/// Adds 1 to the total and the trade's direction, overall and per currency.
fn increment(figures: &mut NumericDirectionalByCurrency, trade: &Trade) {
    let one = NumericValue::int(1, 0);
    let buy = trade.direction().is_buy();
    for scope in figures.scopes(&trade.pair(), trade.base_currency(), trade.quote_currency()) {
        scope.total.add_mut(&one);
        scope.side(buy).add_mut(&one);
    }
}

/// Records `value` into the total and the trade's direction, overall and per currency.
fn record(dto: Option<&mut NumericDirectionalAggregatesByCurrency>, trade: &Trade, value: &NumericValue) {
    let Some(dto) = dto else {
        return;
    };
    let pair = trade.pair();
    let buy = trade.direction().is_buy();
    for scope in dto.scopes(&pair, trade.base_currency(), trade.quote_currency()) {
        scope.total.record(value, &pair);
        scope.side(buy).record(value, &pair);
    }
}

/// Records a trade's P&L, and adds it to the profits or the losses.
fn profit_and_loss(dto: Option<&mut ProfitAndLoss>, trade: &Trade, net: bool) {
    let Some(dto) = dto else {
        return;
    };
    let pnl = trade.profit_and_loss(net);
    record(Some(if net { &mut dto.net } else { &mut dto.gross }), trade, &pnl);
    if pnl.is_zero() {
        return;
    }
    let totals = match (net, pnl.is_positive_non_zero()) {
        (false, true) => &mut dto.gross_profits,
        (false, false) => &mut dto.gross_losses,
        (true, true) => &mut dto.net_profits,
        (true, false) => &mut dto.net_losses,
    };
    totals.total.add_mut(&pnl);
    totals.for_pair(&trade.pair()).add_mut(&pnl);
    totals.for_base_currency(trade.base_currency()).add_mut(&pnl);
    totals.for_quote_currency(trade.quote_currency()).add_mut(&pnl);
}

/// `average = total ÷ count` for every aggregate.
fn averages(dto: Option<&mut NumericDirectionalAggregatesByCurrency>) -> Result<()> {
    let Some(dto) = dto else {
        return Ok(());
    };
    for aggregates in dto.every_mut() {
        for aggregate in [&mut aggregates.total, &mut aggregates.buy, &mut aggregates.sell] {
            if aggregate.count > 0 {
                aggregate.average = aggregate.total.div_new(&count(aggregate.count))?;
            }
        }
    }
    Ok(())
}

fn win_ratios(wins: &mut Wins) -> Result<()> {
    let ratio = |value: Option<&NumericValue>, total: &NumericValue| -> Result<NumericValue> {
        match value {
            Some(value) if !total.is_zero() => value.clone_with_scale(2).div_new(&total.clone_with_scale(2)),
            _ => Ok(NumericValue::zero_at(2)),
        }
    };
    let ratios = |won: Option<&NumericByDirections>,
                  closed: &NumericByDirections,
                  into: &mut NumericByDirections|
     -> Result<()> {
        into.total = ratio(won.map(|won| &won.total), &closed.total)?;
        into.buy = ratio(won.map(|won| &won.buy), &closed.buy)?;
        into.sell = ratio(won.map(|won| &won.sell), &closed.sell)?;
        Ok(())
    };
    ratios(Some(&wins.wins.global), &wins.closed.global, &mut wins.win_ratio.global)?;
    for (pair, closed) in &wins.closed.per_pair {
        ratios(wins.wins.per_pair.get(pair), closed, wins.win_ratio.for_pair(pair))?;
    }
    for (currency, closed) in &wins.closed.per_base_currency {
        ratios(
            wins.wins.per_base_currency.get(currency),
            closed,
            wins.win_ratio.for_base_currency(currency),
        )?;
    }
    for (currency, closed) in &wins.closed.per_quote_currency {
        ratios(
            wins.wins.per_quote_currency.get(currency),
            closed,
            wins.win_ratio.for_quote_currency(currency),
        )?;
    }
    Ok(())
}

fn profit_factor(report: &mut Report) -> Result<()> {
    let (Some(realized), Some(factor)) = (&report.realized_profit_and_loss, &mut report.profit_factor) else {
        return Ok(());
    };
    let (profits, losses) = (&realized.gross_profits, &realized.gross_losses);
    factor
        .total
        .set(&profit_factor_of(Some(&profits.total), Some(&losses.total))?);
    for pair in union(&profits.per_pair, &losses.per_pair) {
        let value = profit_factor_of(profits.per_pair.get(&pair), losses.per_pair.get(&pair))?;
        factor.for_pair(&pair).set(&value);
    }
    for currency in union(&profits.per_base_currency, &losses.per_base_currency) {
        let value = profit_factor_of(
            profits.per_base_currency.get(&currency),
            losses.per_base_currency.get(&currency),
        )?;
        factor.for_base_currency(&currency).set(&value);
    }
    for currency in union(&profits.per_quote_currency, &losses.per_quote_currency) {
        let value = profit_factor_of(
            profits.per_quote_currency.get(&currency),
            losses.per_quote_currency.get(&currency),
        )?;
        factor.for_quote_currency(&currency).set(&value);
    }
    Ok(())
}

/// The keys of `first`, then those only `second` has (PHP's `$first + $second`).
fn union<T>(first: &indexmap::IndexMap<String, T>, second: &indexmap::IndexMap<String, T>) -> Vec<String> {
    first
        .keys()
        .chain(second.keys().filter(|key| !first.contains_key(*key)))
        .cloned()
        .collect()
}

fn profit_factor_of(profit: Option<&NumericValue>, loss: Option<&NumericValue>) -> Result<NumericValue> {
    let default = NumericValue::zero_at(2);
    let (Some(profit), Some(loss)) = (profit, loss) else {
        return Ok(default);
    };
    let losses = loss.abs_new();
    if losses.is_zero() {
        return Ok(default);
    }
    let mut factor = profit.clone_with_scale(WORK_SCALE.max(profit.scale()));
    factor.div_mut(&losses)?;
    Ok(factor)
}

/// The scale the per-trade growth factor is computed at.
const RETURN_SCALE: u32 = 20;

/// The scale the compounded average's mantissa is kept at.
const PRODUCT_SCALE: u32 = 30;

fn compound_trade(dto: &mut NumericDirectionalAggregatesByCurrency, trade: &Trade, net: bool) -> Result<()> {
    let mut factor = trade.roi(net, false, Some(RETURN_SCALE)).php_clone();
    factor.add_mut(&NumericValue::int(1, 0));
    let pair = trade.pair();
    let buy = trade.direction().is_buy();
    for scope in dto.scopes(&pair, trade.base_currency(), trade.quote_currency()) {
        compound(&mut scope.total, &factor, &pair)?;
        compound(scope.side(buy), &factor, &pair)?;
    }
    Ok(())
}

fn compound(aggregate: &mut NumericAggregates, factor: &NumericValue, pair: &str) -> Result<()> {
    if aggregate.count == 0 {
        aggregate.total.set_int(1);
        aggregate.average.set_int_at(1, PRODUCT_SCALE);
        aggregate.average_exponent = 0;
        aggregate.highest.set_int_at(0, 2);
        aggregate.lowest.set_int_at(0, 2);
    }
    aggregate.count += 1;
    aggregate.total.mul_mut(factor)?;
    compound_average(aggregate, factor);
    let percentage = percentage(&aggregate.total)?;
    aggregate.track_extremes(&percentage, pair);
    Ok(())
}

/// Multiplies the average's mantissa by the factor exactly and renormalizes it into [1, 10).
fn compound_average(aggregate: &mut NumericAggregates, factor: &NumericValue) {
    let exact_scale = aggregate.average.scale() + factor.scale();
    let product = aggregate.average.value.mul(&factor.value, exact_scale);
    if product.is_zero() {
        aggregate.average.set_int(0);
        return;
    }
    let exponent = product.exponent();
    aggregate.average.set(&NumericValue::from_dec(product.shift(-exponent)));
    aggregate.average_exponent = aggregate.average_exponent.saturating_add(exponent);
}

/// `(product − 1) × 100`, rounded to 2 decimals.
fn percentage(product: &NumericValue) -> Result<NumericValue> {
    let mut percentage = product.sub_new(&NumericValue::int(1, 0));
    percentage.mul_mut(&NumericValue::int(100, 0))?;
    percentage.round_mut(2);
    Ok(percentage)
}

fn cumulative_returns(dto: &mut NumericDirectionalAggregatesByCurrency) -> Result<()> {
    for aggregates in dto.every_mut() {
        for aggregate in [&mut aggregates.total, &mut aggregates.buy, &mut aggregates.sell] {
            let cumulative = if aggregate.count > 0 {
                percentage(&aggregate.total)?
            } else {
                NumericValue::zero_at(2)
            };
            aggregate.total.set_at(&cumulative, 2);
            let average = average_cumulative_return(aggregate)?;
            aggregate.average.set_at(&average, 2);
        }
    }
    Ok(())
}

/// The geometric mean of the growth factors, as a percentage.
fn average_cumulative_return(aggregate: &NumericAggregates) -> Result<NumericValue> {
    if aggregate.count == 0 {
        return Ok(NumericValue::zero_at(2));
    }
    let mantissa = aggregate.average.value.abs();
    let negative = aggregate.average.lt_int(0);
    let n = i64::try_from(aggregate.count).unwrap_or(i64::MAX);
    let root = if mantissa.is_zero() {
        Dec::zero().at(RETURN_SCALE)
    } else if n == 1 {
        mantissa.shift(aggregate.average_exponent).at(RETURN_SCALE)
    } else {
        // The mantissa is in [1, 10): the root is taken from it and the exponent directly, never
        // from the value written out (which for a long run would hold millions of digits).
        let exponent = mantissa.exponent();
        let normalized = mantissa.shift(-exponent);
        bcmath::nth_root_scientific(
            &normalized,
            aggregate.average_exponent.saturating_add(exponent),
            n,
            RETURN_SCALE,
        )
    };
    let mut mean = NumericValue::from_dec(root.at(RETURN_SCALE));
    if negative {
        mean.mul_mut(&NumericValue::int(-1, 0))?;
    }
    mean.sub_mut(&NumericValue::int(1, 0));
    mean.mul_mut(&NumericValue::int(100, 0))?;
    mean.round_mut(2);
    Ok(mean)
}

/// The rate figures: one per key with an open, `unit ÷ gap` rounded to 1 decimal.
fn frequencies(frequency: &mut TradingFrequency) -> Result<()> {
    let set = |frequency: &TradingFrequency, key: &str| -> Result<Option<NumericValue>> {
        let opens = frequency.opens(key);
        let span = frequency.span(key);
        if opens < 2 || span == 0 {
            return Ok(None);
        }
        let intervals = i64::try_from(opens - 1).unwrap_or(i64::MAX);
        #[allow(clippy::cast_precision_loss)] // PHP divides the ints as floats unless exact.
        let gap = if span % intervals == 0 {
            (span / intervals) as f64
        } else {
            span as f64 / intervals as f64
        };
        frequency_for_gap(gap).map(Some)
    };
    if let Some(rate) = set(frequency, "global")? {
        frequency.rates.total.set(&rate);
        frequency.rates.total.set_suffix(rate.suffix());
    }
    for (breakdown, kind) in [("pair", 0), ("base", 1), ("quote", 2)] {
        for key in frequency.keys_of(breakdown) {
            let rate = set(frequency, &format!("{breakdown}:{key}"))?;
            let figure = match kind {
                0 => frequency.rates.for_pair(&key),
                1 => frequency.rates.for_base_currency(&key),
                _ => frequency.rates.for_quote_currency(&key),
            };
            if let Some(rate) = rate {
                figure.set(&rate);
                figure.set_suffix(rate.suffix());
            }
        }
    }
    Ok(())
}

/// `TradingFrequency::calculateFrequency($gap)`: trades per hour, day, week, month (31 days) or
/// year (12 such months), rounded to 1 decimal with PHP's `round()`.
pub(crate) fn frequency_for_gap(gap: f64) -> Result<NumericValue> {
    const HOUR: i64 = 60 * 60;
    const DAY: i64 = HOUR * 24;
    const WEEK: i64 = DAY * 7;
    const MONTH: i64 = DAY * 31;
    const YEAR: i64 = MONTH * 12;
    #[allow(clippy::cast_precision_loss)] // Small exact integers.
    let at_most = |seconds: i64| gap <= seconds as f64;
    let (unit, suffix) = if at_most(HOUR) {
        (HOUR, "per hour")
    } else if at_most(DAY) {
        (DAY, "per day")
    } else if at_most(WEEK) {
        (WEEK, "per week")
    } else if at_most(MONTH) {
        (MONTH, "per month")
    } else {
        (YEAR, "per year")
    };
    #[allow(clippy::cast_precision_loss)] // Small exact integers.
    let rate = crate::php::round(unit as f64 / gap, 1);
    Ok(NumericValue::at(&Numeric::Float(rate), 10)?.with_suffix(suffix))
}

/// Updates the current and longest streaks a closed trade continues or breaks.
fn streak(streaks: &mut Streaks, trade: &Trade) {
    if trade.is_open() {
        return;
    }
    let pnl = trade.profit_and_loss(false);
    let is_win = pnl.is_positive_non_zero();
    let direction = trade.direction().as_str();
    let buy = trade.direction().is_buy();
    let (pair, base, quote) = (trade.pair(), trade.base_currency(), trade.quote_currency());
    let keys = [
        ("global:total".to_owned(), Scope::Global, false),
        (format!("global:{direction}"), Scope::Global, true),
        (format!("pair:{pair}:total"), Scope::Pair, false),
        (format!("pair:{pair}:{direction}"), Scope::Pair, true),
        (format!("base:{base}:total"), Scope::Base, false),
        (format!("base:{base}:{direction}"), Scope::Base, true),
        (format!("quote:{quote}:total"), Scope::Quote, false),
        (format!("quote:{quote}:{direction}"), Scope::Quote, true),
    ];
    for (key, scope, sided) in keys {
        if pnl.is_zero() {
            streaks.reset_current(&key, true);
            streaks.reset_current(&key, false);
            continue;
        }
        streaks.increment_current(&key, is_win);
        streaks.reset_current(&key, !is_win);
        let current = streaks.current(&key, is_win);
        let longest = if is_win { &mut streaks.wins } else { &mut streaks.losses };
        let figures = match scope {
            Scope::Global => &mut longest.global,
            Scope::Pair => longest.for_pair(&pair),
            Scope::Base => longest.for_base_currency(base),
            Scope::Quote => longest.for_quote_currency(quote),
        };
        let figure = if sided { figures.side(buy) } else { &mut figures.total };
        if figure.lt_int(current) {
            figure.set_int(current);
        }
    }
}

#[derive(Clone, Copy)]
enum Scope {
    Global,
    Pair,
    Base,
    Quote,
}

fn expectancy(report: &mut Report) -> Result<()> {
    let (Some(result), Some(realized)) = (&mut report.expectancy, &report.realized_profit_and_loss) else {
        return Ok(());
    };
    let total = result.winning_trades + result.losing_trades + result.break_even_trades;
    if total == 0 {
        return Ok(());
    }
    let gross_profits = &realized.gross_profits.total;
    let gross_losses = realized.gross_losses.total.abs_new();
    if result.winning_trades > 0 {
        result
            .average_win
            .set(&gross_profits.div_new(&count(result.winning_trades))?);
    }
    if result.losing_trades > 0 {
        result
            .average_loss
            .set(&gross_losses.div_new(&count(result.losing_trades))?);
    }
    let rate = |trades: u64| NumericValue::int(i64::try_from(trades).unwrap_or(i64::MAX), 10).div_new(&count(total));
    result.win_rate.set(&rate(result.winning_trades)?);
    result.loss_rate.set(&rate(result.losing_trades)?);
    let mut value = gross_profits.sub_new(&gross_losses);
    value.div_mut(&count(total))?;
    result.value.set(&value);
    Ok(())
}

fn risk_reward_ratio(report: &mut Report) -> Result<()> {
    let Some(result) = &mut report.risk_reward_ratio else {
        return Ok(());
    };
    let Some(realized) = &report.realized_profit_and_loss else {
        return Ok(());
    };
    let (profits, losses) = (&realized.gross_profits.total, &realized.gross_losses.total);
    if result.winning_trades > 0 {
        result.average_win.set(&profits.div_new(&count(result.winning_trades))?);
    }
    if result.losing_trades > 0 {
        result
            .average_loss
            .set(&losses.abs_new().div_new(&count(result.losing_trades))?);
    }
    if result.winning_trades == 0 || result.losing_trades == 0 {
        return Ok(());
    }
    let mut profit = profits.clone_with_scale(WORK_SCALE);
    let mut loss = losses.clone_with_scale(WORK_SCALE);
    loss.abs_mut();
    // Losses each below one unit of the run scale total zero there: no ratio, as the profit
    // factor reads it, instead of a division by zero failing the whole run (PHP does the same).
    if loss.is_zero() {
        return Ok(());
    }
    profit.mul_mut(&count(result.losing_trades))?;
    loss.mul_mut(&count(result.winning_trades))?;
    profit.div_mut(&loss)?;
    result.value.set(&profit);
    Ok(())
}

fn max_drawdown(result: &mut MaxDrawdown, trade: &Trade) -> Result<()> {
    result.equity.add_mut(&trade.profit_and_loss(true));
    if result.equity.gt(&result.peak) {
        let equity = result.equity.clone();
        result.peak.set(&equity);
        return Ok(());
    }
    let drawdown = result.peak.sub_new(&result.equity);
    if drawdown.gt(&result.value) {
        result.value.set(&drawdown);
        // Full precision until the result.
        if result.peak.is_positive_non_zero() {
            // At the peak's own scale when finer: a peak below 1e-20 read as zero at the work
            // scale and failed the run with a division by zero.
            let mut percentage = drawdown
                .clone_with_scale(WORK_SCALE.max(result.peak.scale()))
                .div_new(&result.peak)?;
            percentage.mul_mut(&NumericValue::int(100, 0))?;
            result.percentage.set(&percentage);
        }
    }
    Ok(())
}

fn risk_adjusted_returns(result: &mut RiskAdjustedReturns) -> Result<()> {
    if result.sample_size == 0 {
        return Ok(());
    }
    let samples = count(result.sample_size);
    let mean = result.sum_of_returns.div_new(&samples)?;
    result.mean_return.set(&mean);
    let excess = mean.sub_new(&result.risk_free_rate);

    // Σ(r − mean)² = Σr² − 2·mean·Σr + n·mean², at twice the work scale.
    let wide_mean = mean.clone_with_scale(SQUARE_SCALE);
    let mut cross = wide_mean.mul_new(&result.sum_of_returns)?;
    cross.mul_mut(&NumericValue::int(2, 0))?;
    let mut squares = wide_mean.mul_new(&wide_mean)?;
    squares.mul_mut(&samples)?;
    let mut deviations = result.sum_of_squared_returns.sub_new(&cross);
    deviations.add_mut(&squares);
    deviations.div_mut(&samples)?;
    let variance = deviations.clone_with_scale(WORK_SCALE);
    let standard_deviation = NumericValue::from_dec(bcmath::sqrt(&variance.value, WORK_SCALE));
    result.standard_deviation.set(&standard_deviation);

    let shortfall = result.sum_of_squared_shortfalls.div_new(&samples)?;
    let downside_deviation = NumericValue::from_dec(bcmath::sqrt(&shortfall.value, WORK_SCALE));
    result.downside_deviation.set(&downside_deviation);

    if standard_deviation.is_positive_non_zero() {
        result.sharpe_ratio.set(&excess.div_new(&standard_deviation)?);
    }
    if downside_deviation.is_positive_non_zero() {
        result.sortino_ratio.set(&excess.div_new(&downside_deviation)?);
    }
    Ok(())
}
