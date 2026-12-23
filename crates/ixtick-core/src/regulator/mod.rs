//! Regulators: the authorities that receive XBRL reports and extend the standard with
//! their own rules.
//!
//! Each regulator lives in its own module behind a Cargo feature and depends only on
//! the format-independent layers, never on another regulator. This module is the
//! only place that names them: adding a regulator adds its module and its entry in
//! the list below. See ADR 0004 and ADR 0010.

#[cfg(feature = "sec")]
pub(crate) mod sec;

use std::fmt;

use crate::transform::TransformRegistry;

/// A regulator's extensions to XBRL.
pub trait Regulator: Send + Sync + fmt::Debug {
    /// A short, stable identifier, such as `sec`.
    fn id(&self) -> &'static str;

    /// The namespaces of the transformations the regulator defines.
    fn transform_namespaces(&self) -> &'static [&'static str];

    /// Registers the transformations the regulator defines.
    fn register_transforms(&self, registry: &mut TransformRegistry);
}

/// Every regulator the Cargo features of this build enable.
const REGULATORS: &[&dyn Regulator] = &[
    #[cfg(feature = "sec")]
    &sec::Sec,
];

/// The regulators this build includes, as its Cargo features enable them.
///
/// ```
/// let ids: Vec<&str> = ixtick_core::regulator::available().iter().map(|r| r.id()).collect();
/// assert_eq!(ids.len(), ixtick_core::regulator::available().len());
/// ```
#[must_use]
pub fn available() -> &'static [&'static dyn Regulator] {
    REGULATORS
}

/// The regulator this build includes under `id`.
///
/// ```
/// assert!(ixtick_core::regulator::find("nowhere").is_none());
/// ```
#[must_use]
pub fn find(id: &str) -> Option<&'static dyn Regulator> {
    REGULATORS
        .iter()
        .copied()
        .find(|regulator| regulator.id() == id)
}
