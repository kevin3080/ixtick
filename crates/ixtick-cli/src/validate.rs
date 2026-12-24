//! Output of `ixtick validate`: the rules a document breaks.

use std::io::{self, Write};

use ixtick_core::{Finding, Report, Severity, Taxonomy};
use serde::Serialize;

use crate::{
    lines::{Documents, Places},
    terminal::clean,
};

/// The findings of one document, as `--format json` prints them.
#[derive(Debug, Serialize)]
pub(crate) struct Validation {
    pub(crate) valid: bool,
    pub(crate) findings: Vec<FindingOutput>,
}

#[derive(Debug, Serialize)]
pub(crate) struct FindingOutput {
    severity: String,
    rule: &'static str,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<Place>,
}

#[derive(Debug, Serialize)]
struct Place {
    /// The document the finding is in, when the report was read from several.
    #[serde(skip_serializing_if = "Option::is_none")]
    document: Option<String>,
    line: usize,
    column: usize,
    offset: u64,
}

impl Validation {
    /// The findings of `report`, read from `documents`, of the `checks` against its
    /// taxonomy, and of the taxonomy itself, whose findings name the taxonomy
    /// document they are in rather than a place in `documents`.
    pub(crate) fn new(
        report: &Report,
        checks: &[Finding],
        taxonomy: &Taxonomy,
        documents: &Documents<'_>,
    ) -> Self {
        let in_input = || report.findings.iter().chain(checks);
        let places = documents.places(in_input().filter_map(place_of));
        let mut findings: Vec<FindingOutput> = in_input()
            .map(|finding| output(finding, Some((documents, &places))))
            .collect();
        findings.extend(
            taxonomy
                .findings
                .iter()
                .map(|finding| output(finding, None)),
        );
        Self {
            valid: report
                .findings
                .iter()
                .chain(checks)
                .chain(&taxonomy.findings)
                .all(|finding| finding.severity() != Severity::Error),
            findings,
        }
    }

    /// One line per finding, then a summary line, with the text taken from the
    /// document cleaned for the terminal.
    pub(crate) fn write_text(&self, out: &mut impl Write, name: &str) -> io::Result<()> {
        let name = clean(name);
        for finding in &self.findings {
            match &finding.source {
                Some(place) => write!(
                    out,
                    "{}:{}:{}",
                    place
                        .document
                        .as_deref()
                        .map_or_else(|| name.clone(), clean),
                    place.line,
                    place.column
                )?,
                None => write!(out, "{name}")?,
            }
            writeln!(
                out,
                ": {} {}: {}",
                finding.severity,
                finding.rule,
                clean(&finding.message)
            )?;
        }
        let errors = self
            .findings
            .iter()
            .filter(|finding| finding.severity == "error")
            .count();
        let warnings = self.findings.len().saturating_sub(errors);
        let count = |count: usize, noun: &str| match count {
            1 => format!("1 {noun}"),
            count => format!("{count} {noun}s"),
        };
        match (errors, warnings) {
            (0, 0) => writeln!(out, "{name}: valid"),
            (0, warnings) => writeln!(out, "{name}: valid, {}", count(warnings, "warning")),
            (errors, 0) => writeln!(out, "{name}: {}", count(errors, "error")),
            (errors, warnings) => writeln!(
                out,
                "{name}: {}, {}",
                count(errors, "error"),
                count(warnings, "warning")
            ),
        }
    }
}

/// The document index and offset of `finding`, when it has a place.
fn place_of(finding: &Finding) -> Option<(usize, u64)> {
    finding
        .position
        .map(|offset| (finding.document.unwrap_or_default(), offset))
}

/// The output of `finding`, placed in its document by `places`; findings of the
/// taxonomy have none, since they name the taxonomy document they are in.
fn output(finding: &Finding, places: Option<(&Documents<'_>, &Places)>) -> FindingOutput {
    FindingOutput {
        severity: finding.severity().to_string(),
        rule: finding.rule.code(),
        message: finding.message.clone(),
        source: places
            .zip(place_of(finding))
            .map(|((documents, places), (document, offset))| {
                let (line, column) = places.of(document, offset);
                Place {
                    document: documents.name(document).map(str::to_owned),
                    line,
                    column,
                    offset,
                }
            }),
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::indexing_slicing,
        reason = "a test fails loudly on purpose"
    )]

    use super::*;

    const HTML: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml"
    xmlns:ix="http://www.xbrl.org/2013/inlineXBRL">
<body><ix:header><ix:hidden/></ix:header></body></html>"#;

    fn validation(html: &str) -> Validation {
        let report = ixtick_core::read_inline(html.as_bytes()).unwrap();
        Validation::new(
            &report,
            &[],
            &Taxonomy::default(),
            &Documents::single(html.as_bytes()),
        )
    }

    #[test]
    fn writes_one_line_per_finding_with_its_place() {
        let validation = validation(HTML);
        assert!(!validation.valid);
        let mut out = Vec::new();
        validation.write_text(&mut out, "a.htm").unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines,
            [
                "a.htm:3:18: error EmptyElement: ix:hidden must contain at least one fact",
                "a.htm: error ReferencesAbsent: the document has no ix:references",
                "a.htm: error ResourcesAbsent: the document has no ix:resources",
                "a.htm: 3 errors",
            ]
        );
    }

    #[test]
    fn warnings_leave_a_document_valid() {
        let html = r#"<html xmlns="http://www.w3.org/1999/xhtml"
            xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:xbrli="http://www.xbrl.org/2003/instance"
            xmlns:link="http://www.xbrl.org/2003/linkbase" xmlns:xlink="http://www.w3.org/1999/xlink"
            xmlns:iso4217="http://www.xbrl.org/2003/iso4217" xmlns:ex="urn:ex"><body>
            <ix:header><ix:references><link:schemaRef xlink:type="simple" xlink:href="a.xsd"/></ix:references>
            <ix:resources><xbrli:context id="c"><xbrli:entity><xbrli:identifier scheme="s">1</xbrli:identifier></xbrli:entity>
            <xbrli:period><xbrli:instant>2025-12-31</xbrli:instant></xbrli:period></xbrli:context>
            <xbrli:unit id="u"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit></ix:resources></ix:header>
            <ix:nonFraction name="ex:A" contextRef="c" unitRef="u" decimals="0">1</ix:nonFraction>
            <ix:nonFraction name="ex:A" contextRef="c" unitRef="u" decimals="0">2</ix:nonFraction>
            </body></html>"#;
        let validation = validation(html);
        assert!(validation.valid);
        let mut out = Vec::new();
        validation.write_text(&mut out, "a.htm").unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("warning InconsistentDuplicateFacts: ex:A is reported"));
    }

    #[test]
    fn serializes_severity_rule_and_place() {
        let json = serde_json::to_value(validation(HTML)).unwrap();
        assert_eq!(json["valid"], false);
        assert_eq!(json["findings"][0]["severity"], "error");
        assert_eq!(json["findings"][0]["rule"], "EmptyElement");
        assert_eq!(json["findings"][0]["source"]["line"], 3);
        assert!(json["findings"][1].get("source").is_none());
    }
}
