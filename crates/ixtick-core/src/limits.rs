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
/// let limits = Limits { max_facts: 100, ..Limits::default() };
/// assert!(limits.check(Limit::Facts, 100).is_ok());
/// assert!(limits.check(Limit::Facts, 101).is_err());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
            max_namespace_bindings: 512,
            max_taxonomy_documents: 4_096,
            max_taxonomy_bytes: 1024 * 1024 * 1024,
            max_concepts: 1_000_000,
            max_relationships: 4_000_000,
            max_package_entries: 100_000,
            max_dimensional_steps: 2_000_000,
            max_calculation_steps: 2_000_000,
        }
    }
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
            Limit::NamespaceBindings => self.max_namespace_bindings,
            Limit::TaxonomyDocuments => self.max_taxonomy_documents,
            Limit::TaxonomyBytes => self.max_taxonomy_bytes,
            Limit::Concepts => self.max_concepts,
            Limit::Relationships => self.max_relationships,
            Limit::PackageEntries => self.max_package_entries,
            Limit::DimensionalSteps => self.max_dimensional_steps,
            Limit::CalculationSteps => self.max_calculation_steps,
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
    /// Number of namespace declarations in scope.
    NamespaceBindings,
    /// Number of documents in a taxonomy.
    TaxonomyDocuments,
    /// Bytes of all the documents read to load a taxonomy.
    TaxonomyBytes,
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
            Self::NamespaceBindings => "namespace declarations",
            Self::TaxonomyDocuments => "taxonomy documents",
            Self::TaxonomyBytes => "taxonomy size",
            Self::Concepts => "concepts",
            Self::Relationships => "relationships",
            Self::PackageEntries => "taxonomy package entries",
            Self::DimensionalSteps => "dimensional relationship steps",
            Self::CalculationSteps => "calculation steps",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Limit; 15] = [
        Limit::DocumentBytes,
        Limit::Depth,
        Limit::Facts,
        Limit::Contexts,
        Limit::Units,
        Limit::AttributeBytes,
        Limit::TextBytes,
        Limit::NamespaceBindings,
        Limit::TaxonomyDocuments,
        Limit::Concepts,
        Limit::Relationships,
        Limit::TaxonomyBytes,
        Limit::PackageEntries,
        Limit::DimensionalSteps,
        Limit::CalculationSteps,
    ];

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
