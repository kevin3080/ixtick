//! When two contexts or two units mean the same, whatever their identifiers.

use std::collections::HashMap;

use jiff::civil;

use crate::model::{Context, Dimension, Fact, Period, QName, Report, Unit};

/// What makes two contexts equivalent: the same entity, the same period as points in
/// time, and the same dimensions in any order.
#[derive(PartialEq, Eq, Hash)]
pub(super) struct ContextKey<'r> {
    scheme: &'r str,
    identifier: &'r str,
    period: PeriodKey,
    segment: Vec<&'r Dimension>,
    scenario: Vec<&'r Dimension>,
}

#[derive(PartialEq, Eq, Hash)]
enum PeriodKey {
    Instant(civil::DateTime),
    Duration(civil::DateTime, civil::DateTime),
    Forever,
}

impl<'r> ContextKey<'r> {
    pub(super) fn of(context: &'r Context) -> Self {
        let period = match context.period {
            Period::Instant(date) => PeriodKey::Instant(date.as_end()),
            Period::Duration { start, end } => PeriodKey::Duration(start.as_start(), end.as_end()),
            Period::Forever => PeriodKey::Forever,
        };
        Self {
            scheme: &context.entity.scheme,
            identifier: &context.entity.identifier,
            period,
            segment: by_dimension(&context.entity.segment),
            scenario: by_dimension(&context.scenario),
        }
    }
}

/// What makes two units equivalent: the same measures in any order.
#[derive(PartialEq, Eq, Hash)]
pub(super) struct UnitKey<'r> {
    numerators: Vec<&'r QName>,
    denominators: Vec<&'r QName>,
}

impl<'r> UnitKey<'r> {
    pub(super) fn of(unit: &'r Unit) -> Self {
        Self {
            numerators: by_name(&unit.numerators),
            denominators: by_name(&unit.denominators),
        }
    }
}

/// Dimensions sorted by their axis, which appears at most once in a context.
fn by_dimension(dimensions: &[Dimension]) -> Vec<&Dimension> {
    let mut sorted: Vec<&Dimension> = dimensions.iter().collect();
    sorted.sort_by_key(|dimension| name_key(dimension.dimension()));
    sorted
}

fn by_name(measures: &[QName]) -> Vec<&QName> {
    let mut sorted: Vec<&QName> = measures.iter().collect();
    sorted.sort_by_key(|measure| name_key(measure));
    sorted
}

fn name_key(name: &QName) -> (&str, &str) {
    (name.namespace(), name.local_name())
}

/// The equivalence keys of the contexts and units of a report, by identifier.
pub(super) struct Equivalences<'r> {
    contexts: HashMap<&'r str, ContextKey<'r>>,
    units: HashMap<&'r str, UnitKey<'r>>,
}

impl<'r> Equivalences<'r> {
    pub(super) fn of(report: &'r Report) -> Self {
        Self {
            contexts: report
                .contexts
                .iter()
                .map(|context| (context.id.as_str(), ContextKey::of(context)))
                .collect(),
            units: report
                .units
                .iter()
                .map(|unit| (unit.id.as_str(), UnitKey::of(unit)))
                .collect(),
        }
    }

    /// The keys of the context and unit of `fact`, or `None` when the report does not
    /// define them. A fact without a unit has no unit key.
    pub(super) fn of_fact(&self, fact: &Fact) -> Option<(&ContextKey<'r>, Option<&UnitKey<'r>>)> {
        let context = self.contexts.get(fact.context_ref.as_str())?;
        let unit = match fact.unit_ref.as_deref() {
            Some(unit) => Some(self.units.get(unit)?),
            None => None,
        };
        Some((context, unit))
    }
}
