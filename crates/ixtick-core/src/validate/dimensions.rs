//! Rules of XBRL Dimensions 1.0 over a report: the dimension values of each context
//! against the dimensions and members the taxonomy declares, and each fact against
//! the hypercubes of its concept. A name in a namespace no loaded schema declares
//! is not checked, nor a fact whose concept is not declared.

use std::collections::{HashMap, HashSet};

use crate::model::{
    Concept, Context, Dimension, Fact, Finding, Hypercubes, QName, Report, Rule, Taxonomy,
};

const XBRLDT: &str = "http://xbrl.org/2005/xbrldt";

/// The findings of the contexts and facts of `report` against the dimensions of
/// `taxonomy`.
pub(super) fn check(report: &Report, taxonomy: &Taxonomy, hypercubes: &Hypercubes) -> Vec<Finding> {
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
    let mut validity: HashMap<(&QName, &str), bool> = HashMap::new();
    for fact in &report.facts {
        let Some(context) = contexts.get(fact.context_ref.as_str()) else {
            continue;
        };
        if !declarations.concepts.contains_key(&fact.concept) {
            continue;
        }
        let valid = *validity
            .entry((&fact.concept, &context.id))
            .or_insert_with(|| hypercubes.is_valid(&fact.concept, context));
        if !valid {
            findings.push(invalid(fact));
        }
    }
    findings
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

/// The concepts a taxonomy declares, by name, the namespaces they are in, and the
/// dimensions among them.
struct Declarations<'t> {
    concepts: HashMap<&'t QName, &'t Concept>,
    namespaces: HashSet<&'t str>,
    dimensions: HashSet<&'t QName>,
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
            dimensions: dimensions(&concepts),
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
                self.dimensions.contains(dimension) && concept.typed_domain_ref.is_some() == typed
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

/// The concepts in the substitution group of `xbrldt:dimensionItem`, directly or
/// through the groups of the concepts they substitute for.
fn dimensions<'t>(concepts: &HashMap<&'t QName, &'t Concept>) -> HashSet<&'t QName> {
    let mut known: HashMap<&QName, bool> = HashMap::new();
    for name in concepts.keys() {
        let mut chain = Vec::new();
        let mut seen = HashSet::new();
        let mut current = *name;
        let found = loop {
            if let Some(found) = known.get(current) {
                break *found;
            }
            if current.namespace() == XBRLDT && current.local_name() == "dimensionItem" {
                break true;
            }
            // A concept met twice on the way is a loop, which leads to no group.
            if !seen.insert(current) {
                break false;
            }
            chain.push(current);
            match concepts
                .get(current)
                .and_then(|concept| concept.substitution_group.as_ref())
            {
                Some(group) => current = group,
                None => break false,
            }
        };
        known.extend(chain.into_iter().map(|name| (name, found)));
    }
    known
        .into_iter()
        .filter(|(name, found)| *found && concepts.contains_key(name))
        .map(|(name, _)| name)
        .collect()
}
