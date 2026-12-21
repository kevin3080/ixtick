use rust_decimal::Decimal;

use super::{Finding, QName};

/// The taxonomy of a report: the concepts its schemas declare and the relationships
/// and labels its linkbases hold, as far as the documents supplied allow.
///
/// Schemas the supplied documents do not include, such as the standard taxonomies a
/// filing imports from the web, are listed in [`Taxonomy::missing`]; they are never
/// downloaded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Taxonomy {
    /// Every document read, schemas and linkbases, in the order they were found.
    pub documents: Vec<String>,
    /// Documents the taxonomy refers to that were not supplied, in the order they
    /// were found.
    pub missing: Vec<String>,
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
}

/// A concept: an element declared in a taxonomy schema.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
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
}

/// Whether the facts of a concept are measured at an instant or over a duration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PeriodType {
    /// At a point in time, such as a balance.
    Instant,
    /// Over a period, such as a revenue.
    Duration,
}

/// The side of the accounting equation a monetary concept increases.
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
pub struct ConceptArc {
    /// The role of the extended link holding the arc.
    pub link_role: String,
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
}

impl ConceptArc {
    /// The calculation arcrole of XBRL 2.1.
    pub const SUMMATION_ITEM: &str = "http://www.xbrl.org/2003/arcrole/summation-item";
    /// The calculation arcrole of Calculation 1.1.
    pub const SUMMATION_ITEM_11: &str = "https://xbrl.org/2023/arcrole/summation-item";
    /// The presentation arcrole.
    pub const PARENT_CHILD: &str = "http://www.xbrl.org/2003/arcrole/parent-child";
}

/// A label of a concept.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Label {
    /// The concept labelled.
    pub concept: QName,
    /// The label role, such as [`Label::STANDARD_ROLE`].
    pub role: String,
    /// The language of the label (`xml:lang`).
    pub language: Option<String>,
    /// The label text.
    pub text: String,
}

impl Label {
    /// The role of a standard label, and of a label that declares no role.
    pub const STANDARD_ROLE: &str = "http://www.xbrl.org/2003/role/label";
}
