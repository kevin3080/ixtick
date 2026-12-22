//! Rules over a whole report, independent of the format it was read from: they look
//! at the model only, so every reader shares them.

mod arcs;
mod calculations;
mod concepts;
mod dimension_taxonomy;
mod dimensions;
mod duplicates;
mod equality;
mod groups;
mod interval;

pub use calculations::CalculationMode;

use crate::{
    error::Result,
    limits::{Budget, Limit, Limits},
    model::{Fact, FactValue, Finding, Report, Taxonomy},
};

/// The findings of the rules that need every fact of a report.
pub(crate) fn report(report: &Report) -> Vec<Finding> {
    duplicates::inconsistent(report)
}

/// Checks a report against its taxonomy: the periods and units of facts against the
/// declarations of their concepts, the dimensions of contexts and facts, the
/// dimensional relationships and the calculation arcs of the taxonomy, and the
/// calculations over the facts. The findings of
/// reading the report and of loading the taxonomy stay in
/// [`Report::findings`] and [`Taxonomy::findings`].
///
/// ```
/// use ixtick_core::{CalculationMode, Report, Taxonomy, Validator};
///
/// let validator = Validator::new().with_calculations(CalculationMode::Xbrl21);
/// let findings = validator.validate(&Report::default(), &Taxonomy::default())?;
/// assert!(findings.is_empty());
/// # Ok::<(), ixtick_core::Error>(())
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Validator {
    calculations: CalculationMode,
    limits: Limits,
}

impl Validator {
    /// A validator with the default options: Calculation 1.1 for calculations.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Checks calculations in `mode`.
    #[must_use]
    pub fn with_calculations(mut self, mode: CalculationMode) -> Self {
        self.calculations = mode;
        self
    }

    /// Bounds the work of validation by `limits`.
    ///
    /// ```
    /// use ixtick_core::{Limits, Report, Taxonomy, Validator};
    ///
    /// let limits = Limits { max_dimensional_steps: 1_000, ..Limits::default() };
    /// let validator = Validator::new().with_limits(limits);
    /// assert!(validator.validate(&Report::default(), &Taxonomy::default()).is_ok());
    /// ```
    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// The findings of `report` against `taxonomy`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::LimitExceeded`](crate::Error::LimitExceeded) when the
    /// dimensional relationship sets need more steps than
    /// [`Limits::max_dimensional_steps`], or the calculations more than
    /// [`Limits::max_calculation_steps`].
    pub fn validate(&self, report: &Report, taxonomy: &Taxonomy) -> Result<Vec<Finding>> {
        let derivations = taxonomy.derivations();
        let mut findings = concepts::check(report, taxonomy, &derivations);
        let mut budget = Budget::new(&self.limits, Limit::DimensionalSteps);
        let hypercubes = taxonomy.hypercubes_within(&mut budget)?;
        findings.extend(dimensions::check(
            report,
            taxonomy,
            &hypercubes,
            &mut budget,
        )?);
        findings.extend(dimension_taxonomy::check(taxonomy, &mut budget)?);
        findings.extend(arcs::check(taxonomy, &derivations, self.calculations));
        findings.extend(calculations::check(
            report,
            taxonomy,
            self.calculations,
            &self.limits,
        )?);
        Ok(findings)
    }
}

/// How much of a text value a finding shows: text blocks can be whole pages.
pub(super) const SHOWN_CHARACTERS: usize = 60;

/// A fact's value as findings show it.
pub(super) fn describe(fact: &Fact) -> String {
    match (&fact.value, fact.decimals) {
        (FactValue::Numeric(value), Some(decimals)) => format!("{value} (decimals {decimals})"),
        (FactValue::Numeric(value), None) => value.to_string(),
        (FactValue::Nil, _) => "nil".to_owned(),
        (FactValue::Text(text), _) => {
            let mut shown: String = text.chars().take(SHOWN_CHARACTERS).collect();
            if shown.len() < text.len() {
                shown.push('…');
            }
            format!("\"{shown}\"")
        }
    }
}
