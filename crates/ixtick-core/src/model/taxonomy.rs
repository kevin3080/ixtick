use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use rust_decimal::Decimal;

use super::{Finding, QName, TypeDefinition};

/// The taxonomy of a report: the concepts its schemas declare and the relationships
/// and labels its linkbases hold, as far as the documents supplied allow.
///
/// Schemas the supplied documents do not include, such as the standard taxonomies a
/// filing imports from the web, are listed in [`Taxonomy::missing`]; they are never
/// downloaded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Taxonomy {
    /// Every document read, schemas and linkbases, in the order they were found.
    pub documents: Vec<String>,
    /// Documents the taxonomy refers to that were not supplied, in the order they
    /// were found.
    pub missing: Vec<String>,
    /// The namespace each missing document is known to declare, from the `xs:import`
    /// that refers to it, by URL. A missing document no import names, such as one a
    /// schema reference points to, is not here, nor are the base schemas of XBRL
    /// International, which declare no concept a fact can report. Empty when the
    /// taxonomy was loaded with [`TaxonomyLoader::complete`](crate::dts::TaxonomyLoader::complete).
    pub missing_namespaces: BTreeMap<String, String>,
    /// Concepts declared by the schemas read.
    pub concepts: Vec<Concept>,
    /// Extended link roles the schemas define (`link:roleType`).
    pub role_types: Vec<RoleType>,
    /// Arcroles the schemas define (`link:arcroleType`).
    pub arcrole_types: Vec<RoleType>,
    /// Arcs between concepts, such as calculation, presentation and definition arcs,
    /// in document order. Prohibited and overridden arcs are kept as written.
    pub arcs: Vec<ConceptArc>,
    /// Labels of concepts, in document order.
    pub labels: Vec<Label>,
    /// Named data types the schemas define, to tell what a concept's type derives
    /// from with [`Taxonomy::derivations`].
    pub types: Vec<TypeDefinition>,
    /// Rules the taxonomy documents break, and limits of what could be resolved.
    pub findings: Vec<Finding>,
}

impl Taxonomy {
    /// The concept with the given name.
    #[must_use]
    pub fn concept(&self, name: &QName) -> Option<&Concept> {
        self.concepts.iter().find(|concept| concept.name == *name)
    }

    /// The labels of a concept, in document order.
    pub fn labels_of<'t>(&'t self, concept: &'t QName) -> impl Iterator<Item = &'t Label> {
        self.labels
            .iter()
            .filter(move |label| label.concept == *concept)
    }

    /// The arcs of `arcrole` that are in effect, as XBRL 2.1 §3.5.3.9.7 resolves
    /// prohibition and overriding: of the arcs equivalent to each other, the one with
    /// the highest priority wins, a prohibiting arc wins a tie, and a winning
    /// prohibiting arc removes the relationship. Arcs come in the order their
    /// relationship first appears.
    ///
    /// ```
    /// use ixtick_core::{ConceptArc, QName, Taxonomy};
    ///
    /// let arc = |priority, prohibited| {
    ///     let mut arc = ConceptArc::new(
    ///         "http://example.com/role/balance",
    ///         ConceptArc::SUMMATION_ITEM,
    ///         QName::new("urn:ex", "Assets"),
    ///         QName::new("urn:ex", "Cash"),
    ///     );
    ///     (arc.weight, arc.priority, arc.prohibited) = (Some(1.into()), priority, prohibited);
    ///     arc
    /// };
    /// let mut taxonomy = Taxonomy::default();
    /// taxonomy.arcs = vec![arc(0, false), arc(1, true)];
    /// assert!(taxonomy.network(ConceptArc::SUMMATION_ITEM).is_empty());
    /// ```
    #[must_use]
    pub fn network(&self, arcrole: &str) -> Vec<&ConceptArc> {
        let mut winners: Vec<&ConceptArc> = Vec::new();
        let mut indexes: HashMap<Equivalence<'_>, usize> = HashMap::new();
        for arc in self.arcs.iter().filter(|arc| arc.arcrole == arcrole) {
            let index = *indexes.entry(Equivalence::of(arc)).or_insert(winners.len());
            match winners.get_mut(index) {
                Some(winner) => *winner = arc.winner_over(winner),
                None => winners.push(arc),
            }
        }
        winners.retain(|arc| !arc.prohibited);
        winners
    }
}

/// What makes two arcs of the same arcrole equivalent: every attribute but `use` and
/// `priority` (XBRL 2.1 §3.5.3.9.7.4).
#[derive(PartialEq, Eq, Hash)]
struct Equivalence<'t> {
    link_role: &'t str,
    from: &'t QName,
    to: &'t QName,
    order: Decimal,
    weight: Option<Decimal>,
    preferred_label: Option<&'t str>,
    dimensional: &'t DimensionalAttributes,
}

impl<'t> Equivalence<'t> {
    fn of(arc: &'t ConceptArc) -> Self {
        Self {
            link_role: &arc.link_role,
            from: &arc.from,
            to: &arc.to,
            order: arc.order.normalize(),
            weight: arc.weight.map(|weight| weight.normalize()),
            preferred_label: arc.preferred_label.as_deref(),
            dimensional: &arc.dimensional,
        }
    }
}

/// A concept: an element declared in a taxonomy schema.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Concept {
    /// The concept name, in the schema's target namespace.
    pub name: QName,
    /// The `id` that locators use to point to the concept.
    pub id: Option<String>,
    /// The data type (`type`), such as `xbrli:monetaryItemType`.
    pub data_type: Option<QName>,
    /// The substitution group, such as `xbrli:item` or `xbrldt:dimensionItem`.
    pub substitution_group: Option<QName>,
    /// The period type (`xbrli:periodType`).
    pub period_type: Option<PeriodType>,
    /// The balance (`xbrli:balance`) of a monetary concept.
    pub balance: Option<Balance>,
    /// Whether the concept is abstract, so that no fact can report it.
    pub is_abstract: bool,
    /// Whether a fact of the concept may be nil.
    pub nillable: bool,
    /// For a typed dimension, the element its values take (`xbrldt:typedDomainRef`),
    /// as written.
    pub typed_domain_ref: Option<String>,
    /// The element `typed_domain_ref` points to, when a schema read declares it.
    pub typed_domain: Option<QName>,
}

/// Whether the facts of a concept are measured at an instant or over a duration.
///
/// XBRL 2.1 defines only the `instant` and `duration` period types, so the enum is
/// exhaustive and a `match` on it needs no wildcard arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PeriodType {
    /// At a point in time, such as a balance.
    Instant,
    /// Over a period, such as a revenue.
    Duration,
}

/// The side of the accounting equation a monetary concept increases.
///
/// XBRL 2.1 defines only the `debit` and `credit` balances, so the enum is exhaustive
/// and a `match` on it needs no wildcard arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Balance {
    /// Debit, such as assets and expenses.
    Debit,
    /// Credit, such as liabilities and revenues.
    Credit,
}

/// A role or arcrole a taxonomy defines.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct RoleType {
    /// The role URI.
    pub uri: String,
    /// The human-readable definition, when the schema gives one.
    pub definition: Option<String>,
    /// The elements the role may be used on.
    pub used_on: Vec<QName>,
}

/// An arc between two concepts in an extended link.
///
/// ```
/// use ixtick_core::ConceptArc;
///
/// assert_eq!(ConceptArc::SUMMATION_ITEM, "http://www.xbrl.org/2003/arcrole/summation-item");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct ConceptArc {
    /// The role of the extended link holding the arc.
    pub link_role: Arc<str>,
    /// What the arc means, such as [`ConceptArc::SUMMATION_ITEM`].
    pub arcrole: String,
    /// The concept the arc starts from.
    pub from: QName,
    /// The concept the arc leads to.
    pub to: QName,
    /// The order among arcs from the same concept; 1 when the arc gives none.
    pub order: Decimal,
    /// The weight of a calculation arc.
    pub weight: Option<Decimal>,
    /// The priority of the arc over equivalent arcs; 0 when the arc gives none.
    pub priority: i32,
    /// Whether the arc prohibits equivalent arcs (`use="prohibited"`).
    pub prohibited: bool,
    /// The label role a presentation arc asks for (`preferredLabel`).
    pub preferred_label: Option<String>,
    /// The attributes XBRL Dimensions gives definition arcs.
    pub dimensional: DimensionalAttributes,
}

/// The attributes of XBRL Dimensions 1.0 on a definition arc; all absent on other
/// arcs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct DimensionalAttributes {
    /// The extended link role where the relationships that follow this one are
    /// (`xbrldt:targetRole`); the arc's own role when absent.
    pub target_role: Option<String>,
    /// Whether a hypercube admits no dimension it does not name (`xbrldt:closed`).
    pub closed: Option<bool>,
    /// Where a hypercube's dimensions are in a context (`xbrldt:contextElement`).
    pub context_element: Option<ContextElement>,
    /// Whether a member can be a dimension's value (`xbrldt:usable`); true when
    /// absent.
    pub usable: Option<bool>,
}

/// The part of a context that holds dimensions.
///
/// An XBRL 2.1 context holds dimensions only in its segment or its scenario, so the
/// enum is exhaustive and a `match` on it needs no wildcard arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ContextElement {
    /// The entity's segment.
    Segment,
    /// The scenario.
    Scenario,
}

impl ConceptArc {
    /// The calculation arcrole of XBRL 2.1.
    pub const SUMMATION_ITEM: &str = "http://www.xbrl.org/2003/arcrole/summation-item";
    /// The calculation arcrole of Calculation 1.1.
    pub const SUMMATION_ITEM_11: &str = "https://xbrl.org/2023/arcrole/summation-item";
    /// The presentation arcrole.
    pub const PARENT_CHILD: &str = "http://www.xbrl.org/2003/arcrole/parent-child";

    /// An arc of `arcrole` from `from` to `to` in the extended link role `link_role`,
    /// with the defaults of an arc that gives no other attribute: order 1, priority 0,
    /// no weight, not prohibiting, no preferred label and no dimensional attributes.
    ///
    /// ```
    /// use ixtick_core::{ConceptArc, QName};
    ///
    /// let mut arc = ConceptArc::new(
    ///     "urn:ex:balance",
    ///     ConceptArc::SUMMATION_ITEM,
    ///     QName::new("urn:ex", "Assets"),
    ///     QName::new("urn:ex", "Cash"),
    /// );
    /// arc.weight = Some(1.into());
    /// assert_eq!(arc.order, 1.into());
    /// ```
    #[must_use]
    pub fn new(
        link_role: impl Into<Arc<str>>,
        arcrole: impl Into<String>,
        from: QName,
        to: QName,
    ) -> Self {
        Self {
            link_role: link_role.into(),
            arcrole: arcrole.into(),
            from,
            to,
            order: Decimal::ONE,
            weight: None,
            priority: 0,
            prohibited: false,
            preferred_label: None,
            dimensional: DimensionalAttributes::default(),
        }
    }

    /// This arc or the equivalent `earlier` one, whichever is in effect.
    fn winner_over<'t>(&'t self, earlier: &'t Self) -> &'t Self {
        let wins = self.priority > earlier.priority
            || (self.priority == earlier.priority && !earlier.prohibited);
        if wins { self } else { earlier }
    }
}

/// A label of a concept.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Label {
    /// The concept labelled.
    pub concept: QName,
    /// The label role, such as [`Label::STANDARD_ROLE`].
    pub role: String,
    /// The language of the label (`xml:lang`).
    pub language: Option<Arc<str>>,
    /// The label text.
    pub text: String,
}

impl Label {
    /// The role of a standard label, and of a label that declares no role.
    pub const STANDARD_ROLE: &str = "http://www.xbrl.org/2003/role/label";
    /// The role of a short label, such as the one a statement shows on a line.
    pub const TERSE_ROLE: &str = "http://www.xbrl.org/2003/role/terseLabel";
    /// The role of a long, unambiguous label.
    pub const VERBOSE_ROLE: &str = "http://www.xbrl.org/2003/role/verboseLabel";
    /// The role of the label of a line that is a total.
    pub const TOTAL_ROLE: &str = "http://www.xbrl.org/2003/role/totalLabel";
    /// The role of the definition of a concept.
    pub const DOCUMENTATION_ROLE: &str = "http://www.xbrl.org/2003/role/documentation";

    /// The label `text` of `concept` in `role`, in no declared language.
    ///
    /// ```
    /// use ixtick_core::{Label, QName};
    ///
    /// let mut label = Label::new(QName::new("urn:ex", "Assets"), Label::STANDARD_ROLE, "Assets");
    /// label.language = Some("en".into());
    /// assert_eq!(label.text, "Assets");
    /// ```
    #[must_use]
    pub fn new(concept: QName, role: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            concept,
            role: role.into(),
            language: None,
            text: text.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_arcs_take_the_defaults_of_an_arc_without_attributes() {
        let (from, to) = (QName::new("urn:ex", "A"), QName::new("urn:ex", "B"));
        let arc = ConceptArc::new(
            "urn:role",
            ConceptArc::PARENT_CHILD,
            from.clone(),
            to.clone(),
        );
        assert_eq!(
            (&*arc.link_role, arc.arcrole.as_str()),
            ("urn:role", ConceptArc::PARENT_CHILD)
        );
        assert_eq!((arc.from, arc.to), (from, to));
        assert_eq!(
            (arc.order, arc.weight, arc.priority),
            (Decimal::ONE, None, 0)
        );
        assert!(!arc.prohibited);
        assert_eq!(arc.preferred_label, None);
        assert_eq!(arc.dimensional, DimensionalAttributes::default());
    }

    #[test]
    fn new_labels_have_no_language() {
        let concept = QName::new("urn:ex", "A");
        let label = Label::new(concept.clone(), Label::TERSE_ROLE, "A");
        assert_eq!(label.concept, concept);
        assert_eq!(
            (label.role.as_str(), label.text.as_str()),
            (Label::TERSE_ROLE, "A")
        );
        assert_eq!(label.language, None);
    }

    const ROLE: &str = "http://example.com/role/balance";

    fn arc(to: &str, order: &str, priority: i32, prohibited: bool) -> ConceptArc {
        ConceptArc {
            link_role: ROLE.into(),
            arcrole: ConceptArc::SUMMATION_ITEM.to_owned(),
            from: QName::new("urn:ex", "Assets"),
            to: QName::new("urn:ex", to),
            order: order.parse().unwrap(),
            weight: Some(Decimal::ONE),
            priority,
            prohibited,
            preferred_label: None,
            dimensional: DimensionalAttributes::default(),
        }
    }

    fn network(arcs: Vec<ConceptArc>) -> Vec<(String, i32)> {
        let taxonomy = Taxonomy {
            arcs,
            ..Taxonomy::default()
        };
        taxonomy
            .network(ConceptArc::SUMMATION_ITEM)
            .iter()
            .map(|arc| (arc.to.local_name().to_owned(), arc.priority))
            .collect()
    }

    #[test]
    fn the_highest_priority_wins_among_equivalent_arcs() {
        let arcs = vec![arc("Cash", "1", 2, false), arc("Cash", "1.0", 1, true)];
        assert_eq!(network(arcs), [("Cash".to_owned(), 2)]);
        let arcs = vec![arc("Cash", "1", 0, false), arc("Cash", "1", 1, false)];
        assert_eq!(network(arcs), [("Cash".to_owned(), 1)]);
    }

    #[test]
    fn a_prohibiting_arc_wins_a_tie_and_removes_the_relationship() {
        let arcs = vec![arc("Cash", "1", 1, false), arc("Cash", "1", 1, true)];
        assert_eq!(network(arcs), []);
        let arcs = vec![arc("Cash", "1", 1, true), arc("Cash", "1", 1, false)];
        assert_eq!(network(arcs), []);
    }

    #[test]
    fn arcs_that_differ_in_an_attribute_are_not_equivalent() {
        let arcs = vec![
            arc("Cash", "1", 0, false),
            arc("Cash", "2", 1, true),
            arc("Receivables", "1", 1, true),
        ];
        assert_eq!(network(arcs), [("Cash".to_owned(), 0)]);
    }

    #[test]
    fn other_arcroles_are_left_out() {
        let mut presentation = arc("Cash", "1", 0, false);
        presentation.arcrole = ConceptArc::PARENT_CHILD.to_owned();
        assert_eq!(network(vec![presentation]), []);
    }
}
