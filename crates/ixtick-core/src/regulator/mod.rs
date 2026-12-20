//! Regulators: the authorities that receive XBRL reports and extend the standard with
//! their own rules.
//!
//! Each regulator lives in its own module behind a Cargo feature and depends only on
//! the format-independent layers, never on another regulator. See ADR 0004.

#[cfg(feature = "sec")]
pub mod sec;

use crate::transform::TransformRegistry;

/// A regulator's extensions to XBRL.
pub trait Regulator {
    /// A short, stable identifier, such as `sec`.
    fn id(&self) -> &'static str;

    /// Registers the transformations the regulator defines.
    fn register_transforms(&self, registry: &mut TransformRegistry);
}
