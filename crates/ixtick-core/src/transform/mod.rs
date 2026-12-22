//! Inline XBRL format transformations.
//!
//! A transformation turns the text a reader sees, such as `1,234.50` or
//! `March 31, 2026`, into the XML Schema lexical form of the fact's value, such as
//! `1234.5` or `2026-03-31`. Transformations are looked up by expanded name in a
//! [`TransformRegistry`], so the prefix a document binds to a registry does not
//! matter. See ADR 0003.

pub mod ixt;
pub(crate) mod lexical;

use std::{collections::HashMap, fmt};

pub use crate::error::TransformError;
use crate::model::QName;

/// A format transformation.
///
/// Any function or closure from `&str` to `Option<String>` is a transformation:
///
/// ```
/// use ixtick_core::{QName, transform::TransformRegistry};
///
/// let mut registry = TransformRegistry::new();
/// let name = QName::new("urn:example", "upper");
/// registry.register(name.clone(), |input: &str| Some(input.to_uppercase()));
/// assert_eq!(registry.apply(&name, "  abc ").as_deref(), Ok("ABC"));
/// ```
pub trait Transform: Send + Sync {
    /// Returns the lexical form of the value written as `input`, or `None` when the
    /// input does not match the transformation. The registry collapses whitespace
    /// before calling it, as every transformation input type requires.
    fn transform(&self, input: &str) -> Option<String>;
}

impl<F> Transform for F
where
    F: Fn(&str) -> Option<String> + Send + Sync,
{
    fn transform(&self, input: &str) -> Option<String> {
        self(input)
    }
}

/// Transformations by expanded name.
#[derive(Default)]
pub struct TransformRegistry {
    transforms: HashMap<QName, Box<dyn Transform>>,
    /// The regulator each namespace left out of the registry belongs to.
    excluded: HashMap<String, String>,
}

impl TransformRegistry {
    /// An empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A registry with the XBRL International transformations; see [`ixt`].
    ///
    /// ```
    /// use ixtick_core::{QName, transform::{TransformRegistry, ixt}};
    ///
    /// let registry = TransformRegistry::xbrl_international();
    /// let name = QName::new(ixt::TR4, "num-dot-decimal");
    /// assert_eq!(registry.apply(&name, "1,234.50").as_deref(), Ok("1234.5"));
    /// ```
    #[must_use]
    pub fn xbrl_international() -> Self {
        let mut registry = Self::new();
        ixt::register(&mut registry);
        registry
    }

    /// Registers `transform` under `name`, replacing any previous one.
    pub fn register(&mut self, name: QName, transform: impl Transform + 'static) -> &mut Self {
        self.transforms.insert(name, Box::new(transform));
        self
    }

    /// Records that the transformations of `namespace` belong to `regulator`, which
    /// this registry leaves out, so that applying one of them names it.
    ///
    /// ```
    /// use ixtick_core::{QName, transform::{TransformError, TransformRegistry}};
    ///
    /// let mut registry = TransformRegistry::new();
    /// registry.exclude("urn:example", "example");
    /// let name = QName::new("urn:example", "upper");
    /// assert!(matches!(registry.apply(&name, "a"), Err(TransformError::NotChosen { .. })));
    /// ```
    pub fn exclude(&mut self, namespace: &str, regulator: &str) -> &mut Self {
        self.excluded
            .insert(namespace.to_owned(), regulator.to_owned());
        self
    }

    /// Whether a transformation is registered under `name`.
    #[must_use]
    pub fn contains(&self, name: &QName) -> bool {
        self.transforms.contains_key(name)
    }

    /// The names of the registered transformations, in no particular order.
    ///
    /// ```
    /// use ixtick_core::transform::TransformRegistry;
    ///
    /// assert!(TransformRegistry::xbrl_international().names().count() > 20);
    /// assert_eq!(TransformRegistry::new().names().count(), 0);
    /// ```
    pub fn names(&self) -> impl Iterator<Item = &QName> {
        self.transforms.keys()
    }

    /// Applies the transformation registered under `name` to `input`.
    ///
    /// # Errors
    ///
    /// Returns [`TransformError::NotChosen`] when `name` belongs to a regulator the
    /// registry leaves out, [`TransformError::Unknown`] when no transformation is
    /// registered under it otherwise, and [`TransformError::InvalidInput`] when
    /// `input` does not match it.
    pub fn apply(&self, name: &QName, input: &str) -> Result<String, TransformError> {
        let transform =
            self.transforms
                .get(name)
                .ok_or_else(|| match self.excluded.get(name.namespace()) {
                    Some(regulator) => TransformError::NotChosen {
                        name: name.clone(),
                        regulator: regulator.clone(),
                    },
                    None => TransformError::Unknown { name: name.clone() },
                })?;
        transform
            .transform(&lexical::collapse(input))
            .ok_or_else(|| TransformError::InvalidInput {
                name: name.clone(),
                input: input.to_owned(),
            })
    }
}

impl fmt::Debug for TransformRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransformRegistry")
            .field("transforms", &self.transforms.len())
            .field("excluded", &self.excluded)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_transformations_are_errors() {
        let registry = TransformRegistry::new();
        let name = QName::new(ixt::TR4, "num-dot-decimal").with_prefix("ixt");
        assert!(!registry.contains(&name));
        let error = registry.apply(&name, "1").unwrap_err();
        assert_eq!(error, TransformError::Unknown { name });
        assert_eq!(
            error.to_string(),
            "transformation ixt:num-dot-decimal is not registered"
        );
    }

    #[test]
    fn transformations_of_excluded_regulators_name_them() {
        let mut registry = TransformRegistry::new();
        registry.exclude("urn:example", "example");
        let name = QName::new("urn:example", "upper").with_prefix("ex");
        assert_eq!(
            registry.apply(&name, "a").unwrap_err().to_string(),
            "the `example` regulator, which was not chosen, defines transformation ex:upper"
        );
        registry.register(name.clone(), |input: &str| Some(input.to_uppercase()));
        assert_eq!(registry.apply(&name, "a").as_deref(), Ok("A"));
    }

    #[test]
    fn names_lists_every_registered_transformation() {
        let registry = TransformRegistry::xbrl_international();
        let names: Vec<&QName> = registry.names().collect();
        assert!(names.iter().all(|name| registry.contains(name)));
        assert!(names.contains(&&QName::new(ixt::TR5, "num-dot-decimal-apos")));
    }

    #[test]
    fn invalid_input_keeps_the_original_text() {
        let registry = TransformRegistry::xbrl_international();
        let name = QName::new(ixt::TR5, "num-dot-decimal").with_prefix("ixt");
        assert_eq!(
            registry.apply(&name, " 1.2.3 ").unwrap_err().to_string(),
            "` 1.2.3 ` is not valid input for transformation ixt:num-dot-decimal"
        );
    }

    #[test]
    fn lookup_ignores_prefixes_and_registration_replaces() {
        let mut registry = TransformRegistry::new();
        let name = QName::new("urn:example", "t");
        registry.register(name.clone().with_prefix("a"), |_: &str| {
            Some("first".to_owned())
        });
        registry.register(name.clone().with_prefix("b"), |_: &str| {
            Some("second".to_owned())
        });
        assert_eq!(registry.apply(&name, "").as_deref(), Ok("second"));
        assert_eq!(
            format!("{registry:?}"),
            "TransformRegistry { transforms: 1, excluded: {} }"
        );
    }
}
