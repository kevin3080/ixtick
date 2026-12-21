//! Calculation 1.1 in round-to-nearest mode: a reported total agrees with its
//! contributing facts when the interval its `decimals` give it meets the sum of their
//! intervals, each multiplied by the weight of its arc. The arcs of XBRL 2.1 and
//! those of Calculation 1.1 are both checked this way.

use rust_decimal::Decimal;

use super::{Semantics, Value};
use crate::{
    model::{ConceptArc, Fact, FactValue, Finding, Rule},
    validate::{
        describe,
        interval::{Agreement, Interval, agreement, has_excess_digits},
    },
};

pub(super) struct Calc11;

impl Semantics for Calc11 {
    type Known = Interval;
    type Sum = Interval;

    const ARCROLES: &'static [&'static str] =
        &[ConceptArc::SUMMATION_ITEM, ConceptArc::SUMMATION_ITEM_11];
    const DUPLICATE_RELATIONSHIPS: bool = true;
    const INCONSISTENCY: Rule = Rule::InconsistentCalculation;

    /// Facts with excess digits are reported and block the value; duplicates that
    /// agree give the interval they share, and others block it.
    fn value(&self, facts: &[&Fact], findings: &mut Vec<Finding>) -> Value<Interval> {
        let excess: Vec<&Fact> = facts
            .iter()
            .copied()
            .filter(|fact| excess_digits(fact))
            .collect();
        if !excess.is_empty() {
            findings.extend(excess.iter().map(|fact| excess_finding(fact)));
            return Value::Blocked;
        }
        match agreement(facts) {
            Agreement::Nil => Value::Nil,
            Agreement::Unknown | Agreement::Disagree => Value::Blocked,
            Agreement::Interval(interval) => Value::Known(interval),
        }
    }

    fn zero(&self) -> Interval {
        Interval::ZERO
    }

    fn add(&self, sum: Interval, item: Interval, weight: Decimal) -> Option<Interval> {
        Some(sum.plus(item.times(weight)))
    }

    fn disagreement(&self, total: Interval, sum: &Interval) -> Option<String> {
        match total.intersection(*sum) {
            Some(_) => None,
            None => Some(sum.to_string()),
        }
    }
}

fn excess_digits(fact: &Fact) -> bool {
    match (&fact.value, fact.decimals) {
        (FactValue::Numeric(value), Some(decimals)) => has_excess_digits(*value, decimals),
        _ => false,
    }
}

fn excess_finding(fact: &Fact) -> Finding {
    let message = format!(
        "{} is {}, with digits beyond its decimals, so the calculations it takes part in \
         are not checked: context {}",
        fact.concept,
        describe(fact),
        fact.context_ref
    );
    let position = fact.inline.as_ref().map(|inline| inline.offset);
    Finding::new(Rule::ExcessDigits, message, position)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate::calculations::{CalculationMode, fixtures::*};

    fn rules(facts: &[&str]) -> Vec<Rule> {
        rules_in(
            CalculationMode::Calc11,
            &taxonomy(ConceptArc::SUMMATION_ITEM_11),
            facts,
        )
    }

    #[test]
    fn totals_that_agree_within_rounding_are_consistent() {
        assert_eq!(
            rules(&["Assets=10", "Cash=7", "Loans=4", "Allowance=1"]),
            []
        );
        assert_eq!(rules(&["Assets=12", "Cash=7.4@1", "Loans=4.4@1"]), []);
        assert_eq!(rules(&["Assets=12000@-3", "Cash=7400", "Loans=4400"]), []);
    }

    #[test]
    fn duplicates_that_agree_merge_and_others_block_the_total() {
        assert_eq!(
            rules(&["Assets=11", "Assets=11000@-3", "Cash=7", "Loans=4"]),
            []
        );
        assert_eq!(rules(&["Assets=13", "Cash=7", "Cash=8", "Loans=4"]), []);
        assert_eq!(rules(&["Assets=13", "Assets=14", "Cash=7"]), []);
        assert_eq!(rules(&["Assets=13", "Cash=7@", "Loans=4"]), []);
    }

    #[test]
    fn excess_digits_block_the_total_and_are_reported_once() {
        let found = rules(&[
            "Assets=13",
            "Cash=7.5",
            "Loans=4",
            "Assets/d=3",
            "Cash/d=7.5",
        ]);
        assert_eq!(found, [Rule::ExcessDigits, Rule::ExcessDigits]);
        let found = check_in(
            CalculationMode::Calc11,
            &taxonomy(ConceptArc::SUMMATION_ITEM_11),
            &["Assets=13.25@1", "Cash=7"],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(
            found.first().unwrap().message,
            "ex:Assets is 13.25 (decimals 1), with digits beyond its decimals, so the \
             calculations it takes part in are not checked: context c"
        );
    }

    #[test]
    fn exact_values_must_add_up_exactly() {
        assert_eq!(rules(&["Assets=11@INF", "Cash=7@INF", "Loans=4@INF"]), []);
        assert_eq!(
            rules(&["Assets=11@INF", "Cash=7@INF", "Loans=4.01@INF"]),
            [Rule::InconsistentCalculation]
        );
    }

    #[test]
    fn both_arcroles_are_checked() {
        let found = rules_in(
            CalculationMode::Calc11,
            &taxonomy(ConceptArc::SUMMATION_ITEM),
            &["Assets=13", "Cash=7", "Loans=4"],
        );
        assert_eq!(found, [Rule::InconsistentCalculation]);
    }
}
