use std::collections::{HashMap, HashSet, hash_map::Entry};

use super::{ConceptArc, Context, ContextElement, Dimension, QName, Taxonomy};
use crate::{
    error::Result,
    limits::{Budget, Limit, Limits},
};

impl ConceptArc {
    /// A primary item has a hypercube whose dimensions its facts must meet.
    pub const ALL: &str = "http://xbrl.org/int/dim/arcrole/all";
    /// A primary item has a hypercube whose dimensions its facts must not meet.
    pub const NOT_ALL: &str = "http://xbrl.org/int/dim/arcrole/notAll";
    /// A hypercube has a dimension.
    pub const HYPERCUBE_DIMENSION: &str = "http://xbrl.org/int/dim/arcrole/hypercube-dimension";
    /// A dimension has a domain of members.
    pub const DIMENSION_DOMAIN: &str = "http://xbrl.org/int/dim/arcrole/dimension-domain";
    /// A domain or member has a member below it; a primary item has a primary item
    /// that inherits its hypercubes.
    pub const DOMAIN_MEMBER: &str = "http://xbrl.org/int/dim/arcrole/domain-member";
    /// A dimension takes a member when a context leaves it out.
    pub const DIMENSION_DEFAULT: &str = "http://xbrl.org/int/dim/arcrole/dimension-default";
}

type Key<'t> = (&'t str, &'t QName);

/// The dimensional relationship sets of a taxonomy (XBRL Dimensions 1.0), made by
/// [`Taxonomy::hypercubes`]: which hypercubes each primary item has, in which
/// extended link roles, and which contexts meet them.
///
/// ```
/// use ixtick_core::{Context, ConceptArc, ContextElement, Dimension, Entity, Limits, Period,
///     PeriodDate, QName, Taxonomy};
///
/// let name = |local: &str| QName::new("urn:ex", local);
/// let arc = |arcrole: &str, from: &str, to: &str| {
///     let mut arc = ConceptArc {
///         link_role: "urn:ex:sales".into(),
///         arcrole: arcrole.into(),
///         from: name(from),
///         to: name(to),
///         order: 1.into(),
///         weight: None,
///         priority: 0,
///         prohibited: false,
///         preferred_label: None,
///         dimensional: Default::default(),
///     };
///     arc.dimensional.context_element = Some(ContextElement::Segment);
///     arc
/// };
/// let taxonomy = Taxonomy {
///     arcs: vec![
///         arc(ConceptArc::ALL, "Sales", "Table"),
///         arc(ConceptArc::HYPERCUBE_DIMENSION, "Table", "RegionAxis"),
///         arc(ConceptArc::DIMENSION_DOMAIN, "RegionAxis", "Regions"),
///         arc(ConceptArc::DOMAIN_MEMBER, "Regions", "Europe"),
///     ],
///     ..Taxonomy::default()
/// };
/// let context = |member: &str| Context {
///     id: "c".into(),
///     entity: Entity {
///         scheme: "urn:s".into(),
///         identifier: "1".into(),
///         segment: vec![Dimension::Explicit { dimension: name("RegionAxis"), member: name(member) }],
///     },
///     period: Period::Forever,
///     scenario: vec![],
/// };
/// let hypercubes = taxonomy.hypercubes(&Limits::default())?;
/// assert_eq!(hypercubes.roles(&name("Sales"), &context("Europe")), [("urn:ex:sales", true)]);
/// assert!(!hypercubes.is_valid(&name("Sales"), &context("Asia")));
/// assert!(hypercubes.is_valid(&name("Other"), &context("Asia")));
/// # Ok::<(), ixtick_core::Error>(())
/// ```
#[derive(Debug, Clone)]
pub struct Hypercubes<'t> {
    has_hypercube: HashMap<&'t QName, Vec<&'t ConceptArc>>,
    hypercube_dimensions: HashMap<Key<'t>, Vec<&'t ConceptArc>>,
    members_above: HashMap<&'t QName, Vec<&'t ConceptArc>>,
    defaults: HashMap<&'t QName, &'t QName>,
    typed: HashSet<&'t QName>,
    usable: HashMap<Key<'t>, HashSet<&'t QName>>,
}

impl Taxonomy {
    /// The dimensional relationship sets of the taxonomy, from the arcs in effect.
    ///
    /// # Errors
    ///
    /// Returns [`Error::LimitExceeded`](crate::Error::LimitExceeded) when the domains
    /// of the dimensions need more steps than [`Limits::max_dimensional_steps`] to
    /// walk.
    pub fn hypercubes(&self, limits: &Limits) -> Result<Hypercubes<'_>> {
        self.hypercubes_within(&mut Budget::new(limits, Limit::DimensionalSteps))
    }

    /// The dimensional relationship sets of the taxonomy, walking the domains of
    /// the dimensions within `budget`.
    pub(crate) fn hypercubes_within(&self, budget: &mut Budget<'_>) -> Result<Hypercubes<'_>> {
        let mut has_hypercube: HashMap<&QName, Vec<&ConceptArc>> = HashMap::new();
        for arc in [ConceptArc::ALL, ConceptArc::NOT_ALL]
            .into_iter()
            .flat_map(|arcrole| self.network(arcrole))
        {
            has_hypercube.entry(&arc.from).or_default().push(arc);
        }
        let hypercube_dimensions =
            by_role_and_source(self.network(ConceptArc::HYPERCUBE_DIMENSION));
        let domains = by_role_and_source(self.network(ConceptArc::DIMENSION_DOMAIN));
        let domain_members = self.network(ConceptArc::DOMAIN_MEMBER);
        let mut members_above: HashMap<&QName, Vec<&ConceptArc>> = HashMap::new();
        for arc in &domain_members {
            members_above.entry(&arc.to).or_default().push(arc);
        }
        let members_below = by_role_and_source(domain_members);
        let mut defaults = HashMap::new();
        for arc in self.network(ConceptArc::DIMENSION_DEFAULT) {
            defaults.entry(&arc.from).or_insert(&arc.to);
        }
        let typed = self
            .concepts
            .iter()
            .filter(|concept| concept.typed_domain_ref.is_some())
            .map(|concept| &concept.name)
            .collect();
        let mut usable = HashMap::new();
        for arc in hypercube_dimensions.values().flatten() {
            let key = (next_role(arc), &arc.to);
            if let Entry::Vacant(entry) = usable.entry(key) {
                entry.insert(usable_members(key, &domains, &members_below, budget)?);
            }
        }
        Ok(Hypercubes {
            has_hypercube,
            hypercube_dimensions,
            members_above,
            defaults,
            typed,
            usable,
        })
    }
}

fn by_role_and_source<'t>(arcs: Vec<&'t ConceptArc>) -> HashMap<Key<'t>, Vec<&'t ConceptArc>> {
    let mut map: HashMap<Key<'t>, Vec<&'t ConceptArc>> = HashMap::new();
    for arc in arcs {
        map.entry((&arc.link_role, &arc.from))
            .or_default()
            .push(arc);
    }
    map
}

/// The role of the relationships that follow an arc: its `xbrldt:targetRole`, or
/// its own.
fn next_role(arc: &ConceptArc) -> &str {
    arc.dimensional
        .target_role
        .as_deref()
        .unwrap_or(&arc.link_role)
}

/// The members a dimension can take in the domain of `role`: those its
/// dimension-domain and domain-member relationships reach, but those any arc marks
/// as not usable.
fn usable_members<'t>(
    (role, dimension): Key<'t>,
    domains: &HashMap<Key<'t>, Vec<&'t ConceptArc>>,
    members_below: &HashMap<Key<'t>, Vec<&'t ConceptArc>>,
    budget: &mut Budget<'_>,
) -> Result<HashSet<&'t QName>> {
    let mut usable = HashSet::new();
    let mut unusable = HashSet::new();
    let mut visited = HashSet::new();
    let mut pending: Vec<&ConceptArc> = domains
        .get(&(role, dimension))
        .into_iter()
        .flatten()
        .copied()
        .collect();
    while let Some(arc) = pending.pop() {
        budget.spend(1)?;
        if arc.dimensional.usable.unwrap_or(true) {
            usable.insert(&arc.to);
        } else {
            unusable.insert(&arc.to);
        }
        let next = (next_role(arc), &arc.to);
        if visited.insert(next) {
            pending.extend(members_below.get(&next).into_iter().flatten());
        }
    }
    usable.retain(|member| !unusable.contains(member));
    Ok(usable)
}

impl<'t> Hypercubes<'t> {
    /// Each extended link role where `concept` has hypercubes, directly or inherited
    /// from a primary item above it, with whether `context` meets every hypercube
    /// of the role. Empty when the concept has none.
    #[must_use]
    pub fn roles(&self, concept: &QName, context: &Context) -> Vec<(&'t str, bool)> {
        let segment = values(&context.entity.segment);
        let scenario = values(&context.scenario);
        let none = HashMap::new();
        self.has_hypercube_by_role(concept)
            .into_iter()
            .map(|(role, arcs)| {
                let met = arcs.iter().all(|arc| {
                    let values = match arc.dimensional.context_element {
                        Some(ContextElement::Segment) => &segment,
                        Some(ContextElement::Scenario) => &scenario,
                        None => &none,
                    };
                    let meets = self.meets(arc, role, values);
                    meets == (arc.arcrole == ConceptArc::ALL)
                });
                (role, met)
            })
            .collect()
    }

    /// Whether a fact of `concept` in `context` is dimensionally valid: its concept
    /// has no hypercube, or `context` meets those of one of its roles.
    #[must_use]
    pub fn is_valid(&self, concept: &QName, context: &Context) -> bool {
        let roles = self.roles(concept, context);
        roles.is_empty() || roles.iter().any(|(_, met)| *met)
    }

    /// The member a dimension takes when a context leaves it out.
    #[must_use]
    pub fn default_of(&self, dimension: &QName) -> Option<&'t QName> {
        self.defaults.get(dimension).copied()
    }

    /// The has-hypercube arcs of `concept` and of the primary items it inherits from,
    /// by role in the order found. A primary item inherits through the domain-member
    /// relationships that lead to it in the role of the has-hypercube arc.
    fn has_hypercube_by_role(&self, concept: &QName) -> Vec<(&'t str, Vec<&'t ConceptArc>)> {
        let mut roles: Vec<(&str, Vec<&ConceptArc>)> = Vec::new();
        let mut visited = HashSet::new();
        let mut pending: Vec<(&QName, Option<&str>)> = vec![(concept, None)];
        while let Some((item, role)) = pending.pop() {
            if !visited.insert((item, role)) {
                continue;
            }
            let in_role = |arc: &&&ConceptArc| role.is_none_or(|role| role == arc.link_role);
            for arc in self
                .has_hypercube
                .get(item)
                .into_iter()
                .flatten()
                .filter(in_role)
            {
                match roles.iter_mut().find(|(found, _)| *found == arc.link_role) {
                    Some((_, arcs)) => arcs.push(arc),
                    None => roles.push((&arc.link_role, vec![arc])),
                }
            }
            let inherited = self
                .members_above
                .get(item)
                .into_iter()
                .flatten()
                .filter(|arc| role.is_none_or(|role| role == next_role(arc)))
                .map(|arc| (&arc.from, Some(arc.link_role.as_str())));
            pending.extend(inherited);
        }
        roles
    }

    /// Whether the dimension values of one context element meet the hypercube of a
    /// has-hypercube arc of `role`.
    fn meets(
        &self,
        arc: &ConceptArc,
        role: &str,
        values: &HashMap<&QName, Option<&QName>>,
    ) -> bool {
        let role = arc.dimensional.target_role.as_deref().unwrap_or(role);
        let mut unnamed: HashSet<&QName> = values.keys().copied().collect();
        let mut met = true;
        for dimension_arc in self
            .hypercube_dimensions
            .get(&(role, &arc.to))
            .into_iter()
            .flatten()
        {
            let dimension = &dimension_arc.to;
            let member = if let Some(member) = values.get(dimension) {
                unnamed.remove(dimension);
                *member
            } else if let Some(default) = self.defaults.get(dimension) {
                Some(*default)
            } else {
                met = false;
                continue;
            };
            if !self.typed.contains(dimension) {
                let domain = (next_role(dimension_arc), dimension);
                let usable = self.usable.get(&domain);
                met &= member.is_some_and(|member| usable.is_some_and(|set| set.contains(member)));
            }
        }
        let closed = arc.dimensional.closed == Some(true);
        met && (unnamed.is_empty() || !closed)
    }
}

/// The value of each dimension of a context element: the member of an explicit
/// dimension, none for a typed one. A repeated dimension keeps its first value.
fn values(dimensions: &[Dimension]) -> HashMap<&QName, Option<&QName>> {
    let mut values = HashMap::new();
    for dimension in dimensions {
        let member = match dimension {
            Dimension::Explicit { member, .. } => Some(member),
            Dimension::Typed { .. } => None,
        };
        values.entry(dimension.dimension()).or_insert(member);
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Concept, DimensionalAttributes, Entity, Period};

    const ROLE: &str = "urn:sales";

    fn name(local: &str) -> QName {
        QName::new("urn:ex", local)
    }

    fn arc(arcrole: &str, from: &str, to: &str) -> ConceptArc {
        ConceptArc {
            link_role: ROLE.to_owned(),
            arcrole: arcrole.to_owned(),
            from: name(from),
            to: name(to),
            order: 1.into(),
            weight: None,
            priority: 0,
            prohibited: false,
            preferred_label: None,
            dimensional: DimensionalAttributes::default(),
        }
    }

    fn cube(arcrole: &str, from: &str, to: &str, element: ContextElement) -> ConceptArc {
        let mut arc = arc(arcrole, from, to);
        arc.dimensional.context_element = Some(element);
        arc
    }

    fn in_role(mut arc: ConceptArc, role: &str, target_role: Option<&str>) -> ConceptArc {
        role.clone_into(&mut arc.link_role);
        arc.dimensional.target_role = target_role.map(str::to_owned);
        arc
    }

    /// Sales has a hypercube of the regions Europe and Asia, defaulting to Regions.
    fn regions() -> Vec<ConceptArc> {
        vec![
            cube(ConceptArc::ALL, "Sales", "Table", ContextElement::Segment),
            arc(ConceptArc::HYPERCUBE_DIMENSION, "Table", "RegionAxis"),
            arc(ConceptArc::DIMENSION_DOMAIN, "RegionAxis", "Regions"),
            arc(ConceptArc::DIMENSION_DEFAULT, "RegionAxis", "Regions"),
            arc(ConceptArc::DOMAIN_MEMBER, "Regions", "Europe"),
            arc(ConceptArc::DOMAIN_MEMBER, "Regions", "Asia"),
        ]
    }

    fn taxonomy(arcs: Vec<ConceptArc>) -> Taxonomy {
        Taxonomy {
            arcs,
            ..Taxonomy::default()
        }
    }

    fn context(segment: Vec<Dimension>, scenario: Vec<Dimension>) -> Context {
        Context {
            id: "c".to_owned(),
            entity: Entity {
                scheme: "urn:s".to_owned(),
                identifier: "1".to_owned(),
                segment,
            },
            period: Period::Forever,
            scenario,
        }
    }

    fn explicit(dimension: &str, member: &str) -> Dimension {
        Dimension::Explicit {
            dimension: name(dimension),
            member: name(member),
        }
    }

    fn in_segment(dimension: &str, member: &str) -> Context {
        context(vec![explicit(dimension, member)], vec![])
    }

    #[test]
    fn a_has_hypercube_arc_admits_the_members_of_its_domain_and_the_default() {
        let taxonomy = taxonomy(regions());
        let hypercubes = taxonomy.hypercubes(&Limits::default()).unwrap();
        let valid = |context: &Context| hypercubes.is_valid(&name("Sales"), context);
        assert!(valid(&context(vec![], vec![])));
        assert!(valid(&in_segment("RegionAxis", "Asia")));
        assert!(!valid(&in_segment("RegionAxis", "Mars")));
        // The hypercube is in the segment.
        assert!(valid(&context(
            vec![],
            vec![explicit("RegionAxis", "Mars")]
        )));
        assert!(valid(&in_segment("OtherAxis", "Mars")));
        assert_eq!(
            hypercubes.default_of(&name("RegionAxis")),
            Some(&name("Regions"))
        );
        let roles = hypercubes.roles(&name("Other"), &in_segment("RegionAxis", "Asia"));
        assert_eq!(roles, []);
    }

    #[test]
    fn closed_hypercubes_admit_no_other_dimension() {
        let mut arcs = regions();
        if let Some(all) = arcs.first_mut() {
            all.dimensional.closed = Some(true);
        }
        let taxonomy = taxonomy(arcs);
        let hypercubes = taxonomy.hypercubes(&Limits::default()).unwrap();
        assert!(!hypercubes.is_valid(&name("Sales"), &in_segment("OtherAxis", "Mars")));
        let segment = vec![explicit("RegionAxis", "Asia")];
        let scenario = vec![explicit("OtherAxis", "Mars")];
        assert!(hypercubes.is_valid(&name("Sales"), &context(segment, scenario)));
    }

    #[test]
    fn not_all_hypercubes_exclude_what_they_admit() {
        let excluded = "urn:excluded";
        let mut arcs = regions();
        arcs.extend([
            in_role(
                cube(
                    ConceptArc::NOT_ALL,
                    "Sales",
                    "Excluded",
                    ContextElement::Segment,
                ),
                ROLE,
                Some(excluded),
            ),
            in_role(
                arc(ConceptArc::HYPERCUBE_DIMENSION, "Excluded", "RegionAxis"),
                excluded,
                None,
            ),
            in_role(
                arc(ConceptArc::DIMENSION_DOMAIN, "RegionAxis", "Asia"),
                excluded,
                None,
            ),
        ]);
        let taxonomy = taxonomy(arcs);
        let hypercubes = taxonomy.hypercubes(&Limits::default()).unwrap();
        assert!(!hypercubes.is_valid(&name("Sales"), &in_segment("RegionAxis", "Asia")));
        assert!(hypercubes.is_valid(&name("Sales"), &in_segment("RegionAxis", "Europe")));
    }

    #[test]
    fn target_roles_lead_to_the_relationships_of_other_roles() {
        let arcs = vec![
            in_role(
                cube(ConceptArc::ALL, "Sales", "Table", ContextElement::Scenario),
                ROLE,
                Some("urn:cube"),
            ),
            in_role(
                arc(ConceptArc::HYPERCUBE_DIMENSION, "Table", "RegionAxis"),
                "urn:cube",
                Some("urn:domain"),
            ),
            in_role(
                arc(ConceptArc::DIMENSION_DOMAIN, "RegionAxis", "Regions"),
                "urn:domain",
                None,
            ),
            in_role(
                arc(ConceptArc::DOMAIN_MEMBER, "Regions", "Europe"),
                "urn:domain",
                None,
            ),
            in_role(
                arc(ConceptArc::DOMAIN_MEMBER, "Regions", "Asia"),
                ROLE,
                None,
            ),
        ];
        let taxonomy = taxonomy(arcs);
        let hypercubes = taxonomy.hypercubes(&Limits::default()).unwrap();
        let scenario = |member| context(vec![], vec![explicit("RegionAxis", member)]);
        assert_eq!(
            hypercubes.roles(&name("Sales"), &scenario("Europe")),
            [(ROLE, true)]
        );
        assert!(!hypercubes.is_valid(&name("Sales"), &scenario("Asia")));
        // No default: the dimension must be given.
        assert!(!hypercubes.is_valid(&name("Sales"), &context(vec![], vec![])));
    }

    #[test]
    fn primary_items_inherit_hypercubes_in_the_role_of_their_arc() {
        let mut arcs = regions();
        arcs.extend([
            arc(ConceptArc::DOMAIN_MEMBER, "Sales", "Goods"),
            in_role(
                arc(ConceptArc::DOMAIN_MEMBER, "Sales", "Services"),
                "urn:other",
                None,
            ),
            arc(ConceptArc::DOMAIN_MEMBER, "Goods", "Sales"),
        ]);
        let taxonomy = taxonomy(arcs);
        let hypercubes = taxonomy.hypercubes(&Limits::default()).unwrap();
        assert!(!hypercubes.is_valid(&name("Goods"), &in_segment("RegionAxis", "Mars")));
        assert!(hypercubes.is_valid(&name("Services"), &in_segment("RegionAxis", "Mars")));
    }

    #[test]
    fn typed_dimensions_take_any_value_but_have_no_default() {
        let arcs = vec![
            cube(ConceptArc::ALL, "Sales", "Table", ContextElement::Segment),
            arc(ConceptArc::HYPERCUBE_DIMENSION, "Table", "ProductAxis"),
            arc(ConceptArc::DOMAIN_MEMBER, "Mars", "Mars"),
        ];
        let product = Concept {
            name: name("ProductAxis"),
            id: None,
            data_type: None,
            substitution_group: None,
            period_type: None,
            balance: None,
            is_abstract: true,
            nillable: false,
            typed_domain_ref: Some("#ProductId".to_owned()),
            typed_domain: None,
        };
        let taxonomy = Taxonomy {
            concepts: vec![product],
            ..taxonomy(arcs)
        };
        let hypercubes = taxonomy.hypercubes(&Limits::default()).unwrap();
        let typed = Dimension::Typed {
            dimension: name("ProductAxis"),
            value: "A-1".to_owned(),
        };
        assert!(hypercubes.is_valid(&name("Sales"), &context(vec![typed], vec![])));
        assert!(!hypercubes.is_valid(&name("Sales"), &context(vec![], vec![])));
    }

    #[test]
    fn a_hypercube_without_context_element_takes_the_defaults() {
        let mut arcs = regions();
        if let Some(all) = arcs.first_mut() {
            all.dimensional.context_element = None;
        }
        // A cycle among members ends.
        arcs.push(arc(ConceptArc::DOMAIN_MEMBER, "Europe", "Regions"));
        let taxonomy = taxonomy(arcs);
        let hypercubes = taxonomy.hypercubes(&Limits::default()).unwrap();
        assert!(hypercubes.is_valid(&name("Sales"), &in_segment("RegionAxis", "Mars")));
    }

    #[test]
    fn a_member_any_arc_marks_unusable_is_not_usable() {
        let mut arcs = regions();
        let mut unusable = arc(ConceptArc::DOMAIN_MEMBER, "Asia", "Mars");
        unusable.dimensional.usable = Some(false);
        arcs.extend([unusable, arc(ConceptArc::DOMAIN_MEMBER, "Europe", "Mars")]);
        let taxonomy = taxonomy(arcs);
        let hypercubes = taxonomy.hypercubes(&Limits::default()).unwrap();
        assert!(!hypercubes.is_valid(&name("Sales"), &in_segment("RegionAxis", "Mars")));
    }
}
