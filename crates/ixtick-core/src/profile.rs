//! Profiles: the regulator, if any, whose extensions a report is read with.

use crate::{
    inline::Reader,
    regulator::{self, Regulator},
    transform::TransformRegistry,
};

/// The regulator whose extensions a report is read with, or none for generic XBRL.
///
/// A profile is chosen at run time from the regulators the Cargo features of the
/// build include. The transformations of the regulators it leaves out are not
/// applied: a document that uses one fails with
/// [`TransformError::NotChosen`](crate::error::TransformError::NotChosen), which
/// names the regulator to choose.
///
/// ```
/// use ixtick_core::Profile;
///
/// let generic = Profile::generic();
/// assert_eq!(generic.id(), "none");
/// assert!(generic.regulator().is_none());
/// assert_eq!(Profile::named("none")?, generic);
/// assert!(Profile::named("nowhere").is_err());
/// # Ok::<(), ixtick_core::UnknownRegulator>(())
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct Profile {
    regulator: Option<&'static dyn Regulator>,
}

impl PartialEq for Profile {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}

impl Eq for Profile {}

impl Profile {
    /// The identifier of the profile with no regulator.
    pub const GENERIC: &'static str = "none";

    /// Generic XBRL: the XBRL International transformations and no regulator.
    #[must_use]
    pub fn generic() -> Self {
        Self::default()
    }

    /// The profile of the regulator this build includes under `id`, or the generic
    /// one for [`Profile::GENERIC`].
    ///
    /// # Errors
    ///
    /// Returns [`UnknownRegulator`] when the build includes no regulator under `id`.
    pub fn named(id: &str) -> Result<Self, UnknownRegulator> {
        if id == Self::GENERIC {
            return Ok(Self::generic());
        }
        regulator::find(id)
            .map(|regulator| Self {
                regulator: Some(regulator),
            })
            .ok_or_else(|| UnknownRegulator { id: id.to_owned() })
    }

    /// The identifiers of every profile this build offers: [`Profile::GENERIC`],
    /// then each regulator.
    ///
    /// ```
    /// assert_eq!(ixtick_core::Profile::ids().first(), Some(&"none"));
    /// ```
    #[must_use]
    pub fn ids() -> Vec<&'static str> {
        let regulators = regulator::available()
            .iter()
            .map(|regulator| regulator.id());
        std::iter::once(Self::GENERIC).chain(regulators).collect()
    }

    /// The profile's identifier: its regulator's, or [`Profile::GENERIC`].
    #[must_use]
    pub fn id(&self) -> &'static str {
        self.regulator
            .map_or(Self::GENERIC, |regulator| regulator.id())
    }

    /// The regulator of the profile, if any.
    #[must_use]
    pub fn regulator(&self) -> Option<&'static dyn Regulator> {
        self.regulator
    }

    /// The XBRL International transformations and those of the profile's regulator.
    /// The transformations of the other regulators the build includes are excluded
    /// by name, so that a document using them says which regulator to choose.
    #[must_use]
    pub fn transforms(&self) -> TransformRegistry {
        let mut registry = TransformRegistry::xbrl_international();
        for other in regulator::available() {
            for namespace in other.transform_namespaces() {
                registry.exclude(namespace, other.id());
            }
        }
        if let Some(regulator) = self.regulator {
            regulator.register_transforms(&mut registry);
        }
        registry
    }

    /// A reader of Inline XBRL documents with the profile's transformations and the
    /// default limits.
    #[must_use]
    pub fn reader(&self) -> Reader {
        Reader::new(self.transforms())
    }
}

/// No regulator this build includes has the requested identifier.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("no regulator `{id}` in this build; the profiles are: {}", Profile::ids().join(", "))]
#[non_exhaustive]
pub struct UnknownRegulator {
    /// The identifier requested.
    pub id: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{QName, TransformError};

    #[test]
    fn unknown_regulators_list_the_profiles_available() {
        let error = Profile::named("nowhere").unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("no regulator `nowhere` in this build")
        );
        assert!(error.to_string().contains("none"));
    }

    #[test]
    fn each_regulator_has_a_profile_with_its_transformations() {
        for regulator in regulator::available() {
            let profile = Profile::named(regulator.id()).unwrap();
            assert_eq!(profile.id(), regulator.id());
            assert!(profile.regulator().is_some());
            let mut own = TransformRegistry::new();
            regulator.register_transforms(&mut own);
            let registry = profile.transforms();
            assert!(own.names().all(|name| registry.contains(name)));
            let generic = Profile::generic().transforms();
            let name = own.names().next().unwrap();
            assert_eq!(
                generic.apply(name, "1"),
                Err(TransformError::NotChosen {
                    name: name.clone(),
                    regulator: regulator.id().to_owned()
                })
            );
        }
    }

    #[test]
    fn the_generic_profile_has_the_xbrl_international_transformations() {
        let registry = Profile::generic().transforms();
        let name = QName::new(crate::transform::ixt::TR4, "num-dot-decimal");
        assert!(registry.contains(&name));
        assert_eq!(
            Profile::generic()
                .reader()
                .read(b"<html/>")
                .map(|r| r.facts),
            Ok(vec![])
        );
    }
}
