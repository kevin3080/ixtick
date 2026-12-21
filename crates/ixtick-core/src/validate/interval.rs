//! The values a rounded number stands for, as the XBRL International note *Handling
//! Duplicate Facts in XBRL and Inline XBRL* and Calculation 1.1 define them: a value
//! with `decimals` d stands for every value within half a unit of its d-th place.

use std::{collections::HashMap, fmt};

use rust_decimal::Decimal;

use crate::model::{Decimals, Fact, FactValue};

/// A closed interval of values. A missing bound is beyond what a decimal holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Interval {
    low: Option<Decimal>,
    high: Option<Decimal>,
}

impl Interval {
    /// Just zero, the sum of nothing.
    pub(super) const ZERO: Self = Self {
        low: Some(Decimal::ZERO),
        high: Some(Decimal::ZERO),
    };

    const UNBOUNDED: Self = Self {
        low: None,
        high: None,
    };

    /// The values `value` stands for when it is accurate to `decimals`.
    pub(super) fn of(value: Decimal, decimals: Decimals) -> Self {
        match half_width(decimals) {
            Some(half) => Self {
                low: value.checked_sub(half),
                high: value.checked_add(half),
            },
            None => Self::UNBOUNDED,
        }
    }

    /// The values in both intervals, or `None` when they have none in common.
    pub(super) fn intersection(self, other: Self) -> Option<Self> {
        let low = bound(self.low, other.low, Decimal::max);
        let high = bound(self.high, other.high, Decimal::min);
        match low.zip(high) {
            Some((low, high)) if low > high => None,
            _ => Some(Self { low, high }),
        }
    }

    /// Every value of this interval multiplied by `factor`.
    pub(super) fn times(self, factor: Decimal) -> Self {
        let low = self.low.and_then(|low| low.checked_mul(factor));
        let high = self.high.and_then(|high| high.checked_mul(factor));
        if factor.is_sign_negative() {
            Self {
                low: high,
                high: low,
            }
        } else {
            Self { low, high }
        }
    }

    /// Every sum of a value of this interval and a value of `other`.
    pub(super) fn plus(self, other: Self) -> Self {
        let add =
            |a: Option<Decimal>, b: Option<Decimal>| a.zip(b).and_then(|(a, b)| a.checked_add(b));
        Self {
            low: add(self.low, other.low),
            high: add(self.high, other.high),
        }
    }
}

/// The tighter of two bounds: `pick` chooses between two known ones.
fn bound(
    a: Option<Decimal>,
    b: Option<Decimal>,
    pick: fn(Decimal, Decimal) -> Decimal,
) -> Option<Decimal> {
    match (a, b) {
        (Some(a), Some(b)) => Some(pick(a, b)),
        (a, b) => a.or(b),
    }
}

impl fmt::Display for Interval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let show = |bound: Option<Decimal>| {
            bound.map_or_else(|| "…".to_owned(), |b| b.normalize().to_string())
        };
        match (self.low, self.high) {
            (Some(low), Some(high)) if low == high => write!(f, "{}", show(Some(low))),
            (low, high) => write!(f, "{} to {}", show(low), show(high)),
        }
    }
}

/// Half the width of the interval a value with these `decimals` stands for, or `None`
/// when it is wider than any decimal value.
fn half_width(decimals: Decimals) -> Option<Decimal> {
    match decimals {
        Decimals::Infinite => Some(Decimal::ZERO),
        Decimals::Places(places) => match u32::try_from(places) {
            // Beyond the 28 places a decimal holds, the interval is narrower than any
            // difference between two values.
            Ok(places) => Some(
                places
                    .checked_add(1)
                    .and_then(|scale| Decimal::try_new(5, scale).ok())
                    .unwrap_or(Decimal::ZERO),
            ),
            Err(_) => places
                .unsigned_abs()
                .checked_sub(1)
                .and_then(|exponent| 10_i128.checked_pow(exponent))
                .and_then(|power| power.checked_mul(5))
                .and_then(|half| Decimal::try_from_i128_with_scale(half, 0).ok()),
        },
    }
}

/// What duplicate numeric facts, reported for the same concept, context and unit,
/// say together about their value.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Agreement {
    /// Every fact is nil.
    Nil,
    /// A fact has no `decimals`, so its accuracy is not known.
    Unknown,
    /// The values agree: each lies in this interval, common to them all.
    Interval(Interval),
    /// The values disagree, or some facts are nil and others are not.
    Disagree,
}

/// What `facts` say together: they agree when every value lies within the rounding
/// interval of the others and facts with the same `decimals` have the same value.
pub(super) fn agreement(facts: &[&Fact]) -> Agreement {
    let mut values = Vec::with_capacity(facts.len());
    for fact in facts {
        match (&fact.value, fact.decimals) {
            (FactValue::Numeric(value), Some(decimals)) => values.push((*value, decimals)),
            (FactValue::Numeric(_), None) => return Agreement::Unknown,
            (FactValue::Nil | FactValue::Text(_), _) => {}
        }
    }
    if values.is_empty() {
        return Agreement::Nil;
    }
    if values.len() < facts.len() {
        return Agreement::Disagree;
    }
    let mut by_decimals: HashMap<Decimals, Decimal> = HashMap::new();
    let mut common = Interval::UNBOUNDED;
    for (value, decimals) in values {
        if by_decimals
            .insert(decimals, value)
            .is_some_and(|other| other != value)
        {
            return Agreement::Disagree;
        }
        match common.intersection(Interval::of(value, decimals)) {
            Some(interval) => common = interval,
            None => return Agreement::Disagree,
        }
    }
    Agreement::Interval(common)
}

/// Whether `value` has digits beyond the place its `decimals` make it accurate to,
/// such as 1234 with decimals -2.
pub(super) fn has_excess_digits(value: Decimal, decimals: Decimals) -> bool {
    let Decimals::Places(places) = decimals else {
        return false;
    };
    match u32::try_from(places) {
        Ok(places) => value.round_dp(places) != value,
        Err(_) => 10_i128
            .checked_pow(places.unsigned_abs())
            .and_then(|power| Decimal::try_from_i128_with_scale(power, 0).ok())
            .and_then(|unit| value.checked_rem(unit))
            .is_some_and(|rest| !rest.is_zero()),
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    fn number(value: &str) -> Decimal {
        Decimal::from_str(value).unwrap()
    }

    fn interval(value: &str, places: i32) -> Interval {
        Interval::of(number(value), Decimals::Places(places))
    }

    #[test]
    fn half_widths_follow_decimals() {
        let half = |places| half_width(Decimals::Places(places));
        assert_eq!(half(0), Some(number("0.5")));
        assert_eq!(half(2), Some(number("0.005")));
        assert_eq!(half(-3), Some(Decimal::from(500)));
        assert_eq!(half(40), Some(Decimal::ZERO));
        assert_eq!(half(-40), None);
        assert_eq!(half_width(Decimals::Infinite), Some(Decimal::ZERO));
    }

    #[test]
    fn intervals_meet_when_they_share_a_value() {
        let thousand = interval("1000", -3);
        assert_eq!(thousand.to_string(), "500 to 1500");
        assert_eq!(
            thousand
                .intersection(interval("1500", 0))
                .unwrap()
                .to_string(),
            "1499.5 to 1500"
        );
        assert_eq!(thousand.intersection(interval("1501", 0)), None);
        assert_eq!(thousand.intersection(Interval::UNBOUNDED), Some(thousand));
    }

    #[test]
    fn weighted_sums_keep_their_bounds_in_order() {
        let sum = interval("100", 0)
            .times(Decimal::NEGATIVE_ONE)
            .plus(interval("30", -1));
        assert_eq!(sum.to_string(), "-75.5 to -64.5");
        assert_eq!(
            Interval::ZERO.plus(interval("7", 0)).to_string(),
            "6.5 to 7.5"
        );
        assert_eq!(
            Interval::of(number("7"), Decimals::Infinite).to_string(),
            "7"
        );
    }

    #[test]
    fn bounds_beyond_a_decimal_are_unbounded() {
        let max = Interval::of(Decimal::MAX, Decimals::Places(0));
        assert_eq!(max.plus(max).to_string(), "… to …");
        assert_eq!(max.times(Decimal::TWO).to_string(), "… to …");
        assert_eq!(interval("1", -40).to_string(), "… to …");
    }

    #[test]
    fn excess_digits_lie_beyond_the_decimals() {
        let excess =
            |value: &str, places| has_excess_digits(number(value), Decimals::Places(places));
        assert!(excess("1234", -2));
        assert!(!excess("1200", -2));
        assert!(excess("1.25", 1));
        assert!(!excess("1.20", 1));
        assert!(!excess("1", -40));
        assert!(!has_excess_digits(number("1.234"), Decimals::Infinite));
    }
}
