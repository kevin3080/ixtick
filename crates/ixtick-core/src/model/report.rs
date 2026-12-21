use std::fmt;

use super::{Context, Fact, Finding, QName, Unit};

/// A complete XBRL report: its taxonomy references, contexts, units and facts.
///
/// ```
/// use ixtick_core::Report;
///
/// let report = Report::default();
/// assert!(report.facts.is_empty());
/// assert!(report.context("c-1").is_none());
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Report {
    /// Taxonomy schemas the report references (`link:schemaRef`). They are recorded,
    /// never downloaded.
    pub schema_refs: Vec<String>,
    /// Contexts in document order.
    pub contexts: Vec<Context>,
    /// Units in document order.
    pub units: Vec<Unit>,
    /// Facts in document order, duplicates included.
    pub facts: Vec<Fact>,
    /// Conditions that did not stop processing but may affect completeness.
    pub warnings: Vec<Warning>,
    /// Rules the document breaks that did not stop reading.
    pub findings: Vec<Finding>,
}

impl Report {
    /// The context with the given identifier.
    #[must_use]
    pub fn context(&self, id: &str) -> Option<&Context> {
        self.contexts.iter().find(|context| context.id == id)
    }

    /// The unit with the given identifier.
    #[must_use]
    pub fn unit(&self, id: &str) -> Option<&Unit> {
        self.units.iter().find(|unit| unit.id == id)
    }
}

/// A condition that did not stop processing but may affect the completeness of a
/// [`Report`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Warning {
    /// An element that is valid XBRL but not supported yet was skipped.
    UnsupportedElement {
        /// The skipped element.
        element: QName,
    },
    /// An attribute that is valid XBRL but not supported yet was ignored.
    UnsupportedAttribute {
        /// The element carrying the attribute.
        element: QName,
        /// The ignored attribute's local name.
        attribute: String,
    },
    /// Facts addressed to another target document (`target` attribute) were left out:
    /// each target document is a report of its own, read by naming its target.
    OtherTarget {
        /// The target document the facts belong to, `None` for the default one.
        target: Option<String>,
        /// How many facts were left out.
        facts: usize,
    },
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedElement { element } => {
                write!(f, "unsupported element {element} was skipped")
            }
            Self::UnsupportedAttribute { element, attribute } => {
                write!(
                    f,
                    "unsupported attribute `{attribute}` on {element} was ignored"
                )
            }
            Self::OtherTarget {
                target: Some(target),
                facts,
            } => write!(
                f,
                "{facts} fact(s) of target document `{target}` were left out; read that \
                 target to get them"
            ),
            Self::OtherTarget {
                target: None,
                facts,
            } => write!(
                f,
                "{facts} fact(s) of the default target document were left out"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Entity, Period, PeriodDate};

    fn sample() -> Report {
        let date = jiff::civil::date(2026, 9, 26);
        Report {
            contexts: vec![Context {
                id: "c-1".into(),
                entity: Entity {
                    scheme: "http://www.sec.gov/CIK".into(),
                    identifier: "0000320193".into(),
                    segment: vec![],
                },
                period: Period::Instant(PeriodDate::Date(date)),
                scenario: vec![],
            }],
            units: vec![Unit {
                id: "usd".into(),
                numerators: vec![QName::new("http://www.xbrl.org/2003/iso4217", "USD")],
                denominators: vec![],
            }],
            ..Report::default()
        }
    }

    #[test]
    fn finds_contexts_and_units_by_id() {
        let report = sample();
        assert_eq!(
            report.context("c-1").map(|context| context.id.as_str()),
            Some("c-1")
        );
        assert_eq!(report.unit("usd").map(|unit| unit.id.as_str()), Some("usd"));
        assert!(report.context("missing").is_none());
        assert!(report.unit("missing").is_none());
    }

    #[test]
    fn unsupported_element_warning_names_element() {
        let element = QName::new("http://www.xbrl.org/2013/inlineXBRL", "tuple").with_prefix("ix");
        let warning = Warning::UnsupportedElement { element };
        assert_eq!(
            warning.to_string(),
            "unsupported element ix:tuple was skipped"
        );
    }

    #[test]
    fn unsupported_attribute_warning_names_element_and_attribute() {
        let element =
            QName::new("http://www.xbrl.org/2013/inlineXBRL", "nonFraction").with_prefix("ix");
        let warning = Warning::UnsupportedAttribute {
            element,
            attribute: "precision".to_owned(),
        };
        assert_eq!(
            warning.to_string(),
            "unsupported attribute `precision` on ix:nonFraction was ignored"
        );
    }

    #[test]
    fn other_target_warning_names_target_and_count() {
        let warning = Warning::OtherTarget {
            target: Some("notes".to_owned()),
            facts: 2,
        };
        assert_eq!(
            warning.to_string(),
            "2 fact(s) of target document `notes` were left out; read that target to get them"
        );
        let warning = Warning::OtherTarget {
            target: None,
            facts: 1,
        };
        assert_eq!(
            warning.to_string(),
            "1 fact(s) of the default target document were left out"
        );
    }
}
