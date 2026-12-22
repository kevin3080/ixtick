//! Rules of XBRL Dimensions 1.0 over a report: the dimension values of each context
//! against the dimensions and members the taxonomy declares, and each fact against
//! the hypercubes of its concept. A name in a namespace no loaded schema declares
//! is not checked, nor a fact whose concept is not declared.

use std::collections::{HashMap, HashSet, hash_map::Entry};

use super::groups::{Kind, Kinds};
use crate::{
    error,
    limits::Budget,
    model::{
        ByRole, Concept, Context, Dimension, Fact, Finding, Hypercubes, QName, Report, Rule,
        Taxonomy, valid_in_roles,
    },
};

/// The findings of the contexts and facts of `report` against the dimensions of
/// `taxonomy`, within `budget`.
///
/// The roles where a concept has hypercubes are worked out once for the concept and
/// then checked against each context its facts are in.
pub(super) fn check<'t>(
    report: &'t Report,
    taxonomy: &'t Taxonomy,
    hypercubes: &Hypercubes<'t>,
    budget: &mut Budget<'_>,
) -> error::Result<Vec<Finding>> {
    let declarations = Declarations::of(taxonomy);
    let mut findings = Vec::new();
    for context in &report.contexts {
        findings.extend(repeated(context));
        for value in context.entity.segment.iter().chain(&context.scenario) {
            findings.extend(declarations.value(context, value, hypercubes));
        }
    }
    let contexts: HashMap<&str, &Context> = report
        .contexts
        .iter()
        .map(|context| (context.id.as_str(), context))
        .collect();
    let mut by_concept: HashMap<&QName, ByRole<'t>> = HashMap::new();
    let mut validity: HashMap<(&QName, &str), bool> = HashMap::new();
    for fact in &report.facts {
        let Some(context) = contexts.get(fact.context_ref.as_str()) else {
            continue;
        };
        if !declarations.concepts.contains_key(&fact.concept) {
            continue;
        }
        let valid = match validity.entry((&fact.concept, &context.id)) {
            Entry::Occupied(entry) => *entry.get(),
            Entry::Vacant(entry) => {
                let by_role = match by_concept.entry(&fact.concept) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => {
                        entry.insert(hypercubes.by_role_within(&fact.concept, budget)?)
                    }
                };
                let roles = hypercubes.met_within(by_role, context, budget)?;
                *entry.insert(valid_in_roles(&roles))
            }
        };
        if !valid {
            findings.push(invalid(fact));
        }
    }
    Ok(findings)
}

fn invalid(fact: &Fact) -> Finding {
    let message = format!(
        "{} in context {} meets the hypercubes of none of the roles where its concept has them",
        fact.concept, fact.context_ref
    );
    let position = fact.inline.as_ref().map(|inline| inline.offset);
    Finding::new(Rule::PrimaryItemDimensionallyInvalid, message, position)
}

/// Each dimension a context gives more than one value: twice in its segment or its
/// scenario, or in both.
fn repeated(context: &Context) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut report = |dimension: &QName| {
        let message = format!(
            "context {} gives dimension {dimension} more than one value",
            context.id
        );
        findings.push(Finding::new(
            Rule::RepeatedDimensionInInstance,
            message,
            None,
        ));
    };
    let mut segment = HashSet::new();
    for value in &context.entity.segment {
        if !segment.insert(value.dimension()) {
            report(value.dimension());
        }
    }
    let mut scenario = HashSet::new();
    for value in &context.scenario {
        let dimension = value.dimension();
        if !scenario.insert(dimension) || segment.contains(dimension) {
            report(dimension);
        }
    }
    findings
}

/// The concepts a taxonomy declares, by name, the namespaces they are in, and what
/// each is.
struct Declarations<'t> {
    concepts: HashMap<&'t QName, &'t Concept>,
    namespaces: HashSet<&'t str>,
    kinds: Kinds<'t>,
}

impl<'t> Declarations<'t> {
    fn of(taxonomy: &'t Taxonomy) -> Self {
        let concepts: HashMap<&QName, &Concept> = taxonomy
            .concepts
            .iter()
            .map(|concept| (&concept.name, concept))
            .collect();
        Self {
            namespaces: taxonomy
                .concepts
                .iter()
                .map(|concept| concept.name.namespace())
                .collect(),
            kinds: Kinds::of(&concepts),
            concepts,
        }
    }

    /// The concept named `name`, or `None` with whether a loaded schema should
    /// declare it.
    fn find(&self, name: &QName) -> Result<&'t Concept, bool> {
        self.concepts
            .get(name)
            .copied()
            .ok_or_else(|| self.namespaces.contains(name.namespace()))
    }

    /// The findings of one dimension value of a context.
    fn value(&self, context: &Context, value: &Dimension, hypercubes: &Hypercubes) -> Vec<Finding> {
        let mut findings = Vec::new();
        let dimension = value.dimension();
        let (typed, rule, kind) = match value {
            Dimension::Explicit { .. } => (
                false,
                Rule::ExplicitMemberNotExplicitDimension,
                "an explicit",
            ),
            Dimension::Typed { .. } => (true, Rule::TypedMemberNotTypedDimension, "a typed"),
        };
        let appropriate = match self.find(dimension) {
            Ok(concept) => {
                self.kinds.of_concept(dimension) == Some(Kind::Dimension)
                    && concept.typed_domain_ref.is_some() == typed
            }
            Err(declarable) => !declarable,
        };
        if !appropriate {
            let message = format!(
                "context {} gives {dimension} {kind} member, but it is not {kind} dimension",
                context.id
            );
            findings.push(Finding::new(rule, message, None));
        }
        if let Dimension::Explicit { member, .. } = value {
            let message = match self.find(member) {
                Err(true) => format!("{member} is not declared"),
                Ok(_) if hypercubes.default_of(dimension) == Some(member) => {
                    format!("{member} is the default member, which contexts leave out")
                }
                _ => return findings,
            };
            let rule = if self.concepts.contains_key(member) {
                Rule::DefaultValueUsedInInstance
            } else {
                Rule::ExplicitMemberUndefinedQName
            };
            let message = format!("context {} gives {dimension} member {message}", context.id);
            findings.push(Finding::new(rule, message, None));
        }
        findings
    }
}
