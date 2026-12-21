//! Rules over a whole report, independent of the format it was read from: they look
//! at the model only, so every reader shares them.

mod calculations;
mod duplicates;
mod equality;
mod interval;

use crate::model::{Fact, FactValue, Finding, Report, Taxonomy};

/// The findings of the rules that need every fact of a report.
pub(crate) fn report(report: &Report) -> Vec<Finding> {
    duplicates::inconsistent(report)
}

/// The findings of the rules that need the taxonomy of a report: its calculations.
pub(crate) fn with_taxonomy(report: &Report, taxonomy: &Taxonomy) -> Vec<Finding> {
    calculations::check(report, taxonomy)
}

/// How much of a text value a finding shows: text blocks can be whole pages.
pub(super) const SHOWN_CHARACTERS: usize = 60;

/// A fact's value as findings show it.
pub(super) fn describe(fact: &Fact) -> String {
    match (&fact.value, fact.decimals) {
        (FactValue::Numeric(value), Some(decimals)) => format!("{value} (decimals {decimals})"),
        (FactValue::Numeric(value), None) => value.to_string(),
        (FactValue::Nil, _) => "nil".to_owned(),
        (FactValue::Text(text), _) => {
            let mut shown: String = text.chars().take(SHOWN_CHARACTERS).collect();
            if shown.len() < text.len() {
                shown.push('…');
            }
            format!("\"{shown}\"")
        }
    }
}
