//! XBRL 2.1 §5.2.5.2: each contributing value is rounded to its own `decimals` and
//! multiplied by the weight of its arc; their sum, rounded to the `decimals` of the
//! total, must equal the total rounded the same way. Rounding is half to even, as
//! Arelle does. A total or contributing concept reported by more than one fact in
//! the same context and unit is not checked, even when the values agree.

use rust_decimal::{Decimal, RoundingStrategy};

use super::{Semantics, Value};
use crate::model::{ConceptArc, Decimals, Fact, FactValue, Finding, Rule};

pub(super) struct Xbrl21;

/// A value rounded to its `decimals`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Rounded {
    value: Decimal,
    decimals: Decimals,
}

impl Semantics for Xbrl21 {
    type Known = Rounded;
    type Sum = Decimal;

    const ARCROLES: &'static [&'static str] = &[ConceptArc::SUMMATION_ITEM];
    const DUPLICATE_RELATIONSHIPS: bool = false;
    const INCONSISTENCY: Rule = Rule::CalculationInconsistency;

    /// The one value its facts report, rounded; nil facts do not count, and more
    /// than one value, or a value without `decimals`, blocks it.
    fn value(&self, facts: &[&Fact], _findings: &mut Vec<Finding>) -> Value<Rounded> {
        let mut values = facts.iter().filter_map(|fact| match fact.value {
            FactValue::Numeric(value) => Some((value, fact.decimals)),
            FactValue::Nil | FactValue::Text(_) => None,
        });
        let Some((value, decimals)) = values.next() else {
            return Value::Nil;
        };
        if values.next().is_some() {
            return Value::Blocked;
        }
        decimals
            .and_then(|decimals| {
                let value = round_half_even(value, decimals)?;
                Some(Value::Known(Rounded { value, decimals }))
            })
            .unwrap_or(Value::Blocked)
    }

    /// A total is checked only when one fact reports it, nil facts included.
    fn checks_total(&self, facts: &[&Fact]) -> bool {
        facts.len() == 1
    }

    fn zero(&self) -> Decimal {
        Decimal::ZERO
    }

    fn add(&self, sum: Decimal, item: Rounded, weight: Decimal) -> Option<Decimal> {
        item.value
            .checked_mul(weight)
            .and_then(|weighted| sum.checked_add(weighted))
    }

    fn disagreement(&self, total: Rounded, sum: &Decimal) -> Option<String> {
        let computed = round_half_even(*sum, total.decimals)?;
        (computed != total.value).then(|| computed.normalize().to_string())
    }
}

/// `value` rounded to `decimals` places, half to even, or `None` when the result is
/// beyond what a decimal holds.
fn round_half_even(value: Decimal, decimals: Decimals) -> Option<Decimal> {
    let Decimals::Places(places) = decimals else {
        return Some(value);
    };
    if let Ok(places) = u32::try_from(places) {
        return Some(value.round_dp_with_strategy(places, RoundingStrategy::MidpointNearestEven));
    }
    let Some(unit) = 10_i128
        .checked_pow(places.unsigned_abs())
        .and_then(|power| Decimal::try_from_i128_with_scale(power, 0).ok())
    else {
        // A unit wider than any decimal: every value is nearer zero than half of it.
        return Some(Decimal::ZERO);
    };
    let rest = value.checked_rem(unit)?;
    let truncated = value.checked_sub(rest)?;
    let half = unit.checked_div(Decimal::TWO)?;
    let odd = !truncated
        .checked_div(unit)?
        .checked_rem(Decimal::TWO)?
        .is_zero();
    let away = rest.abs() > half || (rest.abs() == half && odd);
    if !away {
        return Some(truncated);
    }
    if value.is_sign_negative() {
        truncated.checked_sub(unit)
    } else {
        truncated.checked_add(unit)
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;
    use crate::{
        model::ConceptArc,
        validate::calculations::{CalculationMode, fixtures::*},
    };

    fn round(value: &str, places: i32) -> String {
        round_half_even(Decimal::from_str(value).unwrap(), Decimals::Places(places))
            .unwrap()
            .normalize()
            .to_string()
    }

    #[test]
    fn rounding_goes_half_to_even() {
        assert_eq!(round("2.5", 0), "2");
        assert_eq!(round("3.5", 0), "4");
        assert_eq!(round("-2.5", 0), "-2");
        assert_eq!(round("1.235", 2), "1.24");
        assert_eq!(round("2500", -3), "2000");
        assert_eq!(round("3500", -3), "4000");
        assert_eq!(round("-3500", -3), "-4000");
        assert_eq!(round("-2501", -3), "-3000");
        assert_eq!(round("1499.99", -3), "1000");
        assert_eq!(round("12345", -40), "0");
        assert_eq!(
            round_half_even(Decimal::from(7), Decimals::Infinite),
            Some(Decimal::from(7))
        );
    }

    #[test]
    fn rounding_beyond_a_decimal_is_none() {
        assert_eq!(round_half_even(Decimal::MAX, Decimals::Places(-1)), None);
    }

    fn rules(facts: &[&str]) -> Vec<Rule> {
        rules_in(
            CalculationMode::Xbrl21,
            &taxonomy(ConceptArc::SUMMATION_ITEM),
            facts,
        )
    }

    #[test]
    fn contributing_values_are_rounded_before_they_are_added() {
        assert_eq!(rules(&["Assets=11", "Cash=7.4@0", "Loans=4.4@0"]), []);
        assert_eq!(
            rules(&["Assets=12", "Cash=7.4@0", "Loans=4.4@0"]),
            [Rule::CalculationInconsistency]
        );
        assert_eq!(rules(&["Assets=12", "Cash=7.4@1", "Loans=4.4@1"]), []);
        assert_eq!(rules(&["Assets=12000@-3", "Cash=7400", "Loans=4400"]), []);
        assert_eq!(
            rules(&["Assets=11@INF", "Cash=7@INF", "Loans=4.01@INF"]),
            [Rule::CalculationInconsistency]
        );
    }

    #[test]
    fn the_message_shows_the_rounded_sum() {
        let found = check_in(
            CalculationMode::Xbrl21,
            &taxonomy(ConceptArc::SUMMATION_ITEM),
            &["Assets=13", "Cash=7", "Loans=4", "Allowance=1"],
        );
        assert_eq!(
            found.first().unwrap().message,
            "ex:Assets is 13 (decimals 0) but its contributing facts add up to 10: \
             context c, unit usd, link role urn:ex:role:balance"
        );
        assert_eq!(
            found.first().unwrap().rule.code(),
            "xbrl.5.2.5.2:calcInconsistency"
        );
    }

    #[test]
    fn duplicates_leave_the_total_unchecked() {
        assert_eq!(rules(&["Assets=13", "Assets=13", "Cash=7", "Loans=4"]), []);
        assert_eq!(rules(&["Assets=13", "Assets=nil", "Cash=7", "Loans=4"]), []);
        assert_eq!(rules(&["Assets=13", "Cash=7", "Cash=7", "Loans=4"]), []);
        assert_eq!(
            rules(&["Assets=13", "Cash=7", "Cash=nil", "Loans=4"]),
            [Rule::CalculationInconsistency]
        );
        assert_eq!(rules(&["Assets=13", "Cash=7@", "Loans=4"]), []);
    }

    #[test]
    fn only_xbrl_2_1_arcs_are_checked() {
        let found = rules_in(
            CalculationMode::Xbrl21,
            &taxonomy(ConceptArc::SUMMATION_ITEM_11),
            &["Assets=13", "Cash=7", "Loans=4"],
        );
        assert_eq!(found, []);
    }

    #[test]
    fn sums_beyond_a_decimal_are_not_checked() {
        let max = Decimal::MAX.to_string();
        let cash = format!("Cash={max}");
        let loans = format!("Loans={max}");
        assert_eq!(rules(&["Assets=1", &cash, &loans]), []);
    }
}
