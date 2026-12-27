use std::{
    fmt,
    hash::{Hash, Hasher},
    sync::Arc,
};

/// An XML qualified name.
///
/// Two names are equal when their namespace and local name are equal. The prefix is
/// kept only for display, because each document may bind any prefix to a namespace.
///
/// Its parts are shared, so a clone copies no text: thousands of facts and arcs may name
/// one concept, or concepts of one namespace.
///
/// ```
/// use ixtick_core::QName;
///
/// let a = QName::new("http://fasb.org/us-gaap/2025", "Assets").with_prefix("us-gaap");
/// let b = QName::new("http://fasb.org/us-gaap/2025", "Assets").with_prefix("gaap");
/// assert_eq!(a, b);
/// assert_eq!(a.to_string(), "us-gaap:Assets");
/// ```
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct QName {
    namespace: Arc<str>,
    local_name: Arc<str>,
    prefix: Option<Arc<str>>,
}

impl QName {
    /// Creates a name without a prefix.
    #[must_use]
    pub fn new(namespace: impl Into<Arc<str>>, local_name: impl Into<Arc<str>>) -> Self {
        Self {
            namespace: namespace.into(),
            local_name: local_name.into(),
            prefix: None,
        }
    }

    /// Returns the name with `prefix` attached for display.
    #[must_use]
    pub fn with_prefix(mut self, prefix: impl Into<Arc<str>>) -> Self {
        self.prefix = Some(prefix.into());
        self
    }

    /// The namespace URI.
    #[must_use]
    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    /// The local part of the name.
    #[must_use]
    pub fn local_name(&self) -> &str {
        &self.local_name
    }

    /// The prefix the document used, if any.
    #[must_use]
    pub fn prefix(&self) -> Option<&str> {
        self.prefix.as_deref()
    }
}

impl PartialEq for QName {
    fn eq(&self, other: &Self) -> bool {
        self.namespace == other.namespace && self.local_name == other.local_name
    }
}

impl Eq for QName {}

impl Hash for QName {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.namespace.hash(state);
        self.local_name.hash(state);
    }
}

/// Formats as `prefix:local` when a prefix is known, otherwise in Clark notation
/// (`{namespace}local`).
impl fmt::Display for QName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.prefix {
            Some(prefix) => write!(f, "{prefix}:{}", self.local_name),
            None => write!(f, "{{{}}}{}", self.namespace, self.local_name),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const GAAP: &str = "http://fasb.org/us-gaap/2025";

    #[test]
    fn equality_ignores_prefix() {
        let a = QName::new(GAAP, "Assets").with_prefix("us-gaap");
        let b = QName::new(GAAP, "Assets");
        assert_eq!(a, b);
        assert_eq!(HashSet::from([a, b]).len(), 1);
    }

    #[test]
    fn equality_compares_namespace_and_local_name() {
        assert_ne!(QName::new(GAAP, "Assets"), QName::new(GAAP, "Liabilities"));
        assert_ne!(
            QName::new(GAAP, "Assets"),
            QName::new("http://example.com", "Assets")
        );
    }

    #[test]
    fn accessors_return_parts() {
        let name = QName::new(GAAP, "Assets").with_prefix("us-gaap");
        assert_eq!(name.namespace(), GAAP);
        assert_eq!(name.local_name(), "Assets");
        assert_eq!(name.prefix(), Some("us-gaap"));
    }

    #[test]
    fn display_without_prefix_uses_clark_notation() {
        assert_eq!(
            QName::new(GAAP, "Assets").to_string(),
            format!("{{{GAAP}}}Assets")
        );
    }
}
