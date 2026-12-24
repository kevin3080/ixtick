use std::sync::Arc;

use rust_decimal::Decimal;

/// A footnote: text attached to facts through a [`Relationship`] (`ix:footnote` in
/// Inline XBRL, `link:footnote` in an XBRL instance).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Footnote {
    /// The footnote identifier, which relationships refer to.
    pub id: String,
    /// The footnote role; [`Footnote::DEFAULT_ROLE`] unless the report gives another.
    pub role: String,
    /// The language of the footnote (`xml:lang`), when one is in scope.
    pub language: Option<Arc<str>>,
    /// The footnote title, when the report gives one.
    pub title: Option<String>,
    /// The content as XHTML, continuations included, as an escaped text fact holds
    /// it.
    pub content: String,
}

impl Footnote {
    /// The role of a footnote that declares none.
    pub const DEFAULT_ROLE: &str = "http://www.xbrl.org/2003/role/footnote";
}

/// A relationship from facts to footnotes or to other facts (`ix:relationship`, or
/// an arc of a `link:footnoteLink`).
///
/// ```
/// use ixtick_core::Relationship;
///
/// assert_eq!(
///     Relationship::FACT_FOOTNOTE,
///     "http://www.xbrl.org/2003/arcrole/fact-footnote"
/// );
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Relationship {
    /// What the relationship means, such as [`Relationship::FACT_FOOTNOTE`].
    pub arcrole: String,
    /// The extended link role that groups relationships;
    /// [`Relationship::DEFAULT_LINK_ROLE`] unless the report gives another.
    pub link_role: String,
    /// Identifiers of the facts the relationship starts from.
    pub from: Vec<String>,
    /// Identifiers of the footnotes, or of the facts, it leads to; never both.
    pub to: Vec<String>,
    /// The order among relationships from the same fact, when the report gives one.
    pub order: Option<Decimal>,
}

impl Relationship {
    /// The arcrole linking facts to footnotes, and the default of `ix:relationship`.
    pub const FACT_FOOTNOTE: &str = "http://www.xbrl.org/2003/arcrole/fact-footnote";
    /// The link role of a relationship that declares none.
    pub const DEFAULT_LINK_ROLE: &str = "http://www.xbrl.org/2003/role/link";
}
