//! Calculation checks: a reported total against the sum of its contributing facts,
//! each multiplied by the weight of its arc. How values are rounded and compared
//! depends on the [`CalculationMode`]; each mode is a [`Semantics`].

mod calc11;
mod xbrl21;

use std::collections::HashMap;

use rust_decimal::Decimal;

use super::{
    describe,
    equality::{ContextKey, Equivalences, UnitKey},
};
use crate::model::{ConceptArc, Fact, FactValue, Finding, QName, Report, Rule, Taxonomy};

/// How calculations are checked.
///
/// ```
/// use ixtick_core::CalculationMode;
///
/// assert_eq!(CalculationMode::default(), CalculationMode::Calc11);
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CalculationMode {
    /// Calculation 1.1 in round-to-nearest mode, for the arcs of both XBRL 2.1 and
    /// Calculation 1.1: values stand for the interval their `decimals` give them.
    #[default]
    Calc11,
    /// XBRL 2.1 §5.2.5.2, for its own arcs only: values are rounded to their
    /// `decimals` before they are added, and totals with duplicate facts are not
    /// checked.
    Xbrl21,
}

/// The findings of the calculation networks of `taxonomy` over the facts of `report`.
pub(super) fn check(report: &Report, taxonomy: &Taxonomy, mode: CalculationMode) -> Vec<Finding> {
    match mode {
        CalculationMode::Calc11 => run(&calc11::Calc11, report, taxonomy),
        CalculationMode::Xbrl21 => run(&xbrl21::Xbrl21, report, taxonomy),
    }
}

/// How one calculation mode reads facts, adds them up and compares a total.
trait Semantics {
    /// What the facts of one concept and binding say about its value.
    type Known: Copy;
    /// The contributing values of a total, added up so far.
    type Sum;

    /// The calculation arcroles the mode checks.
    const ARCROLES: &'static [&'static str];
    /// Whether two arcs from a total to the same concept break a rule.
    const DUPLICATE_RELATIONSHIPS: bool;
    /// The rule an inconsistent total breaks.
    const INCONSISTENCY: Rule;

    /// The value of a concept in a binding from its facts, which are never empty.
    /// Findings about the facts go to `findings`.
    fn value(&self, facts: &[&Fact], findings: &mut Vec<Finding>) -> Value<Self::Known>;

    /// Whether a total reported by these facts is checked at all.
    fn checks_total(&self, _facts: &[&Fact]) -> bool {
        true
    }

    /// Nothing added yet.
    fn zero(&self) -> Self::Sum;

    /// `sum` plus `item` multiplied by `weight`, or `None` when it cannot be worked
    /// out exactly.
    fn add(&self, sum: Self::Sum, item: Self::Known, weight: Decimal) -> Option<Self::Sum>;

    /// The sum as findings show it when it does not agree with `total`, or `None`
    /// when it agrees.
    fn disagreement(&self, total: Self::Known, sum: &Self::Sum) -> Option<String>;
}

/// What the facts of one concept and binding say about its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Value<K> {
    /// No fact reports it.
    Absent,
    /// Every fact reporting it is nil.
    Nil,
    /// Its facts cannot take part in a calculation.
    Blocked,
    /// It is known as the mode reads it.
    Known(K),
}

fn run<S: Semantics>(semantics: &S, report: &Report, taxonomy: &Taxonomy) -> Vec<Finding> {
    let equivalences = Equivalences::of(report);
    let mut checker = Checker {
        semantics,
        taxonomy,
        facts: Facts::of(report, &equivalences),
        values: HashMap::new(),
        findings: Vec::new(),
    };
    for arcrole in S::ARCROLES {
        let network = taxonomy.network(arcrole);
        for total in totals(&network) {
            if S::DUPLICATE_RELATIONSHIPS {
                checker.duplicate_relationships(&total);
            }
            checker.total(&total);
        }
    }
    checker.findings
}

/// A total and the concepts that add up to it, in one extended link role.
struct Total<'t> {
    link_role: &'t str,
    concept: &'t QName,
    items: Vec<(&'t QName, Decimal)>,
}

/// The totals of a network, in the order their first arc appears. An arc without a
/// weight breaks the schema of calculation arcs and is left out.
fn totals<'t>(network: &[&'t ConceptArc]) -> Vec<Total<'t>> {
    let mut totals: Vec<Total<'t>> = Vec::new();
    let mut indexes: HashMap<(&str, &QName), usize> = HashMap::new();
    for arc in network {
        let Some(weight) = arc.weight else {
            continue;
        };
        let index = *indexes
            .entry((arc.link_role.as_str(), &arc.from))
            .or_insert(totals.len());
        match totals.get_mut(index) {
            Some(total) => total.items.push((&arc.to, weight)),
            None => totals.push(Total {
                link_role: &arc.link_role,
                concept: &arc.from,
                items: vec![(&arc.to, weight)],
            }),
        }
    }
    totals
}

/// The equivalent context and unit a calculation binds facts within.
type Binding<'a> = (&'a ContextKey<'a>, &'a UnitKey<'a>);

/// The numeric facts of a report, by concept and binding.
struct Facts<'a> {
    sets: HashMap<(&'a QName, Binding<'a>), Vec<&'a Fact>>,
    bindings: HashMap<&'a QName, Vec<Binding<'a>>>,
    /// The prefix the report gives each namespace, to name concepts the taxonomy
    /// declares without one.
    prefixes: HashMap<&'a str, &'a str>,
}

impl<'a> Facts<'a> {
    fn of(report: &'a Report, equivalences: &'a Equivalences<'a>) -> Self {
        let mut sets: HashMap<_, Vec<&Fact>> = HashMap::new();
        let mut bindings: HashMap<_, Vec<_>> = HashMap::new();
        let mut prefixes = HashMap::new();
        for fact in &report.facts {
            if let Some(prefix) = fact.concept.prefix() {
                prefixes.entry(fact.concept.namespace()).or_insert(prefix);
            }
            if matches!(fact.value, FactValue::Text(_)) {
                continue;
            }
            let Some((context, Some(unit))) = equivalences.of_fact(fact) else {
                continue;
            };
            let binding = (context, unit);
            let set = sets.entry((&fact.concept, binding)).or_default();
            if set.is_empty() {
                bindings.entry(&fact.concept).or_default().push(binding);
            }
            set.push(fact);
        }
        Self {
            sets,
            bindings,
            prefixes,
        }
    }

    /// The name of `concept` as the report writes it.
    fn name(&self, concept: &QName) -> String {
        match (concept.prefix(), self.prefixes.get(concept.namespace())) {
            (None, Some(prefix)) => format!("{prefix}:{}", concept.local_name()),
            _ => concept.to_string(),
        }
    }

    fn set(&self, concept: &'a QName, binding: Binding<'a>) -> &[&'a Fact] {
        self.sets
            .get(&(concept, binding))
            .map_or(&[], Vec::as_slice)
    }
}

struct Checker<'a, S: Semantics> {
    semantics: &'a S,
    taxonomy: &'a Taxonomy,
    facts: Facts<'a>,
    values: HashMap<(&'a QName, Binding<'a>), Value<S::Known>>,
    findings: Vec<Finding>,
}

impl<'a, S: Semantics> Checker<'a, S> {
    /// One finding for each contributing concept `total` has more than one arc to.
    fn duplicate_relationships(&mut self, total: &Total<'a>) {
        for (index, (item, _)) in total.items.iter().enumerate() {
            let earlier = total.items.iter().take(index);
            if earlier.filter(|(other, _)| other == item).count() == 1 {
                let message = format!(
                    "{} has more than one calculation arc to {} in link role {}",
                    self.facts.name(total.concept),
                    self.facts.name(item),
                    self.role(total.link_role)
                );
                self.findings.push(Finding::new(
                    Rule::DuplicateCalculationRelationships,
                    message,
                    None,
                ));
            }
        }
    }

    /// Checks `total` in every binding where it is reported. Its contributing facts
    /// are read first, so their findings come even when the total itself cannot be
    /// checked.
    fn total(&mut self, total: &Total<'a>) {
        let bindings = self
            .facts
            .bindings
            .get(total.concept)
            .cloned()
            .unwrap_or_default();
        for binding in bindings {
            let Some(sum) = self.sum(total, binding) else {
                continue;
            };
            if !self
                .semantics
                .checks_total(self.facts.set(total.concept, binding))
            {
                continue;
            }
            if let Value::Known(reported) = self.value(total.concept, binding)
                && let Some(computed) = self.semantics.disagreement(reported, &sum.value)
            {
                let finding = self.inconsistency(total, binding, &computed, &sum.missing);
                self.findings.push(finding);
            }
        }
    }

    /// The sum of the contributing facts of `total` in `binding`, or `None` when no
    /// fact contributes, a contributing value is blocked or the sum cannot be worked
    /// out.
    fn sum(&mut self, total: &Total<'a>, binding: Binding<'a>) -> Option<Sum<'a, S::Sum>> {
        let mut value = Some(self.semantics.zero());
        let mut contributes = false;
        let mut blocked = false;
        let mut missing = Vec::new();
        for &(item, weight) in &total.items {
            match self.value(item, binding) {
                Value::Absent => missing.push(item),
                Value::Nil => {}
                Value::Blocked => blocked = true,
                Value::Known(known) => {
                    value = value.and_then(|sum| self.semantics.add(sum, known, weight));
                    contributes = true;
                }
            }
        }
        let value = value.filter(|_| contributes && !blocked)?;
        Some(Sum { value, missing })
    }

    /// The value of `concept` in `binding`, worked out once, so findings about its
    /// facts come once.
    fn value(&mut self, concept: &'a QName, binding: Binding<'a>) -> Value<S::Known> {
        if let Some(value) = self.values.get(&(concept, binding)) {
            return *value;
        }
        let set = self.facts.set(concept, binding);
        let value = if set.is_empty() {
            Value::Absent
        } else {
            self.semantics.value(set, &mut self.findings)
        };
        self.values.insert((concept, binding), value);
        value
    }

    fn inconsistency(
        &self,
        total: &Total<'a>,
        binding: Binding<'a>,
        computed: &str,
        missing: &[&QName],
    ) -> Finding {
        let set = self.facts.set(total.concept, binding);
        let first = set.first();
        let mut reported: Vec<String> = Vec::new();
        for value in set.iter().map(|fact| describe(fact)) {
            if !reported.contains(&value) {
                reported.push(value);
            }
        }
        let missing = if missing.is_empty() {
            String::new()
        } else {
            let missing: Vec<String> = missing
                .iter()
                .map(|concept| self.facts.name(concept))
                .collect();
            format!(" ({} not reported)", missing.join(", "))
        };
        let place = first.map_or_else(String::new, |fact| {
            format!(
                ": context {}, unit {}",
                fact.context_ref,
                fact.unit_ref.as_deref().unwrap_or_default()
            )
        });
        let message = format!(
            "{} is {} but its contributing facts add up to {computed}{missing}{place}, \
             link role {}",
            self.facts.name(total.concept),
            reported.join(" and "),
            self.role(total.link_role)
        );
        let position = first
            .and_then(|fact| fact.inline.as_ref())
            .map(|inline| inline.offset);
        Finding::new(S::INCONSISTENCY, message, position)
    }

    /// The definition of a link role, or its URI when the taxonomy gives none.
    fn role<'r>(&'r self, uri: &'r str) -> &'r str {
        self.taxonomy
            .role_types
            .iter()
            .find(|role| role.uri == uri)
            .and_then(|role| role.definition.as_deref())
            .unwrap_or(uri)
    }
}

/// The contributing facts of a total, added up, and the contributing concepts no
/// fact reports.
struct Sum<'a, T> {
    value: T,
    missing: Vec<&'a QName>,
}

/// Reports and taxonomies the tests of every mode share.
#[cfg(test)]
mod fixtures {
    use std::str::FromStr;

    use jiff::civil;

    use super::*;
    use crate::model::{
        Context, Decimals, DimensionalAttributes, Entity, Period, PeriodDate, Unit,
    };

    pub(super) const ROLE: &str = "urn:ex:role:balance";

    pub(super) fn name(local: &str) -> QName {
        QName::new("urn:ex", local)
    }

    fn context(id: &str, year: i16) -> Context {
        Context {
            id: id.to_owned(),
            entity: Entity {
                scheme: "urn:s".to_owned(),
                identifier: "1".to_owned(),
                segment: vec![],
            },
            period: Period::Instant(PeriodDate::Date(civil::date(year, 12, 31))),
            scenario: vec![],
        }
    }

    /// A fact as `concept=value` or `concept=value@decimals`, in context `c` unless
    /// the concept ends with `/` and the context, all in unit `usd`.
    fn fact(spec: &str) -> Fact {
        let (concept, value) = spec.split_once('=').unwrap();
        let (concept, context) = concept.split_once('/').unwrap_or((concept, "c"));
        let (value, decimals) = match value.split_once('@') {
            Some((value, "INF")) => (value, Some(Decimals::Infinite)),
            Some((value, "")) => (value, None),
            Some((value, places)) => (value, Some(Decimals::Places(places.parse().unwrap()))),
            None => (value, Some(Decimals::Places(0))),
        };
        Fact {
            id: None,
            concept: name(concept).with_prefix("ex"),
            context_ref: context.to_owned(),
            unit_ref: Some("usd".to_owned()),
            value: match value {
                "nil" => FactValue::Nil,
                value => FactValue::Numeric(Decimal::from_str(value).unwrap()),
            },
            decimals,
            language: None,
            inline: None,
        }
    }

    pub(super) fn report(facts: &[&str]) -> Report {
        Report {
            contexts: vec![
                context("c", 2026),
                context("same", 2026),
                context("d", 2025),
            ],
            units: vec![Unit {
                id: "usd".to_owned(),
                numerators: vec![QName::new("http://www.xbrl.org/2003/iso4217", "USD")],
                denominators: vec![],
            }],
            facts: facts.iter().map(|spec| fact(spec)).collect(),
            ..Report::default()
        }
    }

    pub(super) fn arc(arcrole: &str, from: &str, to: &str, weight: Option<i64>) -> ConceptArc {
        ConceptArc {
            link_role: ROLE.to_owned(),
            arcrole: arcrole.to_owned(),
            from: name(from),
            to: name(to),
            order: Decimal::ONE,
            weight: weight.map(Decimal::from),
            priority: 0,
            prohibited: false,
            preferred_label: None,
            dimensional: DimensionalAttributes::default(),
        }
    }

    /// Assets = Cash + Loans - Allowance, in arcs of `arcrole`.
    pub(super) fn taxonomy(arcrole: &str) -> Taxonomy {
        let summation = |to, weight| arc(arcrole, "Assets", to, Some(weight));
        Taxonomy {
            arcs: vec![
                summation("Cash", 1),
                summation("Loans", 1),
                summation("Allowance", -1),
            ],
            ..Taxonomy::default()
        }
    }

    pub(super) fn check_in(
        mode: CalculationMode,
        taxonomy: &Taxonomy,
        facts: &[&str],
    ) -> Vec<Finding> {
        check(&report(facts), taxonomy, mode)
    }

    pub(super) fn rules_in(
        mode: CalculationMode,
        taxonomy: &Taxonomy,
        facts: &[&str],
    ) -> Vec<Rule> {
        check_in(mode, taxonomy, facts)
            .iter()
            .map(|finding| finding.rule)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{fixtures::*, *};
    use crate::model::RoleType;

    const MODES: [(CalculationMode, &str); 2] = [
        (CalculationMode::Calc11, ConceptArc::SUMMATION_ITEM_11),
        (CalculationMode::Xbrl21, ConceptArc::SUMMATION_ITEM),
    ];

    #[test]
    fn totals_that_disagree_are_reported_once_per_binding() {
        for (mode, arcrole) in MODES {
            let found = check_in(
                mode,
                &taxonomy(arcrole),
                &["Assets=13", "Cash=7", "Loans=4", "Assets/d=1", "Cash/d=1"],
            );
            assert_eq!(found.len(), 1, "{mode:?}");
        }
        let found = check_in(
            CalculationMode::Calc11,
            &taxonomy(ConceptArc::SUMMATION_ITEM_11),
            &["Assets=13", "Cash=7", "Loans=4"],
        );
        let finding = found.first().unwrap();
        assert_eq!(finding.rule, Rule::InconsistentCalculation);
        assert_eq!(
            finding.message,
            "ex:Assets is 13 (decimals 0) but its contributing facts add up to 10 to 12 \
             (ex:Allowance not reported): context c, unit usd, link role urn:ex:role:balance"
        );
    }

    #[test]
    fn facts_bind_in_equivalent_contexts() {
        for (mode, arcrole) in MODES {
            let taxonomy = taxonomy(arcrole);
            let rules = |facts: &[&str]| rules_in(mode, &taxonomy, facts).len();
            assert_eq!(rules(&["Assets=13", "Cash/same=7", "Loans/same=4"]), 1);
            assert_eq!(rules(&["Assets=13", "Cash/d=7", "Loans/d=4"]), 0);
        }
    }

    #[test]
    fn a_total_without_contributing_values_is_not_checked() {
        for (mode, arcrole) in MODES {
            let taxonomy = taxonomy(arcrole);
            let rules = |facts: &[&str]| rules_in(mode, &taxonomy, facts).len();
            assert_eq!(rules(&["Assets=13"]), 0);
            assert_eq!(rules(&["Assets=13", "Cash=nil"]), 0);
            assert_eq!(rules(&["Assets=nil", "Cash=7"]), 0);
            assert_eq!(rules(&["Assets=13", "Cash=nil", "Loans=4"]), 1);
        }
    }

    #[test]
    fn arcs_without_weight_and_other_arcroles_are_ignored() {
        let mut taxonomy = taxonomy(ConceptArc::SUMMATION_ITEM);
        taxonomy.arcs = vec![
            arc(ConceptArc::SUMMATION_ITEM, "Assets", "Cash", Some(1)),
            arc(ConceptArc::SUMMATION_ITEM, "Assets", "Loans", None),
            arc(ConceptArc::PARENT_CHILD, "Assets", "Loans", None),
        ];
        for (mode, _) in MODES {
            let found = rules_in(mode, &taxonomy, &["Assets=13", "Cash=7", "Loans=4"]);
            assert_eq!(found.len(), 1, "{mode:?}");
        }
    }

    /// Assets = Cash, with three arcs from Assets to Cash in different orders.
    fn repeated(arcrole: &str) -> Taxonomy {
        let arc = |order: i64| ConceptArc {
            order: Decimal::from(order),
            ..arc(arcrole, "Assets", "Cash", Some(1))
        };
        Taxonomy {
            arcs: vec![arc(1), arc(2), arc(3)],
            role_types: vec![RoleType {
                uri: ROLE.to_owned(),
                definition: Some("100 - Balance sheet".to_owned()),
                used_on: vec![],
            }],
            ..Taxonomy::default()
        }
    }

    #[test]
    fn duplicate_relationships_are_reported_once_per_concept_in_calc11() {
        let taxonomy = repeated(ConceptArc::SUMMATION_ITEM_11);
        // Every arc adds its item, as in Arelle: Cash counts three times.
        let found = check_in(CalculationMode::Calc11, &taxonomy, &["Assets=21", "Cash=7"]);
        let rules: Vec<Rule> = found.iter().map(|finding| finding.rule).collect();
        assert_eq!(rules, [Rule::DuplicateCalculationRelationships]);
        assert_eq!(
            found.first().unwrap().message,
            "ex:Assets has more than one calculation arc to ex:Cash in link role \
             100 - Balance sheet"
        );
        let taxonomy = repeated(ConceptArc::SUMMATION_ITEM);
        assert_eq!(
            rules_in(CalculationMode::Xbrl21, &taxonomy, &["Assets=21", "Cash=7"]),
            []
        );
    }

    #[test]
    fn concepts_without_a_prefix_take_the_one_of_the_report() {
        let report = report(&["Assets=1"]);
        let equivalences = Equivalences::of(&report);
        let facts = Facts::of(&report, &equivalences);
        assert_eq!(facts.name(&name("Cash")), "ex:Cash");
        assert_eq!(facts.name(&QName::new("urn:other", "X")), "{urn:other}X");
    }
}
