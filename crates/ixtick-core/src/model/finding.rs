use std::fmt;

/// A rule the document or its report breaks, recorded without stopping: reading goes
/// on past it, so every problem of a document is reported at once. Problems that
/// leave no report to build, such as a fact without its context, are an
/// [`Error`](crate::Error) instead.
///
/// ```
/// use ixtick_core::{Rule, Severity, inline::Reader};
///
/// let html = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>No facts</p></body></html>"#;
/// let report = Reader::default().read(html)?;
/// let rules: Vec<Rule> = report.findings.iter().map(|finding| finding.rule).collect();
/// assert_eq!(rules, [Rule::HeaderAbsent, Rule::ReferencesAbsent, Rule::ResourcesAbsent]);
/// assert_eq!(report.findings.first().unwrap().severity(), Severity::Error);
/// # Ok::<(), ixtick_core::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Finding {
    /// The rule broken.
    pub rule: Rule,
    /// What breaks it, for a person to read.
    pub message: String,
    /// Byte offset in the document where it was found, when it has one place.
    pub position: Option<u64>,
}

impl Finding {
    pub(crate) fn new(rule: Rule, message: impl Into<String>, position: Option<u64>) -> Self {
        Self {
            rule,
            message: message.into(),
            position,
        }
    }

    /// How serious the finding is; it depends on the rule.
    #[must_use]
    pub fn severity(&self) -> Severity {
        self.rule.severity()
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.rule, self.message)?;
        match self.position {
            Some(position) => write!(f, " at byte {position}"),
            None => Ok(()),
        }
    }
}

/// A rule of the Inline XBRL 1.1 specification or its schema. The name of each rule
/// is the code the XBRL International conformance suite uses for it, where it has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Rule {
    /// The document has no `ix:header`.
    HeaderAbsent,
    /// A target document has no `ix:references`.
    ReferencesAbsent,
    /// The document has no `ix:resources`.
    ResourcesAbsent,
    /// An Inline XBRL element is inside an `xbrli:context`.
    MisplacedIxElement,
    /// An Inline XBRL element has an attribute in the XBRL instance namespace.
    InvalidAttributeContent,
    /// An element is where the Inline XBRL schema does not allow it: out of order
    /// within `ix:header`, or not among the elements its parent may contain.
    UnexpectedElement,
    /// An element the Inline XBRL schema requires content in, such as `ix:hidden` or
    /// `ix:references`, is empty.
    EmptyElement,
    /// An Inline XBRL element has an attribute its schema does not declare.
    UnexpectedAttribute,
}

impl Rule {
    /// How serious breaking the rule is.
    #[must_use]
    pub fn severity(self) -> Severity {
        Severity::Error
    }

    /// The rule's name, as in the conformance suite.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::HeaderAbsent => "HeaderAbsent",
            Self::ReferencesAbsent => "ReferencesAbsent",
            Self::ResourcesAbsent => "ResourcesAbsent",
            Self::MisplacedIxElement => "MisplacedIXElement",
            Self::InvalidAttributeContent => "InvalidAttributeContent",
            Self::UnexpectedElement => "UnexpectedElement",
            Self::EmptyElement => "EmptyElement",
            Self::UnexpectedAttribute => "UnexpectedAttribute",
        }
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// How serious a [`Finding`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
#[non_exhaustive]
pub enum Severity {
    /// The document breaks the specification: it is invalid.
    Error,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Error => "error",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_rule_message_and_position() {
        let finding = Finding::new(Rule::EmptyElement, "ix:hidden has no facts", Some(42));
        assert_eq!(
            finding.to_string(),
            "EmptyElement: ix:hidden has no facts at byte 42"
        );
        let finding = Finding::new(Rule::HeaderAbsent, "no ix:header", None);
        assert_eq!(finding.to_string(), "HeaderAbsent: no ix:header");
    }
}
