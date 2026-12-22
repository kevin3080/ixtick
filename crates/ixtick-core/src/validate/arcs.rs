//! Rules over the calculation arcs themselves, whatever the facts: their weights
//! against the balances of their concepts, and the types of those concepts. Arcs
//! with a concept the taxonomy does not declare, or whose type it cannot trace,
//! are checked only as far as what is known allows.

use std::collections::HashMap;

use rust_decimal::Decimal;

use super::CalculationMode;
use crate::model::{
    Balance, Concept, ConceptArc, Derivation, Derivations, Finding, QName, Rule, Taxonomy,
};

const ARCROLES: [&str; 2] = [ConceptArc::SUMMATION_ITEM, ConceptArc::SUMMATION_ITEM_11];

/// The findings of the calculation arcs of `taxonomy`. Only Calculation 1.1 requires
/// decimal concepts at both ends.
pub(super) fn check(
    taxonomy: &Taxonomy,
    derivations: &Derivations,
    mode: CalculationMode,
) -> Vec<Finding> {
    let concepts: HashMap<&QName, &Concept> = taxonomy
        .concepts
        .iter()
        .map(|concept| (&concept.name, concept))
        .collect();
    let mut findings = Vec::new();
    for arcrole in ARCROLES {
        for arc in taxonomy.network(arcrole) {
            let (Some(from), Some(to)) = (concepts.get(&arc.from), concepts.get(&arc.to)) else {
                continue;
            };
            let derivation = |concept: &Concept| {
                concept
                    .data_type
                    .as_ref()
                    .and_then(|data_type| derivations.of(data_type))
            };
            let ends = [derivation(from), derivation(to)];
            let finding = |rule, problem: String| {
                let message = format!(
                    "the calculation arc from {} to {} in {} {problem}",
                    arc.from, arc.to, arc.link_role
                );
                Finding::new(rule, message, None)
            };
            if let Some(weight) = arc.weight {
                findings.extend(
                    weight_rule(from, to, weight).map(|(rule, problem)| finding(rule, problem)),
                );
            }
            if fails(&ends, Derivation::is_numeric) {
                findings.push(finding(
                    Rule::NonNumericCalc,
                    "has a concept that is not numeric".to_owned(),
                ));
            }
            if mode == CalculationMode::Calc11 && fails(&ends, Derivation::is_decimal) {
                findings.push(finding(
                    Rule::NonDecimalItemNode,
                    "has a concept that is not decimal".to_owned(),
                ));
            }
        }
    }
    findings
}

/// Whether the type of a concept at either end is known and fails `test`.
fn fails(ends: &[Option<Derivation>; 2], test: fn(&Derivation) -> bool) -> bool {
    ends.iter().flatten().any(|derivation| !test(derivation))
}

/// The rule a weight breaks: zero, or of the wrong sign for the balances of its
/// concepts (XBRL 2.1 §5.1.1.2).
fn weight_rule(from: &Concept, to: &Concept, weight: Decimal) -> Option<(Rule, String)> {
    if weight.is_zero() {
        return Some((Rule::ZeroWeight, "has a weight of zero".to_owned()));
    }
    let (from_balance, to_balance) = (from.balance?, to.balance?);
    let rule = match (from_balance == to_balance, weight.is_sign_negative()) {
        (true, true) => Rule::BalanceCalcWeightIllegalNegative,
        (false, false) => Rule::BalanceCalcWeightIllegalPositive,
        _ => return None,
    };
    let problem = format!(
        "has weight {weight} between a {} and a {} concept",
        balance(from_balance),
        balance(to_balance)
    );
    Some((rule, problem))
}

fn balance(balance: Balance) -> &'static str {
    match balance {
        Balance::Debit => "debit",
        Balance::Credit => "credit",
    }
}
