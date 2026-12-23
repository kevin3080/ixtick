//! Queries over the facts of a [`Report`].
//!
//! [`FactFilter`] is the one implementation of fact selection: the command line and
//! every language binding use it, so the same criteria select the same facts
//! everywhere.

use jiff::civil;

use crate::model::{Context, Fact, Period, PeriodDate, QName, Report};

/// Why a query cannot be built.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum QueryError {
    /// No concept in the report uses the prefix.
    #[error("no concept in the report uses the prefix `{prefix}`")]
    UnknownPrefix {
        /// The prefix that was looked up.
        prefix: String,
    },
    /// The report binds the prefix to more than one namespace.
    #[error("the prefix `{prefix}` is bound to more than one namespace in the report")]
    AmbiguousPrefix {
        /// The prefix that was looked up.
        prefix: String,
    },
}

/// A concept to look for.
///
/// A qualified name is matched either by its local name or in full, so the enum is
/// exhaustive and a `match` on it needs no wildcard arm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConceptName {
    /// Any concept with this local name, whatever its namespace.
    Local(String),
    /// Exactly this concept, compared by namespace and local name.
    Qualified(QName),
}

impl ConceptName {
    /// Reads `Assets` as a local name and `us-gaap:Assets` as a qualified name whose
    /// prefix is resolved to a namespace with the declarations of `report`.
    ///
    /// Prefixes are chosen by each document, so they are resolved here and never
    /// compared as text.
    ///
    /// ```
    /// use ixtick_core::ConceptName;
    ///
    /// let report = ixtick_core::Report::default();
    /// assert_eq!(
    ///     ConceptName::parse("Assets", &report),
    ///     Ok(ConceptName::Local("Assets".into()))
    /// );
    /// assert!(ConceptName::parse("us-gaap:Assets", &report).is_err());
    /// ```
    ///
    /// # Errors
    ///
    /// [`QueryError::UnknownPrefix`] when no concept of the report uses the prefix, and
    /// [`QueryError::AmbiguousPrefix`] when the report binds it to several namespaces.
    pub fn parse(name: &str, report: &Report) -> Result<Self, QueryError> {
        let Some((prefix, local_name)) = name.split_once(':') else {
            return Ok(Self::Local(name.to_owned()));
        };
        let mut namespaces = report
            .facts
            .iter()
            .map(|fact| &fact.concept)
            .filter(|concept| concept.prefix() == Some(prefix))
            .map(QName::namespace);
        let namespace = namespaces.next().ok_or_else(|| QueryError::UnknownPrefix {
            prefix: prefix.to_owned(),
        })?;
        if namespaces.any(|other| other != namespace) {
            return Err(QueryError::AmbiguousPrefix {
                prefix: prefix.to_owned(),
            });
        }
        Ok(Self::Qualified(QName::new(namespace, local_name)))
    }

    fn matches(&self, concept: &QName) -> bool {
        match self {
            Self::Local(local_name) => concept.local_name() == local_name,
            Self::Qualified(name) => concept == name,
        }
    }
}

/// Whether a fact holds a number or text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FactKind {
    /// A numeric fact (`ix:nonFraction`), nil or not. Numeric facts carry a unit.
    Numeric,
    /// A non-numeric fact (`ix:nonNumeric`), nil or not.
    Text,
}

/// Criteria that select facts. A fact must meet every criterion given; with several
/// concepts, it must be one of them.
///
/// ```
/// use ixtick_core::{ConceptName, FactFilter, FactKind};
/// use jiff::civil::date;
///
/// let html = br#"<html xmlns="http://www.w3.org/1999/xhtml"
///     xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
///     xmlns:xbrli="http://www.xbrl.org/2003/instance"
///     xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
///     xmlns:us-gaap="http://fasb.org/us-gaap/2026"><body>
///   <ix:header><ix:resources>
///     <xbrli:context id="c"><xbrli:entity>
///       <xbrli:identifier scheme="http://www.sec.gov/CIK">1</xbrli:identifier>
///     </xbrli:entity><xbrli:period><xbrli:instant>2026-09-26</xbrli:instant></xbrli:period>
///     </xbrli:context>
///     <xbrli:unit id="usd"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
///   </ix:resources></ix:header>
///   <ix:nonFraction name="us-gaap:Assets" contextRef="c" unitRef="usd" decimals="0">10</ix:nonFraction>
///   <ix:nonFraction name="us-gaap:Liabilities" contextRef="c" unitRef="usd" decimals="0">4</ix:nonFraction>
/// </body></html>"#;
/// let report = ixtick_core::read_inline(html)?;
///
/// let filter = FactFilter::new()
///     .concept(ConceptName::parse("us-gaap:Assets", &report)?)
///     .period(date(2026, 9, 26))
///     .kind(FactKind::Numeric)
///     .without_dimensions();
/// let facts: Vec<_> = filter.select(&report).collect();
/// assert_eq!(facts.len(), 1);
/// assert_eq!(facts[0].concept.local_name(), "Assets");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FactFilter {
    concepts: Vec<ConceptName>,
    name_contains: Option<String>,
    period: Option<civil::Date>,
    kind: Option<FactKind>,
    without_dimensions: bool,
}

impl FactFilter {
    /// A filter that selects every fact.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Selects facts of this concept, or of any other concept given.
    #[must_use]
    pub fn concept(mut self, name: ConceptName) -> Self {
        self.concepts.push(name);
        self
    }

    /// Selects facts whose concept's local name contains `text`, ignoring case.
    #[must_use]
    pub fn name_contains(mut self, text: &str) -> Self {
        self.name_contains = Some(text.to_lowercase());
        self
    }

    /// Selects facts at this instant, or for a duration that ends on this day.
    ///
    /// A period date written with a time is matched by the calendar day it falls on,
    /// except that midnight closes the previous day, as an XBRL end date does.
    #[must_use]
    pub fn period(mut self, date: civil::Date) -> Self {
        self.period = Some(date);
        self
    }

    /// Selects only numeric or only text facts.
    #[must_use]
    pub fn kind(mut self, kind: FactKind) -> Self {
        self.kind = Some(kind);
        self
    }

    /// Selects facts whose context has no dimensions: the totals of the financial
    /// statements rather than their breakdowns.
    #[must_use]
    pub fn without_dimensions(mut self) -> Self {
        self.without_dimensions = true;
        self
    }

    /// Whether `fact`, reported in `context`, meets every criterion.
    #[must_use]
    pub fn matches(&self, fact: &Fact, context: &Context) -> bool {
        self.matches_concept(&fact.concept)
            && self.kind.is_none_or(|kind| kind == kind_of(fact))
            && self
                .period
                .is_none_or(|date| ends_on(&context.period, date))
            && (!self.without_dimensions
                || (context.entity.segment.is_empty() && context.scenario.is_empty()))
    }

    /// The facts of `report` that meet every criterion, in document order. Facts whose
    /// context is missing from the report are never selected.
    pub fn select<'r>(&'r self, report: &'r Report) -> impl Iterator<Item = &'r Fact> + 'r {
        report.facts.iter().filter(|fact| {
            report
                .context(&fact.context_ref)
                .is_some_and(|context| self.matches(fact, context))
        })
    }

    fn matches_concept(&self, concept: &QName) -> bool {
        (self.concepts.is_empty() || self.concepts.iter().any(|name| name.matches(concept)))
            && self
                .name_contains
                .as_ref()
                .is_none_or(|text| concept.local_name().to_lowercase().contains(text.as_str()))
    }
}

fn kind_of(fact: &Fact) -> FactKind {
    if fact.unit_ref.is_some() {
        FactKind::Numeric
    } else {
        FactKind::Text
    }
}

fn ends_on(period: &Period, date: civil::Date) -> bool {
    match period {
        Period::Instant(end) | Period::Duration { end, .. } => day_of(*end) == Some(date),
        Period::Forever => false,
    }
}

/// The calendar day a period date closes. A date-only end means the end of that day,
/// so the equivalent date-time is midnight of the next day.
fn day_of(date: PeriodDate) -> Option<civil::Date> {
    match date {
        PeriodDate::Date(date) => Some(date),
        PeriodDate::DateTime(date_time) if date_time.time() == civil::Time::midnight() => {
            date_time.date().yesterday().ok()
        }
        PeriodDate::DateTime(date_time) => Some(date_time.date()),
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;
    use crate::model::{Dimension, Entity, FactValue};

    const GAAP: &str = "http://fasb.org/us-gaap/2026";

    fn concept(prefix: &str, local_name: &str) -> QName {
        QName::new(GAAP, local_name).with_prefix(prefix)
    }

    fn fact(name: QName, unit: bool) -> Fact {
        Fact {
            id: None,
            concept: name,
            context_ref: "c".into(),
            unit_ref: unit.then(|| "usd".into()),
            value: FactValue::Nil,
            decimals: None,
            language: None,
            inline: None,
        }
    }

    fn context(period: Period) -> Context {
        Context {
            id: "c".into(),
            entity: Entity {
                scheme: "s".into(),
                identifier: "1".into(),
                segment: Vec::new(),
            },
            period,
            scenario: Vec::new(),
        }
    }

    fn instant(date: civil::Date) -> Context {
        context(Period::Instant(PeriodDate::Date(date)))
    }

    fn report(facts: Vec<Fact>) -> Report {
        Report {
            contexts: vec![instant(date(2026, 9, 26))],
            facts,
            ..Report::default()
        }
    }

    #[test]
    fn an_empty_filter_selects_everything() {
        let context = context(Period::Forever);
        assert!(FactFilter::new().matches(&fact(concept("us-gaap", "Assets"), true), &context));
    }

    #[test]
    fn concepts_match_by_local_name_or_by_namespace() {
        let context = instant(date(2026, 9, 26));
        let assets = fact(concept("gaap", "Assets"), true);
        let local = FactFilter::new().concept(ConceptName::Local("Assets".into()));
        let qualified =
            FactFilter::new().concept(ConceptName::Qualified(QName::new(GAAP, "Assets")));
        let other = FactFilter::new().concept(ConceptName::Qualified(QName::new(
            "http://fasb.org/us-gaap/2025",
            "Assets",
        )));
        assert!(local.matches(&assets, &context));
        assert!(qualified.matches(&assets, &context));
        assert!(!other.matches(&assets, &context));
    }

    #[test]
    fn several_concepts_select_any_of_them() {
        let context = instant(date(2026, 9, 26));
        let filter = FactFilter::new()
            .concept(ConceptName::Local("Assets".into()))
            .concept(ConceptName::Local("Liabilities".into()));
        assert!(filter.matches(&fact(concept("us-gaap", "Assets"), true), &context));
        assert!(filter.matches(&fact(concept("us-gaap", "Liabilities"), true), &context));
        assert!(!filter.matches(&fact(concept("us-gaap", "Revenues"), true), &context));
    }

    #[test]
    fn prefixes_resolve_with_the_report_declarations() {
        let report = report(vec![fact(concept("gaap", "Assets"), true)]);
        assert_eq!(
            ConceptName::parse("gaap:Liabilities", &report),
            Ok(ConceptName::Qualified(QName::new(GAAP, "Liabilities")))
        );
        assert_eq!(
            ConceptName::parse("us-gaap:Assets", &report),
            Err(QueryError::UnknownPrefix {
                prefix: "us-gaap".into()
            })
        );
    }

    #[test]
    fn a_prefix_bound_to_two_namespaces_is_ambiguous() {
        let report = report(vec![
            fact(concept("gaap", "Assets"), true),
            fact(
                QName::new("http://example.com/x", "Other").with_prefix("gaap"),
                true,
            ),
        ]);
        assert_eq!(
            ConceptName::parse("gaap:Assets", &report),
            Err(QueryError::AmbiguousPrefix {
                prefix: "gaap".into()
            })
        );
    }

    #[test]
    fn name_contains_ignores_case() {
        let context = instant(date(2026, 9, 26));
        let filter = FactFilter::new().name_contains("REVENUE");
        assert!(filter.matches(&fact(concept("us-gaap", "Revenues"), true), &context));
        assert!(!filter.matches(&fact(concept("us-gaap", "Assets"), true), &context));
    }

    #[test]
    fn kind_tells_numbers_from_text_even_when_nil() {
        let context = instant(date(2026, 9, 26));
        let numbers = FactFilter::new().kind(FactKind::Numeric);
        let text = FactFilter::new().kind(FactKind::Text);
        let assets = fact(concept("us-gaap", "Assets"), true);
        let policy = fact(concept("us-gaap", "Policy"), false);
        assert!(numbers.matches(&assets, &context));
        assert!(!numbers.matches(&policy, &context));
        assert!(text.matches(&policy, &context));
    }

    #[test]
    fn period_matches_instants_and_duration_ends() {
        let filter = FactFilter::new().period(date(2026, 9, 26));
        let assets = fact(concept("us-gaap", "Assets"), true);
        let year = context(Period::Duration {
            start: PeriodDate::Date(date(2025, 9, 28)),
            end: PeriodDate::Date(date(2026, 9, 26)),
        });
        assert!(filter.matches(&assets, &instant(date(2026, 9, 26))));
        assert!(filter.matches(&assets, &year));
        assert!(!filter.matches(&assets, &instant(date(2025, 9, 27))));
        assert!(!filter.matches(&assets, &context(Period::Forever)));
    }

    #[test]
    fn midnight_closes_the_previous_day() {
        let filter = FactFilter::new().period(date(2026, 9, 26));
        let assets = fact(concept("us-gaap", "Assets"), true);
        let midnight = context(Period::Instant(PeriodDate::DateTime(
            date(2026, 9, 27).at(0, 0, 0, 0),
        )));
        let noon = context(Period::Instant(PeriodDate::DateTime(
            date(2026, 9, 26).at(12, 0, 0, 0),
        )));
        assert!(filter.matches(&assets, &midnight));
        assert!(filter.matches(&assets, &noon));
    }

    #[test]
    fn without_dimensions_skips_segments_and_scenarios() {
        let filter = FactFilter::new().without_dimensions();
        let assets = fact(concept("us-gaap", "Assets"), true);
        let member = Dimension::Explicit {
            dimension: concept("us-gaap", "SegmentsAxis"),
            member: concept("us-gaap", "AmericasMember"),
        };
        let mut segment = instant(date(2026, 9, 26));
        segment.entity.segment.push(member.clone());
        let mut scenario = instant(date(2026, 9, 26));
        scenario.scenario.push(member);
        assert!(filter.matches(&assets, &instant(date(2026, 9, 26))));
        assert!(!filter.matches(&assets, &segment));
        assert!(!filter.matches(&assets, &scenario));
    }

    #[test]
    fn select_skips_facts_without_a_context() {
        let mut orphan = fact(concept("us-gaap", "Liabilities"), true);
        orphan.context_ref = "missing".into();
        let report = report(vec![fact(concept("us-gaap", "Assets"), true), orphan]);
        let filter = FactFilter::new();
        let selected: Vec<_> = filter
            .select(&report)
            .map(|fact| fact.concept.local_name())
            .collect();
        assert_eq!(selected, ["Assets"]);
    }
}
