//! Rules of XBRL Dimensions 1.0 over a taxonomy, whatever the facts: the declarations
//! of hypercubes and dimensions, the concepts at each end of the dimensional arcs,
//! default members, and the cycles of dimensional relationship sets. An arc with a
//! concept the taxonomy does not declare is not checked.
//!
//! Cycles are searched with one visit per concept and role, not along every path, so
//! the time grows with the size of the taxonomy and not with its number of paths.

use std::collections::{HashMap, HashSet, hash_map::Entry};

use super::groups::{Kind, Kinds};
use crate::{
    error::Result,
    limits::Budget,
    model::{Concept, ConceptArc, Finding, QName, Rule, Taxonomy},
};

const ARCROLES: [&str; 6] = [
    ConceptArc::ALL,
    ConceptArc::NOT_ALL,
    ConceptArc::HYPERCUBE_DIMENSION,
    ConceptArc::DIMENSION_DOMAIN,
    ConceptArc::DIMENSION_DEFAULT,
    ConceptArc::DOMAIN_MEMBER,
];

/// The findings of the dimensional declarations and relationships of `taxonomy`.
///
/// The walks over the relationship sets spend `budget`.
pub(super) fn check(taxonomy: &Taxonomy, budget: &mut Budget<'_>) -> Result<Vec<Finding>> {
    let concepts: HashMap<&QName, &Concept> = taxonomy
        .concepts
        .iter()
        .map(|concept| (&concept.name, concept))
        .collect();
    let kinds = Kinds::of(&concepts);
    let mut findings: Vec<Finding> = taxonomy
        .concepts
        .iter()
        .flat_map(|concept| declaration(concept, &kinds, &concepts))
        .collect();
    let mut networks = HashMap::new();
    for arcrole in ARCROLES {
        let network = taxonomy.network(arcrole);
        let network: Vec<&ConceptArc> = network
            .into_iter()
            .filter(|arc| concepts.contains_key(&arc.from) && concepts.contains_key(&arc.to))
            .collect();
        findings.extend(network.iter().flat_map(|arc| ends(arc, &kinds, &concepts)));
        networks.insert(arcrole, network);
    }
    let mut network = |arcrole| networks.remove(arcrole).unwrap_or_default();
    findings.extend(defaults(&network(ConceptArc::DIMENSION_DEFAULT)));
    let mut has_hypercube = network(ConceptArc::ALL);
    has_hypercube.extend(network(ConceptArc::NOT_ALL));
    let drs = Drs {
        hypercube_dimensions: by_role_and_source(network(ConceptArc::HYPERCUBE_DIMENSION)),
        domains: by_role_and_source(network(ConceptArc::DIMENSION_DOMAIN)),
        members: by_role_and_source(network(ConceptArc::DOMAIN_MEMBER)),
    };
    findings.extend(drs.findings(&has_hypercube, budget)?);
    Ok(findings)
}

fn finding(rule: Rule, message: String) -> Finding {
    Finding::new(rule, message, None)
}

/// The findings of the declaration of a hypercube, a dimension, or a concept with an
/// `xbrldt:typedDomainRef`.
fn declaration(
    concept: &Concept,
    kinds: &Kinds,
    concepts: &HashMap<&QName, &Concept>,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    let name = &concept.name;
    let kind = kinds.of_concept(name);
    match kind {
        Some(Kind::Hypercube) if !concept.is_abstract => findings.push(finding(
            Rule::HypercubeElementIsNotAbstract,
            format!("hypercube {name} is not abstract"),
        )),
        Some(Kind::Dimension) if !concept.is_abstract => findings.push(finding(
            Rule::DimensionElementIsNotAbstract,
            format!("dimension {name} is not abstract"),
        )),
        _ => {}
    }
    let Some(reference) = concept.typed_domain_ref.as_deref() else {
        return findings;
    };
    let has_fragment = reference
        .split_once('#')
        .is_some_and(|(_, fragment)| !fragment.is_empty());
    let broken = match (kind, &concept.typed_domain) {
        (Some(Kind::Dimension), None) if !has_fragment => {
            Some((Rule::TypedDimensionURI, "has no fragment"))
        }
        (Some(Kind::Dimension), None) => Some((
            Rule::OutOfDTSSchema,
            "points to no element of the schemas read",
        )),
        (Some(Kind::Dimension), Some(element)) => concepts
            .get(element)
            .filter(|element| element.is_abstract)
            .map(|_| (Rule::TypedDimension, "points to an abstract element")),
        _ => Some((
            Rule::TypedDomainRef,
            "is on a concept that is not a dimension",
        )),
    };
    if let Some((rule, what)) = broken {
        let message = format!("the typedDomainRef {reference} of {name} {what}");
        findings.push(finding(rule, message));
    }
    findings
}

/// The findings of the concepts at the ends of a dimensional arc, and of the context
/// element of an `all` or `notAll` arc.
fn ends(arc: &ConceptArc, kinds: &Kinds, concepts: &HashMap<&QName, &Concept>) -> Vec<Finding> {
    let (Some(from), Some(to)) = (kinds.of_concept(&arc.from), kinds.of_concept(&arc.to)) else {
        return Vec::new();
    };
    let explicit = from == Kind::Dimension
        && concepts
            .get(&arc.from)
            .is_some_and(|concept| concept.typed_domain_ref.is_none());
    let item = to == Kind::Item;
    let (source, source_valid, target, target_valid, source_kind, target_kind) =
        match arc.arcrole.as_str() {
            ConceptArc::ALL | ConceptArc::NOT_ALL => (
                Rule::HasHypercubeSource,
                from == Kind::Item,
                Rule::HasHypercubeTarget,
                to == Kind::Hypercube,
                "a primary item",
                "a hypercube",
            ),
            ConceptArc::HYPERCUBE_DIMENSION => (
                Rule::HypercubeDimensionSource,
                from == Kind::Hypercube,
                Rule::HypercubeDimensionTarget,
                to == Kind::Dimension,
                "a hypercube",
                "a dimension",
            ),
            ConceptArc::DIMENSION_DOMAIN => (
                Rule::DimensionDomainSource,
                explicit,
                Rule::DimensionDomainTarget,
                item,
                "an explicit dimension",
                "a domain member",
            ),
            ConceptArc::DIMENSION_DEFAULT => (
                Rule::DimensionDefaultSource,
                explicit,
                Rule::DimensionDefaultTarget,
                item,
                "an explicit dimension",
                "a domain member",
            ),
            _ => (
                Rule::DomainMemberSource,
                from == Kind::Item,
                Rule::DomainMemberTarget,
                item,
                "a domain member",
                "a domain member",
            ),
        };
    let arc_name = format!(
        "the {} arc from {} to {} in {}",
        arcrole_name(&arc.arcrole),
        arc.from,
        arc.to,
        arc.link_role
    );
    let mut findings = Vec::new();
    if !source_valid {
        findings.push(finding(
            source,
            format!("{arc_name} does not start from {source_kind}"),
        ));
    }
    if !target_valid {
        findings.push(finding(
            target,
            format!("{arc_name} does not lead to {target_kind}"),
        ));
    }
    let has_hypercube = matches!(arc.arcrole.as_str(), ConceptArc::ALL | ConceptArc::NOT_ALL);
    if has_hypercube && arc.dimensional.context_element.is_none() {
        findings.push(finding(
            Rule::HasHypercubeMissingContextElementAttribute,
            format!("{arc_name} has no valid contextElement"),
        ));
    }
    findings
}

fn arcrole_name(arcrole: &str) -> &str {
    arcrole.rsplit('/').next().unwrap_or(arcrole)
}

/// The findings of dimensions with more than one default member.
fn defaults(arcs: &[&ConceptArc]) -> Vec<Finding> {
    let mut first: HashMap<&QName, &QName> = HashMap::new();
    let mut findings = Vec::new();
    for arc in arcs {
        match first.entry(&arc.from) {
            Entry::Vacant(entry) => {
                entry.insert(&arc.to);
            }
            Entry::Occupied(entry) if *entry.get() != &arc.to => {
                let message = format!(
                    "dimension {} has the default members {} and {}",
                    arc.from,
                    entry.get(),
                    arc.to
                );
                findings.push(finding(Rule::TooManyDefaultMembers, message));
            }
            Entry::Occupied(_) => {}
        }
    }
    findings
}

type Network<'t> = HashMap<(&'t str, &'t QName), Vec<&'t ConceptArc>>;

fn by_role_and_source(arcs: Vec<&ConceptArc>) -> Network<'_> {
    let mut network: Network<'_> = HashMap::new();
    for arc in arcs {
        network
            .entry((arc.link_role.as_str(), &arc.from))
            .or_default()
            .push(arc);
    }
    network
}

/// The role the relationships an arc leads to are in: its `xbrldt:targetRole`, or
/// its own role.
fn next_role(arc: &ConceptArc) -> &str {
    arc.dimensional
        .target_role
        .as_deref()
        .unwrap_or(&arc.link_role)
}

fn is_usable(arc: &ConceptArc) -> bool {
    arc.dimensional.usable != Some(false)
}

/// The dimensional relationships of a taxonomy, by role and source concept.
struct Drs<'t> {
    hypercube_dimensions: Network<'t>,
    domains: Network<'t>,
    members: Network<'t>,
}

/// A role and a concept: where a walk over domain-member relationships stands, and
/// the arcs that leave it.
type Step<'t> = (&'t str, &'t QName);

/// An `all` or `notAll` arc and one domain of its hypercube: the role and the
/// dimension of the dimension-domain arcs.
type Pair<'t> = (&'t ConceptArc, Step<'t>);

impl<'t> Drs<'t> {
    fn arcs<'n>(network: &'n Network<'t>, (role, from): Step<'t>) -> &'n [&'t ConceptArc] {
        network.get(&(role, from)).map_or(&[], Vec::as_slice)
    }

    /// The findings of cycles and polymorphism in the relationship sets that start
    /// from each of `has_hypercube`.
    ///
    /// Each domain is walked once, however many primary items lead to it, and its
    /// usable members are kept only while the arcs of that domain are checked, so
    /// neither time nor memory grows with primary items times domain size.
    fn findings(
        &self,
        has_hypercube: &[&'t ConceptArc],
        budget: &mut Budget<'_>,
    ) -> Result<Vec<Finding>> {
        let dimension_arcs = has_hypercube.iter().flat_map(|arc| {
            Self::arcs(&self.hypercube_dimensions, (next_role(arc), &arc.to))
                .iter()
                .map(move |dimension_arc| (*arc, (next_role(dimension_arc), &dimension_arc.to)))
        });
        let mut pairs: Vec<Pair<'t>> = Vec::new();
        let mut checked = HashSet::new();
        for (arc, domain) in dimension_arcs {
            budget.spend(1)?;
            if checked.insert((&arc.from, arc.link_role.as_str(), &arc.to, domain)) {
                pairs.push((arc, domain));
            }
        }
        // Each pair's group and its place in the group, so the findings keep the
        // order of the pairs while each domain is checked at once.
        let mut groups: Vec<(Step<'t>, Vec<Pair<'t>>)> = Vec::new();
        let mut group_of: HashMap<Step<'t>, usize> = HashMap::new();
        let mut places = Vec::with_capacity(pairs.len());
        for pair in &pairs {
            let (_, domain) = *pair;
            let group = *group_of.entry(domain).or_insert_with(|| {
                groups.push((domain, Vec::new()));
                groups.len().saturating_sub(1)
            });
            if let Some((_, members)) = groups.get_mut(group) {
                places.push((group, members.len()));
                members.push(*pair);
            }
        }
        let mut outcomes = Vec::with_capacity(groups.len());
        for (domain, of_domain) in groups {
            outcomes.push(self.domain(domain, &of_domain, budget)?);
        }
        let mut findings = Vec::new();
        for ((arc, (_, dimension)), (group, place)) in pairs.into_iter().zip(places) {
            let (cycle, polymorphism) = outcomes
                .get(group)
                .and_then(|outcomes| outcomes.get(place))
                .copied()
                .unwrap_or_default();
            if cycle {
                let message = format!(
                    "the domain of dimension {dimension} of hypercube {} in {} has a directed cycle",
                    arc.to, arc.link_role
                );
                findings.push(finding(Rule::DRSDirectedCycle, message));
            }
            if polymorphism {
                let message = format!(
                    "a primary item of {} in {} is also a member of dimension {dimension}",
                    arc.from, arc.link_role
                );
                findings.push(finding(Rule::PrimaryItemPolymorphism, message));
            }
        }
        Ok(findings)
    }

    /// For each of `pairs`, all with the same domain: whether the domain has a
    /// directed cycle back to the hypercube, and whether it has a primary item of
    /// the arc as a usable member.
    fn domain(
        &self,
        domain: Step<'t>,
        pairs: &[Pair<'t>],
        budget: &mut Budget<'_>,
    ) -> Result<Vec<(bool, bool)>> {
        let start = Self::arcs(&self.domains, domain);
        let usable = self.usable_members(start, budget)?;
        let primaries: Vec<Step<'t>> = pairs
            .iter()
            .map(|(arc, _)| (arc.link_role.as_str(), &arc.from))
            .collect();
        let polymorphic = self.reaching(&primaries, &usable, budget)?;
        let mut cycles: HashMap<&QName, bool> = HashMap::new();
        let mut outcomes = Vec::with_capacity(pairs.len());
        for ((arc, (_, dimension)), primary) in pairs.iter().zip(primaries) {
            let cycle = match cycles.entry(&arc.to) {
                Entry::Occupied(entry) => *entry.get(),
                Entry::Vacant(entry) => {
                    *entry.insert(self.has_cycle(&arc.to, dimension, start, budget)?)
                }
            };
            let (_, item) = primary;
            outcomes.push((
                cycle,
                usable.contains(item) || polymorphic.contains(&primary),
            ));
        }
        Ok(outcomes)
    }

    /// Whether the domain-member relationships from `start`, in any role they lead
    /// to, come back through a usable arc to the hypercube, the dimension or a
    /// member on the way.
    fn has_cycle(
        &self,
        hypercube: &'t QName,
        dimension: &'t QName,
        start: &[&'t ConceptArc],
        budget: &mut Budget<'_>,
    ) -> Result<bool> {
        let roles = self.roles_reached(start, budget)?;
        let mut on_path: HashSet<&QName> = HashSet::from([hypercube, dimension]);
        let mut finished: HashSet<&QName> = HashSet::new();
        let mut stack: Vec<(&QName, Vec<&ConceptArc>)> = vec![(dimension, start.to_vec())];
        while let Some((concept, arcs)) = stack.last_mut() {
            let concept = *concept;
            match arcs.pop() {
                None => {
                    stack.pop();
                    on_path.remove(concept);
                    finished.insert(concept);
                }
                Some(arc) if on_path.contains(&arc.to) && is_usable(arc) => return Ok(true),
                Some(arc) if on_path.contains(&arc.to) || finished.contains(&arc.to) => {}
                Some(arc) => {
                    budget.spend(roles.len().saturating_add(1))?;
                    on_path.insert(&arc.to);
                    let edges = roles
                        .iter()
                        .flat_map(|role| Self::arcs(&self.members, (role, &arc.to)))
                        .copied()
                        .collect();
                    stack.push((&arc.to, edges));
                }
            }
        }
        Ok(false)
    }

    /// The roles of the relationships from `start`, those their target roles lead to
    /// included.
    fn roles_reached(
        &self,
        start: &[&'t ConceptArc],
        budget: &mut Budget<'_>,
    ) -> Result<HashSet<&'t str>> {
        let mut roles: HashSet<&str> = start.iter().map(|arc| arc.link_role.as_str()).collect();
        let mut seen = HashSet::new();
        let mut stack = start.to_vec();
        while let Some(arc) = stack.pop() {
            budget.spend(1)?;
            let next = (next_role(arc), &arc.to);
            roles.insert(next.0);
            if seen.insert(next) {
                stack.extend(Self::arcs(&self.members, next));
            }
        }
        Ok(roles)
    }

    /// The members the usable arcs of the domain from `start` lead to.
    fn usable_members(
        &self,
        start: &[&'t ConceptArc],
        budget: &mut Budget<'_>,
    ) -> Result<HashSet<&'t QName>> {
        let mut usable = HashSet::new();
        let mut seen = HashSet::new();
        let mut stack = start.to_vec();
        while let Some(arc) = stack.pop() {
            budget.spend(1)?;
            if is_usable(arc) {
                usable.insert(&arc.to);
            }
            let next = (next_role(arc), &arc.to);
            if seen.insert(next) {
                stack.extend(Self::arcs(&self.members, next));
            }
        }
        Ok(usable)
    }

    /// Of `starts`, those from which the domain-member relationships, in the roles
    /// they lead to, reach a usable arc to one of `members`.
    ///
    /// The relationships are walked forward once from every start together, noting
    /// where each step came from, and then backward from the steps with such an arc,
    /// so starts that share relationships share the work.
    fn reaching(
        &self,
        starts: &[Step<'t>],
        members: &HashSet<&'t QName>,
        budget: &mut Budget<'_>,
    ) -> Result<HashSet<Step<'t>>> {
        let mut seen: HashSet<Step<'t>> = starts.iter().copied().collect();
        let mut pending: Vec<(Step<'t>, &'t ConceptArc)> = seen
            .iter()
            .flat_map(|step| {
                Self::arcs(&self.members, *step)
                    .iter()
                    .map(|arc| (*step, *arc))
            })
            .collect();
        let mut came_from: HashMap<Step<'t>, Vec<Step<'t>>> = HashMap::new();
        let mut found = Vec::new();
        while let Some((step, arc)) = pending.pop() {
            budget.spend(1)?;
            if is_usable(arc) && members.contains(&arc.to) {
                found.push(step);
            }
            let next = (next_role(arc), &arc.to);
            came_from.entry(next).or_default().push(step);
            if seen.insert(next) {
                let arcs = Self::arcs(&self.members, next);
                pending.extend(arcs.iter().map(|arc| (next, *arc)));
            }
        }
        let mut reaching = HashSet::new();
        while let Some(step) = found.pop() {
            if reaching.insert(step) {
                budget.spend(1)?;
                found.extend(came_from.get(&step).into_iter().flatten());
            }
        }
        Ok(reaching)
    }
}
