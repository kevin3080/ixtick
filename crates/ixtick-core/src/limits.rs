//! Bounds that protect against hostile or oversized input.

use std::fmt;

use crate::error::{Error, Result};

/// Upper bounds applied while reading a report.
///
/// Reports come from third parties and are treated as untrusted. Every bound has a
/// default large enough for real filings: the largest SEC 10-K filings are around
/// 15 MB with fewer than 10,000 facts.
///
/// ```
/// use ixtick_core::{Limit, Limits};
///
/// let limits = Limits::default().with_max_facts(100).with_max_depth(64);
/// assert!(limits.check(Limit::Facts, 100).is_ok());
/// assert!(limits.check(Limit::Facts, 101).is_err());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// Maximum size of the input document, in bytes.
    pub max_document_bytes: usize,
    /// Maximum element nesting depth.
    pub max_depth: usize,
    /// Maximum number of facts.
    pub max_facts: usize,
    /// Maximum number of contexts.
    pub max_contexts: usize,
    /// Maximum number of units.
    pub max_units: usize,
    /// Maximum length of a single attribute value, in bytes.
    pub max_attribute_bytes: usize,
    /// Maximum length of the text of a single fact, in bytes.
    pub max_text_bytes: usize,
    /// Maximum number of bytes of the text of facts, continuations and footnotes inside
    /// others, as text and as XHTML. Each element holds the text of those inside it, so
    /// the same text counts once per level it is nested at. All the text of a large
    /// report, nested or not, takes about 30 MB.
    pub max_nested_text_bytes: usize,
    /// Maximum number of namespace declarations (`xmlns`) in scope at once. Resolving
    /// a prefix scans them, so the bound caps the work per element name; filings
    /// declare up to a few hundred, one per taxonomy they use.
    pub max_namespace_bindings: usize,
    /// Maximum number of documents in a taxonomy (schemas and linkbases). The
    /// standard US GAAP taxonomy with its linkbases holds a few hundred.
    pub max_taxonomy_documents: usize,
    /// Maximum number of bytes of all the documents read to load one taxonomy, as
    /// its source hands them out (decompressed, for a package). The whole US GAAP
    /// package holds about 110 MB.
    pub max_taxonomy_bytes: usize,
    /// Maximum number of bytes of what the arcs of a taxonomy multiply. One arc
    /// relates every node of a name to every node of another, and one label may be
    /// that of many concepts, so a small linkbase can ask for far more memory than its
    /// size. The arcs of real taxonomies relate a few nodes each, and those of the
    /// largest SEC 10-K filings multiply about 2 MB.
    pub max_multiplied_bytes: usize,
    /// Maximum number of concepts declared by the schemas of a taxonomy.
    pub max_concepts: usize,
    /// Maximum number of relationships and labels read from the linkbases of a
    /// taxonomy.
    pub max_relationships: usize,
    /// Maximum number of files and folders in a taxonomy package. The US GAAP
    /// package holds about 600.
    pub max_package_entries: usize,
    /// Maximum number of steps of the walks over the dimensional relationship sets
    /// of a taxonomy while validating a report against it, including the checks of
    /// each fact against the hypercubes of its concept. Some taxonomies and reports
    /// need work that grows faster than their size, such as hypercubes with many
    /// dimensions over the same large domain; this bound stops them. The largest SEC
    /// 10-K filings take about 100,000, and the whole US GAAP taxonomy about 100,000
    /// without a report.
    pub max_dimensional_steps: usize,
    /// Maximum number of steps of the calculation checks of one validation: each
    /// total checked in a context and unit, and each concept looked up to add it up.
    /// Some reports need work that grows faster than their size, such as many totals
    /// reported where many concepts of other totals are; this bound stops them. The
    /// largest SEC 10-K filings take about 10,000 in either calculation mode.
    pub max_calculation_steps: usize,
    /// Maximum number of documents in an Inline XBRL document set: the documents
    /// one report is spread over.
    pub max_set_documents: usize,
    /// Maximum number of bytes of all the documents of an Inline XBRL document set,
    /// counting each by the larger of its bytes and its decoded text.
    pub max_document_set_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_document_bytes: 128 * 1024 * 1024,
            max_depth: 512,
            max_facts: 1_000_000,
            max_contexts: 100_000,
            max_units: 10_000,
            max_attribute_bytes: 64 * 1024,
            max_text_bytes: 64 * 1024 * 1024,
            max_nested_text_bytes: 256 * 1024 * 1024,
            max_namespace_bindings: 512,
            max_taxonomy_documents: 4_096,
            max_taxonomy_bytes: 1024 * 1024 * 1024,
            max_multiplied_bytes: 32 * 1024 * 1024,
            max_concepts: 1_000_000,
            max_relationships: 4_000_000,
            max_package_entries: 100_000,
            max_dimensional_steps: 2_000_000,
            max_calculation_steps: 2_000_000,
            max_set_documents: 256,
            max_document_set_bytes: 512 * 1024 * 1024,
        }
    }
}

/// Defines, for each field, a setter that returns the limits with that field changed,
/// so that callers outside the crate, which cannot name every field of a
/// non-exhaustive struct, can still change one from the defaults.
macro_rules! setters {
    ($($setter:ident => $field:ident,)*) => {
        impl Limits {
            $(
                #[doc = concat!(
                    "Returns these limits with [`", stringify!($field), "`](Self::",
                    stringify!($field), ") set to `max`."
                )]
                #[must_use]
                pub const fn $setter(mut self, max: usize) -> Self {
                    self.$field = max;
                    self
                }
            )*
        }
    };
}

setters! {
    with_max_document_bytes => max_document_bytes,
    with_max_depth => max_depth,
    with_max_facts => max_facts,
    with_max_contexts => max_contexts,
    with_max_units => max_units,
    with_max_attribute_bytes => max_attribute_bytes,
    with_max_text_bytes => max_text_bytes,
    with_max_nested_text_bytes => max_nested_text_bytes,
    with_max_namespace_bindings => max_namespace_bindings,
    with_max_taxonomy_documents => max_taxonomy_documents,
    with_max_taxonomy_bytes => max_taxonomy_bytes,
    with_max_multiplied_bytes => max_multiplied_bytes,
    with_max_concepts => max_concepts,
    with_max_relationships => max_relationships,
    with_max_package_entries => max_package_entries,
    with_max_dimensional_steps => max_dimensional_steps,
    with_max_calculation_steps => max_calculation_steps,
    with_max_set_documents => max_set_documents,
    with_max_document_set_bytes => max_document_set_bytes,
}

impl Limits {
    /// Returns the configured maximum for `limit`.
    ///
    /// ```
    /// use ixtick_core::{Limit, Limits};
    ///
    /// assert_eq!(Limits::default().max(Limit::Depth), 512);
    /// ```
    #[must_use]
    pub fn max(&self, limit: Limit) -> usize {
        match limit {
            Limit::DocumentBytes => self.max_document_bytes,
            Limit::Depth => self.max_depth,
            Limit::Facts => self.max_facts,
            Limit::Contexts => self.max_contexts,
            Limit::Units => self.max_units,
            Limit::AttributeBytes => self.max_attribute_bytes,
            Limit::TextBytes => self.max_text_bytes,
            Limit::NestedTextBytes => self.max_nested_text_bytes,
            Limit::NamespaceBindings => self.max_namespace_bindings,
            Limit::TaxonomyDocuments => self.max_taxonomy_documents,
            Limit::TaxonomyBytes => self.max_taxonomy_bytes,
            Limit::MultipliedBytes => self.max_multiplied_bytes,
            Limit::Concepts => self.max_concepts,
            Limit::Relationships => self.max_relationships,
            Limit::PackageEntries => self.max_package_entries,
            Limit::DimensionalSteps => self.max_dimensional_steps,
            Limit::CalculationSteps => self.max_calculation_steps,
            Limit::SetDocuments => self.max_set_documents,
            Limit::DocumentSetBytes => self.max_document_set_bytes,
        }
    }

    /// Checks that `actual` does not exceed the maximum for `limit`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::LimitExceeded`] when `actual` is above the maximum.
    pub fn check(&self, limit: Limit, actual: usize) -> Result<()> {
        let max = self.max(limit);
        if actual > max {
            return Err(Error::LimitExceeded { limit, actual, max });
        }
        Ok(())
    }
}

/// Counts work against one of [`Limits`] across several steps of processing.
pub(crate) struct Budget<'l> {
    limits: &'l Limits,
    limit: Limit,
    spent: usize,
}

impl<'l> Budget<'l> {
    pub(crate) fn new(limits: &'l Limits, limit: Limit) -> Self {
        Self {
            limits,
            limit,
            spent: 0,
        }
    }

    pub(crate) fn limits(&self) -> &'l Limits {
        self.limits
    }

    /// Spends `amount`, failing once the total exceeds the maximum.
    pub(crate) fn spend(&mut self, amount: usize) -> Result<()> {
        self.spent = self.spent.saturating_add(amount);
        self.limits.check(self.limit, self.spent)
    }
}

/// One of the bounds held by [`Limits`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Limit {
    /// Size of the input document.
    DocumentBytes,
    /// Element nesting depth.
    Depth,
    /// Number of facts.
    Facts,
    /// Number of contexts.
    Contexts,
    /// Number of units.
    Units,
    /// Length of a single attribute value.
    AttributeBytes,
    /// Length of the text of a single fact.
    TextBytes,
    /// Length of the text of facts, continuations and footnotes inside others.
    NestedTextBytes,
    /// Number of namespace declarations in scope.
    NamespaceBindings,
    /// Number of documents in a taxonomy.
    TaxonomyDocuments,
    /// Bytes of all the documents read to load a taxonomy.
    TaxonomyBytes,
    /// Bytes of what the arcs of a taxonomy multiply.
    MultipliedBytes,
    /// Number of concepts in a taxonomy.
    Concepts,
    /// Number of relationships and labels in a taxonomy.
    Relationships,
    /// Number of entries in a taxonomy package.
    PackageEntries,
    /// Steps of the walks over the dimensional relationship sets of a taxonomy.
    DimensionalSteps,
    /// Steps of the calculation checks.
    CalculationSteps,
    /// Number of documents in an Inline XBRL document set.
    SetDocuments,
    /// Bytes of all the documents of an Inline XBRL document set.
    DocumentSetBytes,
}

impl fmt::Display for Limit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DocumentBytes => "document size",
            Self::Depth => "nesting depth",
            Self::Facts => "facts",
            Self::Contexts => "contexts",
            Self::Units => "units",
            Self::AttributeBytes => "attribute length",
            Self::TextBytes => "text length",
            Self::NestedTextBytes => "nested text length",
            Self::NamespaceBindings => "namespace declarations",
            Self::TaxonomyDocuments => "taxonomy documents",
            Self::TaxonomyBytes => "taxonomy size",
            Self::MultipliedBytes => "size of the relationships arcs multiply",
            Self::Concepts => "concepts",
            Self::Relationships => "relationships",
            Self::PackageEntries => "taxonomy package entries",
            Self::DimensionalSteps => "dimensional relationship steps",
            Self::CalculationSteps => "calculation steps",
            Self::SetDocuments => "documents in the document set",
            Self::DocumentSetBytes => "document set size",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Limit; 19] = [
        Limit::DocumentBytes,
        Limit::Depth,
        Limit::Facts,
        Limit::Contexts,
        Limit::Units,
        Limit::AttributeBytes,
        Limit::TextBytes,
        Limit::NestedTextBytes,
        Limit::NamespaceBindings,
        Limit::TaxonomyDocuments,
        Limit::Concepts,
        Limit::Relationships,
        Limit::TaxonomyBytes,
        Limit::MultipliedBytes,
        Limit::PackageEntries,
        Limit::DimensionalSteps,
        Limit::CalculationSteps,
        Limit::SetDocuments,
        Limit::DocumentSetBytes,
    ];

    type Setter = fn(Limits, usize) -> Limits;

    const SETTERS: [(Setter, Limit); 19] = [
        (Limits::with_max_document_bytes, Limit::DocumentBytes),
        (Limits::with_max_depth, Limit::Depth),
        (Limits::with_max_facts, Limit::Facts),
        (Limits::with_max_contexts, Limit::Contexts),
        (Limits::with_max_units, Limit::Units),
        (Limits::with_max_attribute_bytes, Limit::AttributeBytes),
        (Limits::with_max_text_bytes, Limit::TextBytes),
        (Limits::with_max_nested_text_bytes, Limit::NestedTextBytes),
        (
            Limits::with_max_namespace_bindings,
            Limit::NamespaceBindings,
        ),
        (
            Limits::with_max_taxonomy_documents,
            Limit::TaxonomyDocuments,
        ),
        (Limits::with_max_taxonomy_bytes, Limit::TaxonomyBytes),
        (Limits::with_max_multiplied_bytes, Limit::MultipliedBytes),
        (Limits::with_max_concepts, Limit::Concepts),
        (Limits::with_max_relationships, Limit::Relationships),
        (Limits::with_max_package_entries, Limit::PackageEntries),
        (Limits::with_max_dimensional_steps, Limit::DimensionalSteps),
        (Limits::with_max_calculation_steps, Limit::CalculationSteps),
        (Limits::with_max_set_documents, Limit::SetDocuments),
        (Limits::with_max_document_set_bytes, Limit::DocumentSetBytes),
    ];

    /// The limits on which `limits` differ from the defaults.
    fn changed_from_defaults(limits: Limits) -> Vec<(Limit, usize)> {
        let defaults = Limits::default();
        ALL.into_iter()
            .filter(|limit| limits.max(*limit) != defaults.max(*limit))
            .map(|limit| (limit, limits.max(limit)))
            .collect()
    }

    #[test]
    fn each_setter_changes_only_its_own_limit() {
        for (set, limit) in SETTERS {
            assert_eq!(
                changed_from_defaults(set(Limits::default(), 7)),
                [(limit, 7)]
            );
        }
    }

    #[test]
    fn check_accepts_values_up_to_the_maximum() {
        let limits = Limits::default();
        for limit in ALL {
            assert!(limits.check(limit, limits.max(limit)).is_ok(), "{limit}");
        }
    }

    #[test]
    fn check_rejects_values_above_the_maximum() {
        let limits = Limits::default();
        for limit in ALL {
            let max = limits.max(limit);
            assert_eq!(
                limits.check(limit, max + 1),
                Err(Error::LimitExceeded {
                    limit,
                    actual: max + 1,
                    max
                })
            );
        }
    }

    #[test]
    fn every_limit_has_a_distinct_name() {
        let names: std::collections::HashSet<String> =
            ALL.iter().map(ToString::to_string).collect();
        assert_eq!(names.len(), ALL.len());
    }
}
