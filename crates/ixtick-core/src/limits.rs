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
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Limit; 8] = [
        Limit::DocumentBytes,
        Limit::Depth,
        Limit::Facts,
        Limit::Contexts,
        Limit::Units,
        Limit::AttributeBytes,
        Limit::TextBytes,
        Limit::NamespaceBindings,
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
