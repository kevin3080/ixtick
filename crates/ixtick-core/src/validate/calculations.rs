//! Calculation checks, as Calculation 1.1 defines them in its round-to-nearest mode:
//! a reported total agrees with its contributing facts when the interval its
//! `decimals` give it meets the sum of their intervals, each multiplied by the weight
//! of its arc. The arcs of XBRL 2.1 and those of Calculation 1.1 are both checked
//! this way.

use std::collections::HashMap;

use rust_decimal::Decimal;

use super::{
    describe,
    equality::{ContextKey, Equivalences, UnitKey},
    interval::{Agreement, Interval, agreement, has_excess_digits},
};
use crate::model::{ConceptArc, Fact, FactValue, Finding, QName, Report, Rule, Taxonomy};

/// The findings of the calculation networks of `taxonomy` over the facts of `report`.
pub(super) fn check(report: &Report, taxonomy: &Taxonomy) -> Vec<Finding> {
    let equivalences = Equivalences::of(report);
    let mut checker = Checker {
        taxonomy,
        facts: Facts::of(report, &equivalences),
        values: HashMap::new(),
        findings: Vec::new(),
    };
    for arcrole in [ConceptArc::SUMMATION_ITEM, ConceptArc::SUMMATION_ITEM_11] {
        let network = taxonomy.network(arcrole);
        for total in totals(&network) {
            checker.duplicate_relationships(&total);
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

/// What the facts of one concept and binding say about its value.
#[derive(Clone, Copy)]
enum Value {
    /// No fact reports it.
    Absent,
    /// Every fact reporting it is nil.
    Nil,
    /// Its facts cannot take part in a calculation: their accuracy is unknown, they
    /// disagree, or they have excess digits.
    Blocked,
    /// It lies in this interval.
    Known(Interval),
}

struct Checker<'a> {
    taxonomy: &'a Taxonomy,
    facts: Facts<'a>,
    values: HashMap<(&'a QName, Binding<'a>), Value>,
    findings: Vec<Finding>,
}

impl<'a> Checker<'a> {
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

    /// Checks `total` in every binding where it is reported.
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
            if let Value::Known(reported) = self.value(total.concept, binding)
                && reported.intersection(sum.interval).is_none()
            {
                let finding = self.inconsistency(total, binding, &sum);
                self.findings.push(finding);
            }
        }
    }

    /// The sum of the contributing facts of `total` in `binding`, or `None` when no
    /// fact contributes or a contributing value is blocked.
    fn sum(&mut self, total: &Total<'a>, binding: Binding<'a>) -> Option<Sum<'a>> {
        let mut sum = Sum {
            interval: Interval::ZERO,
            contributes: false,
            blocked: false,
            missing: Vec::new(),
        };
        for &(item, weight) in &total.items {
            match self.value(item, binding) {
                Value::Absent => sum.missing.push(item),
                Value::Nil => {}
                Value::Blocked => sum.blocked = true,
                Value::Known(value) => {
                    sum.interval = sum.interval.plus(value.times(weight));
                    sum.contributes = true;
                }
            }
        }
        (sum.contributes && !sum.blocked).then_some(sum)
    }

    /// The value of `concept` in `binding`, worked out once: facts with excess
    /// digits are reported the first time.
    fn value(&mut self, concept: &'a QName, binding: Binding<'a>) -> Value {
        if let Some(value) = self.values.get(&(concept, binding)) {
            return *value;
        }
        let set = self.facts.set(concept, binding);
        let excess: Vec<&Fact> = set
            .iter()
            .copied()
            .filter(|fact| excess_digits(fact))
            .collect();
        let value = if set.is_empty() {
            Value::Absent
        } else if !excess.is_empty() {
            self.findings
                .extend(excess.iter().map(|fact| excess_finding(fact)));
            Value::Blocked
        } else {
            match agreement(set) {
                Agreement::Nil => Value::Nil,
                Agreement::Unknown | Agreement::Disagree => Value::Blocked,
                Agreement::Interval(interval) => Value::Known(interval),
            }
        };
        self.values.insert((concept, binding), value);
        value
    }

    fn inconsistency(&self, total: &Total<'a>, binding: Binding<'a>, sum: &Sum<'a>) -> Finding {
        let set = self.facts.set(total.concept, binding);
        let first = set.first();
        let mut reported: Vec<String> = Vec::new();
        for value in set.iter().map(|fact| describe(fact)) {
            if !reported.contains(&value) {
                reported.push(value);
            }
        }
        let missing = if sum.missing.is_empty() {
            String::new()
        } else {
            let missing: Vec<String> = sum
                .missing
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
            "{} is {} but its contributing facts add up to {}{missing}{place}, link role {}",
            self.facts.name(total.concept),
            reported.join(" and "),
            sum.interval,
            self.role(total.link_role)
        );
        let position = first
            .and_then(|fact| fact.inline.as_ref())
            .map(|inline| inline.offset);
        Finding::new(Rule::InconsistentCalculation, message, position)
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

/// The contributing facts of a total, added up.
struct Sum<'a> {
    interval: Interval,
    contributes: bool,
    blocked: bool,
    missing: Vec<&'a QName>,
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
    use std::str::FromStr;

    use jiff::civil;

    use super::*;
    use crate::model::{Context, Decimals, Entity, Period, PeriodDate, RoleType, Unit};

    const ROLE: &str = "urn:ex:role:balance";

    fn name(local: &str) -> QName {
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

    fn report(facts: &[&str]) -> Report {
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

    fn arc(arcrole: &str, from: &str, to: &str, weight: Option<i64>) -> ConceptArc {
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
        }
    }

    /// Assets = Cash + Loans - Allowance, in Calculation 1.1 arcs.
    fn taxonomy() -> Taxonomy {
        let summation = |to, weight| arc(ConceptArc::SUMMATION_ITEM_11, "Assets", to, Some(weight));
        Taxonomy {
            arcs: vec![
                summation("Cash", 1),
                summation("Loans", 1),
                summation("Allowance", -1),
            ],
            ..Taxonomy::default()
        }
    }

    fn rules(facts: &[&str]) -> Vec<Rule> {
        check(&report(facts), &taxonomy())
            .iter()
            .map(|finding| finding.rule)
            .collect()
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
    fn totals_that_disagree_are_reported_once_per_binding() {
        let found = check(
            &report(&["Assets=13", "Cash=7", "Loans=4", "Assets/d=1", "Cash/d=1"]),
            &taxonomy(),
        );
        assert_eq!(found.len(), 1);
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
        assert_eq!(
            rules(&["Assets=13", "Cash/same=7", "Loans/same=4"]),
            [Rule::InconsistentCalculation]
        );
        assert_eq!(rules(&["Assets=13", "Cash/d=7", "Loans/d=4"]), []);
    }

    #[test]
    fn a_total_without_contributing_values_is_not_checked() {
        assert_eq!(rules(&["Assets=13"]), []);
        assert_eq!(rules(&["Assets=13", "Cash=nil"]), []);
        assert_eq!(rules(&["Assets=nil", "Cash=7"]), []);
        assert_eq!(
            rules(&["Assets=13", "Cash=nil", "Loans=4"]),
            [Rule::InconsistentCalculation]
        );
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
        let found = check(&report(&["Assets=13.25@1", "Cash=7"]), &taxonomy());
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
    fn both_arcroles_are_checked_and_other_arcs_ignored() {
        let mut taxonomy = taxonomy();
        taxonomy.arcs = vec![
            arc(ConceptArc::SUMMATION_ITEM, "Assets", "Cash", Some(1)),
            arc(ConceptArc::SUMMATION_ITEM, "Assets", "Loans", None),
            arc(ConceptArc::PARENT_CHILD, "Assets", "Loans", None),
        ];
        let found = check(&report(&["Assets=13", "Cash=7", "Loans=4"]), &taxonomy);
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn duplicate_relationships_are_reported_once_per_concept() {
        let mut taxonomy = taxonomy();
        taxonomy.role_types.push(RoleType {
            uri: ROLE.to_owned(),
            definition: Some("100 - Balance sheet".to_owned()),
            used_on: vec![],
        });
        let mut repeated = arc(ConceptArc::SUMMATION_ITEM_11, "Assets", "Cash", Some(1));
        for order in [2, 3] {
            repeated.order = Decimal::from(order);
            taxonomy.arcs.push(repeated.clone());
        }
        // Every arc adds its item, as in Arelle: Cash counts three times.
        let found = check(&report(&["Assets=21", "Cash=7"]), &taxonomy);
        let rules: Vec<Rule> = found.iter().map(|finding| finding.rule).collect();
        assert_eq!(rules, [Rule::DuplicateCalculationRelationships]);
        assert_eq!(
            found.first().unwrap().message,
            "ex:Assets has more than one calculation arc to ex:Cash in link role \
             100 - Balance sheet"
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
