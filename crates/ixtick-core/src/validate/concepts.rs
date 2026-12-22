//! Rules between facts and the declarations of their concepts: the kind of period
//! a concept is reported for, and the units of monetary and shares facts. Concepts
//! the taxonomy does not declare, or whose type it cannot trace, are not checked.

use std::collections::HashMap;

use crate::model::{
    Concept, Context, Derivations, Fact, Finding, Period, PeriodType, QName, Report, Rule,
    Taxonomy, Unit,
};

const ISO4217: &str = "http://www.xbrl.org/2003/iso4217";
const XBRLI: &str = "http://www.xbrl.org/2003/instance";

/// The findings of the facts of `report` against the concepts of `taxonomy`.
pub(super) fn check(
    report: &Report,
    taxonomy: &Taxonomy,
    derivations: &Derivations,
) -> Vec<Finding> {
    let concepts: HashMap<&QName, &Concept> = taxonomy
        .concepts
        .iter()
        .map(|concept| (&concept.name, concept))
        .collect();
    let contexts: HashMap<&str, &Context> = report
        .contexts
        .iter()
        .map(|context| (context.id.as_str(), context))
        .collect();
    let units: HashMap<&str, &Unit> = report
        .units
        .iter()
        .map(|unit| (unit.id.as_str(), unit))
        .collect();
    let mut findings = Vec::new();
    for fact in &report.facts {
        let Some(concept) = concepts.get(&fact.concept) else {
            continue;
        };
        if let Some(context) = contexts.get(fact.context_ref.as_str()) {
            findings.extend(period(fact, concept, context));
        }
        let unit = fact.unit_ref.as_deref().and_then(|id| units.get(id));
        let derivation = concept
            .data_type
            .as_ref()
            .and_then(|data_type| derivations.of(data_type));
        if let (Some(unit), Some(derivation)) = (unit, derivation) {
            let rules = if derivation.is_monetary() {
                Some(MONETARY)
            } else if derivation.is_shares() {
                Some(SHARES)
            } else {
                None
            };
            findings.extend(rules.and_then(|rules| rules.check(fact, unit)));
        }
    }
    findings
}

fn period(fact: &Fact, concept: &Concept, context: &Context) -> Option<Finding> {
    let (period_type, found) = match (concept.period_type?, context.period) {
        (PeriodType::Instant, Period::Instant(_))
        | (PeriodType::Duration, Period::Duration { .. } | Period::Forever) => return None,
        (PeriodType::Instant, _) => ("instant", "a duration"),
        (PeriodType::Duration, _) => ("duration", "an instant"),
    };
    let message = format!(
        "{} has period type {period_type}, but context {} has {found} period",
        fact.concept, context.id
    );
    Some(at(fact, Rule::ContextPeriodType, message))
}

/// The unit rules of one kind of fact (XBRL 2.1 §4.8.2).
#[derive(Clone, Copy)]
struct UnitRules {
    kind: &'static str,
    single: Rule,
    measure: Rule,
    expected: &'static str,
    accepts: fn(&QName) -> bool,
}

const MONETARY: UnitRules = UnitRules {
    kind: "monetary",
    single: Rule::MonetaryUnitNotSingleMeasure,
    measure: Rule::MonetaryUnitNotMonetaryMeasure,
    expected: "an ISO 4217 currency",
    accepts: is_currency,
};

const SHARES: UnitRules = UnitRules {
    kind: "shares",
    single: Rule::SharesUnitNotSingleMeasure,
    measure: Rule::SharesUnitNotSharesMeasure,
    expected: "xbrli:shares",
    accepts: is_shares,
};

impl UnitRules {
    fn check(self, fact: &Fact, unit: &Unit) -> Option<Finding> {
        let rule = match (unit.numerators.as_slice(), unit.denominators.is_empty()) {
            ([measure], true) if (self.accepts)(measure) => return None,
            ([_], true) => self.measure,
            _ => self.single,
        };
        let message = format!(
            "{} is {}, so its unit must be {} alone, but unit {} is {unit}",
            fact.concept, self.kind, self.expected, unit.id
        );
        Some(at(fact, rule, message))
    }
}

fn is_currency(measure: &QName) -> bool {
    let code = measure.local_name();
    measure.namespace() == ISO4217
        && code.len() == 3
        && code.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn is_shares(measure: &QName) -> bool {
    measure.namespace() == XBRLI && measure.local_name() == "shares"
}

fn at(fact: &Fact, rule: Rule, message: String) -> Finding {
    let position = fact.inline.as_ref().map(|inline| inline.offset);
    Finding::new(rule, message, position)
}
