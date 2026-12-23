//! Rules between facts and the declarations of their concepts: that a schema
//! declares the concept, the kind of period a concept is reported for, and the units
//! of monetary and shares facts.
//!
//! Whether a fact whose concept no schema declares is an error depends on what the
//! taxonomy left out. With the whole taxonomy, or a namespace some schema read
//! declares concepts in, it always is. When schemas that were imported are missing,
//! as when a filing is explored without the packages of its standard taxonomies, a
//! namespace one of them is imported for, or one no schema read knows (a missing
//! schema may import it in turn), is left unchecked, with one warning per namespace
//! naming the schemas that are missing.

use std::collections::{HashMap, HashSet};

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
    let mut undeclared = Undeclared::of(taxonomy);
    let mut findings = Vec::new();
    for fact in &report.facts {
        let Some(concept) = concepts.get(&fact.concept) else {
            findings.extend(undeclared.fact(fact));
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
    findings.extend(undeclared.not_checked());
    findings
}

/// The facts whose concept no schema declares, and the namespaces left unchecked
/// because a schema that was not supplied may declare them.
struct Undeclared<'a> {
    /// The namespaces some schema that was read declares concepts in.
    declared: HashSet<&'a str>,
    /// The first missing schema each namespace was imported for.
    imported: HashMap<&'a str, &'a str>,
    /// The missing schemas that were imported, in the order they were found.
    missing: Vec<&'a str>,
    /// The namespaces with facts left unchecked, in the order first found.
    not_checked: Vec<(&'a str, String)>,
    seen: HashSet<&'a str>,
}

impl<'a> Undeclared<'a> {
    fn of(taxonomy: &'a Taxonomy) -> Self {
        let mut imported = HashMap::new();
        let mut missing = Vec::new();
        for document in &taxonomy.missing {
            if let Some(namespace) = taxonomy.missing_namespaces.get(document) {
                imported
                    .entry(namespace.as_str())
                    .or_insert(document.as_str());
                missing.push(document.as_str());
            }
        }
        Self {
            declared: taxonomy
                .concepts
                .iter()
                .map(|concept| concept.name.namespace())
                .collect(),
            imported,
            missing,
            not_checked: Vec::new(),
            seen: HashSet::new(),
        }
    }

    /// The finding of a fact whose concept no schema declares, or none when its
    /// namespace is left unchecked.
    fn fact(&mut self, fact: &'a Fact) -> Option<Finding> {
        let namespace = fact.concept.namespace();
        if !self.declared.contains(namespace)
            && let Some(schemas) = self.schemas_for(namespace)
        {
            if self.seen.insert(namespace) {
                self.not_checked.push((namespace, schemas));
            }
            return None;
        }
        let message = format!(
            "fact {} has no schema definition: no schema of the taxonomy declares its concept",
            fact.concept
        );
        Some(at(fact, Rule::UndeclaredConcept, message))
    }

    /// The missing schemas that may declare `namespace`: the one imported for it, or
    /// else every one imported, as any of them may import it in turn.
    fn schemas_for(&self, namespace: &str) -> Option<String> {
        if let Some(schema) = self.imported.get(namespace) {
            return Some((*schema).to_owned());
        }
        (!self.missing.is_empty()).then(|| self.missing.join(", "))
    }

    /// One warning for each namespace whose facts were left unchecked.
    fn not_checked(self) -> impl Iterator<Item = Finding> {
        self.not_checked.into_iter().map(|(namespace, schemas)| {
            let message = format!(
                "facts of {namespace} were not checked against the declarations of their \
                 concepts, as these schemas were not supplied: {schemas}"
            );
            Finding::new(Rule::ConceptsNotChecked, message, None)
        })
    }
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
