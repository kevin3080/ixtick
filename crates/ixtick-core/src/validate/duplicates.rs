//! Duplicate facts whose values disagree, as the XBRL International note *Handling
//! Duplicate Facts in XBRL and Inline XBRL* defines them.

use std::collections::HashMap;

use super::{
    describe,
    equality::Equivalences,
    interval::{Agreement, agreement},
};
use crate::model::{Fact, Finding, Report, Rule};

/// One finding for each set of duplicates that are not consistent. Text facts are
/// duplicates only in the same language, compared ignoring case.
pub(super) fn inconsistent(report: &Report) -> Vec<Finding> {
    let equivalences = Equivalences::of(report);
    let mut indexes = HashMap::new();
    let mut sets: Vec<Vec<&Fact>> = Vec::new();
    for fact in &report.facts {
        let Some((context, unit)) = equivalences.of_fact(fact) else {
            continue;
        };
        let language = fact.language.as_deref().map(str::to_lowercase);
        let index = *indexes
            .entry((&fact.concept, context, unit, language))
            .or_insert(sets.len());
        match sets.get_mut(index) {
            Some(set) => set.push(fact),
            None => sets.push(vec![fact]),
        }
    }
    sets.iter()
        .filter(|set| set.len() > 1 && !consistent(set))
        .map(|set| finding(set))
        .collect()
}

/// Whether the values agree: numbers unless [`agreement`] finds they disagree, other
/// values when they are all the same.
fn consistent(set: &[&Fact]) -> bool {
    if set.iter().any(|fact| fact.unit_ref.is_some()) {
        return agreement(set) != Agreement::Disagree;
    }
    let mut values = set.iter().map(|fact| &fact.value);
    let first = values.next();
    values.all(|value| Some(value) == first)
}

fn finding(set: &[&Fact]) -> Finding {
    let concept = set.first().map(|fact| fact.concept.to_string());
    let values: Vec<String> = set.iter().map(|fact| describe(fact)).collect();
    let message = format!(
        "{} is reported with values that disagree for the same context and unit: {}",
        concept.unwrap_or_default(),
        values.join(", ")
    );
    match set.first() {
        Some(fact) => Finding::of_fact(Rule::InconsistentDuplicateFacts, message, fact),
        None => Finding::new(Rule::InconsistentDuplicateFacts, message, None),
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use jiff::civil;
    use rust_decimal::Decimal;

    use super::*;
    use crate::model::{Context, Decimals, Dimension, Entity, Period, PeriodDate, QName, Unit};
    use crate::{model::FactValue, validate::SHOWN_CHARACTERS};

    fn context(id: &str, period: PeriodDate, dimensions: [&str; 2]) -> Context {
        let explicit = |axis: &str| Dimension::Explicit {
            dimension: QName::new("urn:ex", axis),
            member: QName::new("urn:ex", "M"),
        };
        Context {
            id: id.to_owned(),
            entity: Entity {
                scheme: "s".to_owned(),
                identifier: "1".to_owned(),
                segment: dimensions
                    .iter()
                    .filter(|axis| !axis.is_empty())
                    .map(|axis| explicit(axis))
                    .collect(),
            },
            period: Period::Instant(period),
            scenario: vec![],
        }
    }

    fn report(facts: &[(&str, &str, Option<Decimals>)]) -> Report {
        let end_of_year = PeriodDate::Date(civil::date(2025, 12, 31));
        let midnight = PeriodDate::DateTime(civil::date(2026, 1, 1).at(0, 0, 0, 0));
        Report {
            contexts: vec![
                context("a", end_of_year, ["X", "Y"]),
                context("b", midnight, ["Y", "X"]),
                context("c", end_of_year, ["", ""]),
            ],
            units: vec![Unit {
                id: "usd".to_owned(),
                numerators: vec![QName::new("http://www.xbrl.org/2003/iso4217", "USD")],
                denominators: vec![],
            }],
            facts: facts
                .iter()
                .map(|(context, value, decimals)| Fact {
                    id: None,
                    concept: QName::new("urn:ex", "Assets").with_prefix("ex"),
                    context_ref: (*context).to_owned(),
                    unit_ref: Some("usd".to_owned()),
                    value: match *value {
                        "nil" => FactValue::Nil,
                        value => FactValue::Numeric(Decimal::from_str(value).unwrap()),
                    },
                    decimals: *decimals,
                    language: None,
                    inline: None,
                })
                .collect(),
            ..Report::default()
        }
    }

    const THOUSANDS: Option<Decimals> = Some(Decimals::Places(-3));
    const UNITS: Option<Decimals> = Some(Decimals::Places(0));

    fn findings(facts: &[(&str, &str, Option<Decimals>)]) -> Vec<Finding> {
        inconsistent(&report(facts))
    }

    #[test]
    fn values_that_agree_within_their_decimals_are_consistent() {
        assert_eq!(
            findings(&[("a", "1000", THOUSANDS), ("b", "1000", THOUSANDS)]),
            []
        );
        assert_eq!(
            findings(&[("a", "1000", THOUSANDS), ("b", "1234", UNITS)]),
            []
        );
        assert_eq!(
            findings(&[("a", "1000", THOUSANDS), ("b", "1500", UNITS)]),
            []
        );
        assert_eq!(findings(&[("a", "nil", None), ("b", "nil", None)]), []);
    }

    #[test]
    fn values_that_disagree_are_inconsistent_in_equivalent_contexts() {
        let found = findings(&[("a", "1000", THOUSANDS), ("b", "1501", UNITS)]);
        assert_eq!(found.len(), 1);
        assert_eq!(
            found.first().unwrap().message,
            "ex:Assets is reported with values that disagree for the same context and unit: \
             1000 (decimals -3), 1501 (decimals 0)"
        );
        assert_eq!(found.first().unwrap().severity(), crate::Severity::Warning);
        assert_eq!(findings(&[("a", "1", UNITS), ("b", "1.4", UNITS)]).len(), 1);
        assert_eq!(findings(&[("a", "1", UNITS), ("b", "nil", None)]).len(), 1);
    }

    #[test]
    fn different_contexts_are_not_duplicates() {
        assert_eq!(findings(&[("a", "1", UNITS), ("c", "2", UNITS)]), []);
    }

    #[test]
    fn facts_without_decimals_are_not_compared() {
        assert_eq!(findings(&[("a", "1", None), ("b", "2", UNITS)]), []);
    }

    fn text_report(facts: &[(&str, Option<&str>)]) -> Report {
        let mut report = report(&[]);
        report.facts = facts
            .iter()
            .map(|(value, language)| Fact {
                id: None,
                concept: QName::new("urn:ex", "Name").with_prefix("ex"),
                context_ref: "a".to_owned(),
                unit_ref: None,
                value: FactValue::Text((*value).to_owned()),
                decimals: None,
                language: language.map(str::to_owned),
                inline: None,
            })
            .collect();
        report
    }

    #[test]
    fn texts_are_duplicates_in_the_same_language_ignoring_case() {
        let found = |facts: &[(&str, Option<&str>)]| inconsistent(&text_report(facts));
        assert_eq!(found(&[("Acme", Some("en")), ("Acme", Some("EN"))]), []);
        assert_eq!(found(&[("Acme", Some("en")), ("Acmé", Some("es"))]), []);
        let disagree = found(&[
            ("Acme", Some("en")),
            ("Acme Inc", Some("en-us")),
            ("Acme Inc", Some("en")),
        ]);
        assert_eq!(disagree.len(), 1);
        assert_eq!(
            disagree.first().unwrap().message,
            "ex:Name is reported with values that disagree for the same context and unit: \
             \"Acme\", \"Acme Inc\""
        );
    }

    #[test]
    fn long_texts_are_shortened_in_findings() {
        let long = "x".repeat(100);
        let found = inconsistent(&text_report(&[("short", None), (&long, None)]));
        let message = &found.first().unwrap().message;
        assert!(message.ends_with(&format!("\"{}…\"", "x".repeat(SHOWN_CHARACTERS))));
    }

    #[test]
    fn facts_with_unknown_contexts_or_units_are_left_out() {
        let mut report = report(&[("a", "1", UNITS), ("a", "2", UNITS)]);
        let mut facts = report.facts.iter_mut();
        facts.next().unwrap().unit_ref = Some("missing".to_owned());
        facts.next().unwrap().context_ref = "missing".to_owned();
        assert_eq!(inconsistent(&report), []);
    }

    #[test]
    fn values_at_the_edge_of_the_decimal_range_do_not_overflow() {
        let max = Decimal::MAX.to_string();
        assert_eq!(findings(&[("a", &max, UNITS), ("b", &max, UNITS)]), []);
        let min = Decimal::MIN.to_string();
        assert_eq!(findings(&[("a", &min, UNITS), ("b", &min, UNITS)]), []);
    }

    #[test]
    fn values_without_decimals_are_described_alone() {
        let report = report(&[("a", "12", None)]);
        let fact = report.facts.first().unwrap();
        assert_eq!(describe(fact), "12");
    }
}
