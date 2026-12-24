use std::fmt;

use super::{Context, Fact, Finding, Footnote, QName, Relationship, Unit};

/// A complete XBRL report: its taxonomy references, contexts, units, facts and the
/// footnotes and relationships attached to them.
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
#[non_exhaustive]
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
    /// Footnotes some relationship leads to, in document order.
    pub footnotes: Vec<Footnote>,
    /// Relationships from facts to footnotes or to other facts, in document order.
    pub relationships: Vec<Relationship>,
    /// Conditions that did not stop processing but may affect completeness.
    pub warnings: Vec<Warning>,
    /// Rules the document breaks that did not stop reading.
    pub findings: Vec<Finding>,
    /// The URLs of the documents of the document set the report was read from, in the
    /// order they were read; empty for a report read from one document without a URL.
    /// Facts and findings name theirs by index.
    #[cfg_attr(feature = "serde", serde(default))]
    pub documents: Vec<String>,
}

impl Report {
    /// The byte offsets the report holds: those of its facts and of its findings.
    pub(crate) fn positions_mut(&mut self) -> impl Iterator<Item = &mut u64> {
        let facts = self
            .facts
            .iter_mut()
            .filter_map(|fact| fact.inline.as_mut().map(|inline| &mut inline.offset));
        let findings = self
            .findings
            .iter_mut()
            .filter_map(|finding| finding.position.as_mut());
        facts.chain(findings)
    }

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

    /// The footnote with the given identifier.
    #[must_use]
    pub fn footnote(&self, id: &str) -> Option<&Footnote> {
        self.footnotes.iter().find(|footnote| footnote.id == id)
    }

    /// The footnotes attached to a fact, in the order of the relationships that
    /// attach them. A fact without an identifier has none.
    ///
    /// ```
    /// use ixtick_core::read_inline;
    ///
    /// let html = br#"<html xmlns="http://www.w3.org/1999/xhtml"
    ///     xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
    ///     xmlns:xbrli="http://www.xbrl.org/2003/instance"
    ///     xmlns:ex="http://example.com" xml:lang="en"><body>
    ///   <ix:header>
    ///     <ix:hidden><ix:footnote id="n1">Restated.</ix:footnote></ix:hidden>
    ///     <ix:resources>
    ///       <xbrli:context id="c"><xbrli:entity><xbrli:identifier scheme="s">1</xbrli:identifier>
    ///       </xbrli:entity><xbrli:period><xbrli:instant>2026-12-31</xbrli:instant></xbrli:period></xbrli:context>
    ///       <ix:relationship fromRefs="f1" toRefs="n1"/>
    ///     </ix:resources>
    ///   </ix:header>
    ///   <ix:nonNumeric id="f1" name="ex:Policy" contextRef="c">Text</ix:nonNumeric>
    /// </body></html>"#;
    /// let report = read_inline(html)?;
    /// let fact = report.facts.first().unwrap();
    /// let notes: Vec<&str> = report.footnotes_of(fact).iter().map(|n| n.content.as_str()).collect();
    /// assert_eq!(notes, ["Restated."]);
    /// # Ok::<(), ixtick_core::Error>(())
    /// ```
    #[must_use]
    pub fn footnotes_of(&self, fact: &Fact) -> Vec<&Footnote> {
        let Some(id) = fact.id.as_deref() else {
            return Vec::new();
        };
        let mut footnotes: Vec<&Footnote> = Vec::new();
        let targets = self
            .relationships
            .iter()
            .filter(|relationship| relationship.from.iter().any(|from| from == id))
            .flat_map(|relationship| &relationship.to);
        for footnote in targets.filter_map(|to| self.footnote(to)) {
            if !footnotes.contains(&footnote) {
                footnotes.push(footnote);
            }
        }
        footnotes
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
