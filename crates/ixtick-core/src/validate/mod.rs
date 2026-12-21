//! Rules over a whole report, independent of the format it was read from: they look
//! at the model only, so every reader shares them.

mod duplicates;

use crate::model::{Finding, Report};

/// The findings of the rules that need every fact of a report.
pub(crate) fn report(report: &Report) -> Vec<Finding> {
    duplicates::inconsistent(report)
}
