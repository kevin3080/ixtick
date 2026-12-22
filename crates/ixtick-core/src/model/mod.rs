//! The universal XBRL model.
//!
//! These types describe an XBRL report independently of its input format and of the
//! regulator that received it. Format-specific details, such as how an Inline XBRL
//! fact was displayed, are kept in optional metadata like [`InlineSource`].

mod context;
mod decimals;
mod fact;
mod finding;
mod footnote;
mod hypercubes;
mod labeler;
mod qname;
mod report;
mod taxonomy;
mod types;
mod unit;

pub use context::{Context, Dimension, Entity, Period, PeriodDate};
pub use decimals::Decimals;
pub use fact::{Fact, FactValue, InlineSource};
pub use finding::{Finding, Rule, Severity};
pub use footnote::{Footnote, Relationship};
pub use hypercubes::Hypercubes;
pub(crate) use hypercubes::{ByRole, valid_in_roles};
pub use labeler::Labeler;
pub use qname::QName;
pub use report::{Report, Warning};
pub use taxonomy::{
    Balance, Concept, ConceptArc, ContextElement, DimensionalAttributes, Label, PeriodType,
    RoleType, Taxonomy,
};
pub use types::{Derivation, Derivations, TypeDefinition};
pub use unit::Unit;
