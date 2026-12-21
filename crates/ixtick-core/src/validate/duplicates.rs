//! Duplicate facts whose values disagree, as the XBRL International note *Handling
//! Duplicate Facts in XBRL and Inline XBRL* defines them.

use std::collections::HashMap;

use jiff::civil;
use rust_decimal::Decimal;

use crate::model::{
    Context, Decimals, Dimension, Fact, FactValue, Finding, Period, QName, Report, Rule, Unit,
};

/// What makes two contexts equivalent: the same entity, the same period as points in
/// time, and the same dimensions in any order.
#[derive(PartialEq, Eq, Hash)]
struct ContextKey<'r> {
    scheme: &'r str,
    identifier: &'r str,
    period: PeriodKey,
    segment: Vec<&'r Dimension>,
    scenario: Vec<&'r Dimension>,
}

#[derive(PartialEq, Eq, Hash)]
enum PeriodKey {
    Instant(civil::DateTime),
    Duration(civil::DateTime, civil::DateTime),
    Forever,
}

/// What makes two units equivalent: the same measures in any order.
#[derive(PartialEq, Eq, Hash)]
struct UnitKey<'r> {
    numerators: Vec<&'r QName>,
    denominators: Vec<&'r QName>,
}

/// One finding for each set of duplicates that are not consistent. Text facts are
/// duplicates only in the same language, compared ignoring case.
pub(super) fn inconsistent(report: &Report) -> Vec<Finding> {
    let contexts: HashMap<&str, ContextKey<'_>> = report
        .contexts
        .iter()
        .map(|context| (context.id.as_str(), context_key(context)))
        .collect();
    let units: HashMap<&str, UnitKey<'_>> = report
        .units
        .iter()
        .map(|unit| (unit.id.as_str(), unit_key(unit)))
        .collect();
    let mut indexes = HashMap::new();
    let mut sets: Vec<Vec<&Fact>> = Vec::new();
    for fact in &report.facts {
        let unit = match fact.unit_ref.as_deref() {
            Some(unit) => match units.get(unit) {
                Some(unit) => Some(unit),
                None => continue,
            },
            None => None,
        };
        let Some(context) = contexts.get(fact.context_ref.as_str()) else {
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

fn context_key(context: &Context) -> ContextKey<'_> {
    let period = match context.period {
        Period::Instant(date) => PeriodKey::Instant(date.as_end()),
        Period::Duration { start, end } => PeriodKey::Duration(start.as_start(), end.as_end()),
        Period::Forever => PeriodKey::Forever,
    };
    ContextKey {
        scheme: &context.entity.scheme,
        identifier: &context.entity.identifier,
        period,
        segment: by_dimension(&context.entity.segment),
        scenario: by_dimension(&context.scenario),
    }
}

/// Dimensions sorted by their axis, which appears at most once in a context.
fn by_dimension(dimensions: &[Dimension]) -> Vec<&Dimension> {
    let mut sorted: Vec<&Dimension> = dimensions.iter().collect();
    sorted.sort_by_key(|dimension| name_key(dimension.dimension()));
    sorted
}

fn unit_key(unit: &Unit) -> UnitKey<'_> {
    UnitKey {
        numerators: by_name(&unit.numerators),
        denominators: by_name(&unit.denominators),
    }
}

fn by_name(measures: &[QName]) -> Vec<&QName> {
    let mut sorted: Vec<&QName> = measures.iter().collect();
    sorted.sort_by_key(|measure| name_key(measure));
    sorted
}

fn name_key(name: &QName) -> (&str, &str) {
    (name.namespace(), name.local_name())
}

/// Whether the values agree: numbers as [`numbers_agree`] tells, other values when
/// they are all the same.
fn consistent(set: &[&Fact]) -> bool {
    if set.iter().any(|fact| fact.unit_ref.is_some()) {
        return numbers_agree(set);
    }
    let mut values = set.iter().map(|fact| &fact.value);
    let first = values.next();
    values.all(|value| Some(value) == first)
}

/// Whether numbers agree: all nil, or every value within the rounding interval of the
/// others, facts with the same `decimals` having the same value.
fn numbers_agree(set: &[&Fact]) -> bool {
    let mut values = Vec::with_capacity(set.len());
    for fact in set {
        match (&fact.value, fact.decimals) {
            (FactValue::Numeric(value), Some(decimals)) => values.push((*value, decimals)),
            // A fact with `precision` instead of `decimals`: its accuracy is not known.
            (FactValue::Numeric(_), None) => return true,
            (FactValue::Nil | FactValue::Text(_), _) => {}
        }
    }
    if values.is_empty() {
        return true;
    }
    if values.len() < set.len() {
        return false;
    }
    let mut by_decimals: HashMap<Decimals, Decimal> = HashMap::new();
    let mut lowest: Option<Decimal> = None;
    let mut highest: Option<Decimal> = None;
    for (value, decimals) in values {
        if by_decimals
            .insert(decimals, value)
            .is_some_and(|other| other != value)
        {
            return false;
        }
        let half = half_interval(decimals);
        if let Some(lower) = half.and_then(|half| value.checked_sub(half)) {
            lowest = Some(lowest.map_or(lower, |lowest| lowest.max(lower)));
        }
        if let Some(upper) = half.and_then(|half| value.checked_add(half)) {
            highest = Some(highest.map_or(upper, |highest| highest.min(upper)));
        }
    }
    lowest
        .zip(highest)
        .is_none_or(|(lower, upper)| lower <= upper)
}

/// Half the width of the interval a value with these `decimals` stands for, or `None`
/// when it is wider than any decimal value.
fn half_interval(decimals: Decimals) -> Option<Decimal> {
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

fn finding(set: &[&Fact]) -> Finding {
    let concept = set.first().map(|fact| fact.concept.to_string());
    let values: Vec<String> = set.iter().map(|fact| describe(fact)).collect();
    let message = format!(
        "{} is reported with values that disagree for the same context and unit: {}",
        concept.unwrap_or_default(),
        values.join(", ")
    );
    let position = set
        .first()
        .and_then(|fact| fact.inline.as_ref())
        .map(|inline| inline.offset);
    Finding::new(Rule::InconsistentDuplicateFacts, message, position)
}

/// How much of a text value a finding shows: text blocks can be whole pages.
const SHOWN_CHARACTERS: usize = 60;

fn describe(fact: &Fact) -> String {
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

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;
    use crate::model::{Entity, PeriodDate};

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

    #[test]
    fn half_intervals_follow_decimals() {
        let half = |places| half_interval(Decimals::Places(places));
        assert_eq!(half(0), Some(Decimal::from_str("0.5").unwrap()));
        assert_eq!(half(2), Some(Decimal::from_str("0.005").unwrap()));
        assert_eq!(half(-3), Some(Decimal::from(500)));
        assert_eq!(half(40), Some(Decimal::ZERO));
        assert_eq!(half(-40), None);
        assert_eq!(half_interval(Decimals::Infinite), Some(Decimal::ZERO));
    }
}
