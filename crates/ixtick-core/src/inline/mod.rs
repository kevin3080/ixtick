//! Reader for Inline XBRL 1.1 documents.

mod content;
mod continuation;
mod non_fraction;
mod non_numeric;
mod number;

use std::collections::HashSet;

use quick_xml::events::{BytesStart, Event};

use crate::{
    error::{Error, Result},
    limits::{Limit, Limits},
    model::{Fact, Report, Warning},
    resources::{for_each_child, read_context, read_unit},
    transform::TransformRegistry,
    xml::{
        XmlReader,
        names::{self, ix, link, xbrli, xlink},
    },
};

/// Reads Inline XBRL 1.1 documents.
///
/// The reader applies the format transformations of the registry it is given; the
/// facade's [`transforms`](crate::transforms) returns every transformation available.
/// Taxonomy schemas a document references are recorded in [`Report::schema_refs`]
/// and never downloaded.
///
/// ```
/// use ixtick_core::{FactValue, inline::Reader, transform::TransformRegistry};
/// use rust_decimal::Decimal;
///
/// let html = br#"<html xmlns="http://www.w3.org/1999/xhtml"
///     xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
///     xmlns:ixt="http://www.xbrl.org/inlineXBRL/transformation/2020-02-12"
///     xmlns:xbrli="http://www.xbrl.org/2003/instance"
///     xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
///     xmlns:us-gaap="http://fasb.org/us-gaap/2025"><body>
///   <ix:header><ix:resources>
///     <xbrli:context id="c-1">
///       <xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">1</xbrli:identifier></xbrli:entity>
///       <xbrli:period><xbrli:instant>2026-09-26</xbrli:instant></xbrli:period>
///     </xbrli:context>
///     <xbrli:unit id="usd"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
///   </ix:resources></ix:header>
///   <p>Total assets: $<ix:nonFraction name="us-gaap:Assets" contextRef="c-1" unitRef="usd"
///     decimals="-6" scale="6" format="ixt:num-dot-decimal">359,241</ix:nonFraction> million</p>
/// </body></html>"#;
///
/// let report = Reader::new(TransformRegistry::xbrl_international()).read(html)?;
/// assert_eq!(report.facts.first().unwrap().value, FactValue::Numeric(Decimal::new(359_241_000_000, 0)));
/// # Ok::<(), ixtick_core::Error>(())
/// ```
#[derive(Debug, Default)]
pub struct Reader {
    transforms: TransformRegistry,
    limits: Limits,
    target: Option<String>,
}

impl Reader {
    /// A reader applying `transforms`, with the default [`Limits`].
    #[must_use]
    pub fn new(transforms: TransformRegistry) -> Self {
        Self {
            transforms,
            limits: Limits::default(),
            target: None,
        }
    }

    /// Replaces the [`Limits`] applied to each document.
    ///
    /// ```
    /// use ixtick_core::{Error, Limit, Limits, inline::Reader};
    ///
    /// let reader = Reader::default().with_limits(Limits { max_document_bytes: 8, ..Limits::default() });
    /// let result = reader.read(b"<html></html>");
    /// assert!(matches!(result, Err(Error::LimitExceeded { limit: Limit::DocumentBytes, .. })));
    /// ```
    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Reads the report of a target document instead of the default one.
    ///
    /// Facts and references with a `target` attribute belong to the target document of
    /// that name, and the others to the default target document. Each is a report of
    /// its own: facts of the other target documents are left out with a
    /// [`Warning::OtherTarget`].
    ///
    /// ```
    /// use ixtick_core::{Warning, inline::Reader};
    ///
    /// let html = br#"<html xmlns="http://www.w3.org/1999/xhtml"
    ///     xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
    ///     xmlns:xbrli="http://www.xbrl.org/2003/instance"
    ///     xmlns:dei="http://xbrl.sec.gov/dei/2025"><body>
    ///   <ix:header><ix:resources>
    ///     <xbrli:context id="c-1">
    ///       <xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">1</xbrli:identifier></xbrli:entity>
    ///       <xbrli:period><xbrli:instant>2026-09-26</xbrli:instant></xbrli:period>
    ///     </xbrli:context>
    ///   </ix:resources></ix:header>
    ///   <ix:nonNumeric name="dei:EntityRegistrantName" contextRef="c-1">Example</ix:nonNumeric>
    ///   <ix:nonNumeric name="dei:DocumentType" contextRef="c-1" target="notes">10-K</ix:nonNumeric>
    /// </body></html>"#;
    ///
    /// let default = Reader::default().read(html)?;
    /// assert_eq!(default.facts.len(), 1);
    /// assert_eq!(default.warnings, [Warning::OtherTarget { target: Some("notes".into()), facts: 1 }]);
    ///
    /// let notes = Reader::default().with_target("notes").read(html)?;
    /// assert_eq!(notes.facts.first().unwrap().concept.local_name(), "DocumentType");
    /// # Ok::<(), ixtick_core::Error>(())
    /// ```
    #[must_use]
    pub fn with_target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }

    /// Reads one Inline XBRL document, which must be well-formed XHTML.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] when the document is not well-formed, breaks the Inline
    /// XBRL or XBRL rules, uses a format the registry does not know, or exceeds a limit.
    pub fn read(&self, input: &[u8]) -> Result<Report> {
        let mut reader = XmlReader::new(input, self.limits)?;
        let mut builder = ReportBuilder::new(&self.transforms, self.limits, self.target.as_deref());
        builder.read_body(&mut reader, false)?;
        builder.finish()
    }
}

struct ReportBuilder<'t> {
    transforms: &'t TransformRegistry,
    limits: Limits,
    target: Option<&'t str>,
    fact_targets: Vec<Option<String>>,
    report: Report,
    context_ids: HashSet<String>,
    unit_ids: HashSet<String>,
    element_ids: HashSet<String>,
    fact_positions: Vec<u64>,
    text_facts: Vec<non_numeric::TextFact>,
    continuations: Vec<non_numeric::Continuation>,
    footnotes: Vec<non_numeric::Chain>,
    holder_ancestors: Vec<Vec<usize>>,
    open_holders: Vec<usize>,
}

impl<'t> ReportBuilder<'t> {
    fn new(transforms: &'t TransformRegistry, limits: Limits, target: Option<&'t str>) -> Self {
        Self {
            transforms,
            limits,
            target,
            fact_targets: Vec::new(),
            report: Report::default(),
            context_ids: HashSet::new(),
            unit_ids: HashSet::new(),
            element_ids: HashSet::new(),
            fact_positions: Vec::new(),
            text_facts: Vec::new(),
            continuations: Vec::new(),
            footnotes: Vec::new(),
            holder_ancestors: Vec::new(),
            open_holders: Vec::new(),
        }
    }

    /// Reads elements until the end of the element whose start tag was just read, or
    /// until the end of the document when called before the root element.
    fn read_body(&mut self, reader: &mut XmlReader<'_>, hidden: bool) -> Result<()> {
        let depth = reader.depth();
        loop {
            match reader.next()? {
                Event::Start(start) => self.read_element(reader, &start, hidden)?,
                Event::End(_) if reader.depth() < depth => return Ok(()),
                Event::Eof if depth == 0 => return Ok(()),
                Event::Eof => return Err(reader.unexpected_eof()),
                _ => {}
            }
        }
    }

    fn read_element(
        &mut self,
        reader: &mut XmlReader<'_>,
        start: &BytesStart<'_>,
        hidden: bool,
    ) -> Result<()> {
        if reader.is(start, ix::HEADER) {
            self.read_header(reader)
        } else if reader.is(start, ix::NON_FRACTION) {
            self.read_non_fraction(reader, start, hidden).map(drop)
        } else if reader.is(start, ix::NON_NUMERIC) {
            self.read_non_numeric(reader, start, hidden).map(drop)
        } else if reader.is(start, ix::CONTINUATION) {
            self.read_continuation(reader, start, hidden).map(drop)
        } else if reader.is(start, ix::FOOTNOTE) {
            self.read_footnote(reader, start, hidden).map(drop)
        } else if reader.is(start, ix::EXCLUDE) {
            Err(Error::InvalidContent {
                element: "ix:exclude",
                reason: "it must be inside ix:nonNumeric, ix:continuation or ix:footnote",
                position: reader.position(),
            })
        } else if reader.is(start, ix::FRACTION) {
            self.skip_unsupported(reader, start)
        } else if reader.is(start, ix::TUPLE) {
            let element = reader.element_name(start);
            self.report
                .warnings
                .push(Warning::UnsupportedElement { element });
            Ok(())
        } else {
            Ok(())
        }
    }

    fn read_header(&mut self, reader: &mut XmlReader<'_>) -> Result<()> {
        for_each_child(reader, |reader, child| {
            if reader.is(child, ix::REFERENCES) {
                self.read_references(reader, child)
            } else if reader.is(child, ix::RESOURCES) {
                self.read_resources(reader)
            } else if reader.is(child, ix::HIDDEN) {
                self.read_body(reader, true)
            } else {
                self.skip_unsupported(reader, child)
            }
        })
    }
    fn read_references(
        &mut self,
        reader: &mut XmlReader<'_>,
        start: &BytesStart<'_>,
    ) -> Result<()> {
        let selected = reader.token_attribute(start, names::TARGET)?.as_deref() == self.target;
        for_each_child(reader, |reader, child| {
            if reader.is(child, link::SCHEMA_REF) {
                let href = reader.required_attribute(child, "link:schemaRef", xlink::HREF)?;
                if selected {
                    self.report.schema_refs.push(href);
                }
                reader.skip()
            } else {
                self.skip_unsupported(reader, child)
            }
        })
    }

    fn read_resources(&mut self, reader: &mut XmlReader<'_>) -> Result<()> {
        for_each_child(reader, |reader, child| {
            if reader.is(child, xbrli::CONTEXT) {
                let context = read_context(reader, child)?;
                register(reader, &mut self.context_ids, &context.id, Limit::Contexts)?;
                self.report.contexts.push(context);
                Ok(())
            } else if reader.is(child, xbrli::UNIT) {
                let unit = read_unit(reader, child)?;
                register(reader, &mut self.unit_ids, &unit.id, Limit::Units)?;
                self.report.units.push(unit);
                Ok(())
            } else {
                self.skip_unsupported(reader, child)
            }
        })
    }

    fn skip_unsupported(
        &mut self,
        reader: &mut XmlReader<'_>,
        child: &BytesStart<'_>,
    ) -> Result<()> {
        let element = reader.element_name(child);
        self.report
            .warnings
            .push(Warning::UnsupportedElement { element });
        reader.skip()
    }

    /// Adds a fact whose value is set once its content is read, which keeps facts in
    /// the order their start tags appear, nested facts after the fact around them.
    fn begin_fact(
        &mut self,
        reader: &XmlReader<'_>,
        start: &BytesStart<'_>,
        fact: Fact,
        position: u64,
    ) -> Result<usize> {
        if let Some(id) = &fact.id {
            self.register_element_id(reader, id)?;
        }
        reader
            .limits()
            .check(Limit::Facts, self.report.facts.len() + 1)?;
        self.fact_targets
            .push(reader.token_attribute(start, names::TARGET)?);
        self.report.facts.push(fact);
        self.fact_positions.push(position);
        Ok(self.report.facts.len() - 1)
    }

    /// Registers the identifier of a fact, continuation or footnote, which must be
    /// unique among them.
    fn register_element_id(&mut self, reader: &XmlReader<'_>, id: &str) -> Result<()> {
        register(reader, &mut self.element_ids, id, Limit::Facts)
    }

    /// Resolves continuation chains and checks that every fact refers to a context and
    /// unit of the report, all of which may come after the facts that use them.
    fn finish(mut self) -> Result<Report> {
        self.resolve_text_facts()?;
        for (fact, &position) in self.report.facts.iter().zip(&self.fact_positions) {
            if !self.context_ids.contains(&fact.context_ref) {
                return Err(Error::UnknownContext {
                    id: fact.context_ref.clone(),
                    position,
                });
            }
            if let Some(unit_ref) = &fact.unit_ref
                && !self.unit_ids.contains(unit_ref)
            {
                return Err(Error::UnknownUnit {
                    id: unit_ref.clone(),
                    position,
                });
            }
        }
        self.keep_target_facts();
        Ok(self.report)
    }

    /// Leaves out the facts of other target documents, once every fact has been
    /// checked, with one warning per target document.
    fn keep_target_facts(&mut self) {
        let mut others: Vec<(Option<String>, usize)> = Vec::new();
        let mut targets = std::mem::take(&mut self.fact_targets).into_iter();
        self.report.facts.retain(|_| {
            let target = targets.next().flatten();
            if target.as_deref() == self.target {
                return true;
            }
            match others.iter_mut().find(|(other, _)| *other == target) {
                Some((_, count)) => *count += 1,
                None => others.push((target, 1)),
            }
            false
        });
        self.report.warnings.extend(
            others
                .into_iter()
                .map(|(target, facts)| Warning::OtherTarget { target, facts }),
        );
    }
}

fn register(
    reader: &XmlReader<'_>,
    ids: &mut HashSet<String>,
    id: &str,
    limit: Limit,
) -> Result<()> {
    if !ids.insert(id.to_owned()) {
        return Err(Error::DuplicateId {
            id: id.to_owned(),
            position: reader.position(),
        });
    }
    reader.limits().check(limit, ids.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::QName;

    fn read(input: &[u8]) -> Result<Report> {
        Reader::new(TransformRegistry::xbrl_international()).read(input)
    }

    fn read_with_limits(input: &[u8], limits: Limits) -> Result<Report> {
        Reader::default().with_limits(limits).read(input)
    }

    fn document(header: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
            <html xmlns="http://www.w3.org/1999/xhtml"
                xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
                xmlns:xbrli="http://www.xbrl.org/2003/instance"
                xmlns:link="http://www.xbrl.org/2003/linkbase"
                xmlns:xlink="http://www.w3.org/1999/xlink"
                xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
                xmlns:dei="http://xbrl.sec.gov/dei/2025">
            <head><title>10-K</title></head>
            <body><div style="display:none">{header}</div><p>Body &#160;text</p></body>
            </html>"#
        )
    }

    const CONTEXT: &str = r#"<xbrli:context id="c-1">
        <xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">1</xbrli:identifier></xbrli:entity>
        <xbrli:period><xbrli:instant>2025-12-31</xbrli:instant></xbrli:period>
    </xbrli:context>"#;

    const UNIT: &str =
        r#"<xbrli:unit id="usd"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>"#;

    #[test]
    fn reads_references_contexts_and_units() {
        let html = document(&format!(
            r#"<ix:header>
                <ix:hidden><ix:nonNumeric name="dei:X" contextRef="c-1">x</ix:nonNumeric></ix:hidden>
                <ix:references><link:schemaRef xlink:type="simple" xlink:href="aapl-20260926.xsd"/></ix:references>
                <ix:resources>{CONTEXT}{UNIT}</ix:resources>
            </ix:header>"#
        ));
        let report = read(html.as_bytes()).unwrap();
        assert_eq!(report.schema_refs, vec!["aapl-20260926.xsd".to_owned()]);
        assert_eq!(report.contexts.len(), 1);
        assert!(report.context("c-1").is_some());
        assert!(report.unit("usd").is_some());
        assert_eq!(report.facts.len(), 1);
        assert_eq!(report.facts.first().unwrap().value.as_text(), Some("x"));
        assert_eq!(report.warnings, []);
    }

    #[test]
    fn warns_about_unsupported_header_elements() {
        let html = document(
            r#"<ix:header>
                <ix:references><link:linkbaseRef xlink:href="x.xml"/></ix:references>
                <ix:resources><link:roleRef roleURI="urn:role"/></ix:resources>
                <ix:extra/>
            </ix:header>"#,
        );
        let report = read(html.as_bytes()).unwrap();
        let skipped: Vec<String> = report.warnings.iter().map(ToString::to_string).collect();
        assert_eq!(
            skipped,
            [
                "unsupported element link:linkbaseRef was skipped",
                "unsupported element link:roleRef was skipped",
                "unsupported element ix:extra was skipped"
            ]
        );
        assert_eq!(
            report.warnings.first(),
            Some(&Warning::UnsupportedElement {
                element: QName::new("http://www.xbrl.org/2003/linkbase", "linkbaseRef")
            })
        );
    }

    #[test]
    fn rejects_duplicate_identifiers() {
        for resources in [format!("{CONTEXT}{CONTEXT}"), format!("{UNIT}{UNIT}")] {
            let html = document(&format!(
                "<ix:header><ix:resources>{resources}</ix:resources></ix:header>"
            ));
            assert!(matches!(
                read(html.as_bytes()),
                Err(Error::DuplicateId { .. })
            ));
        }
    }

    #[test]
    fn enforces_context_and_unit_limits() {
        let html = document(&format!(
            "<ix:header><ix:resources>{CONTEXT}{UNIT}</ix:resources></ix:header>"
        ));
        for (limits, limit) in [
            (
                Limits {
                    max_contexts: 0,
                    ..Limits::default()
                },
                Limit::Contexts,
            ),
            (
                Limits {
                    max_units: 0,
                    ..Limits::default()
                },
                Limit::Units,
            ),
        ] {
            assert!(matches!(
                read_with_limits(html.as_bytes(), limits),
                Err(Error::LimitExceeded { limit: actual, .. }) if actual == limit
            ));
        }
    }

    #[test]
    fn requires_schema_ref_href() {
        let html =
            document("<ix:header><ix:references><link:schemaRef/></ix:references></ix:header>");
        assert!(matches!(
            read(html.as_bytes()),
            Err(Error::MissingAttribute {
                element: "link:schemaRef",
                attribute: "href",
                ..
            })
        ));
    }

    #[test]
    fn rejects_html_entities_that_are_not_xml() {
        let html = document("<ix:header/>").replace("&#160;", "&nbsp;");
        assert!(matches!(read(html.as_bytes()), Err(Error::Xml { .. })));
    }

    #[test]
    fn facts_record_their_source() {
        let html = document(&format!(
            r#"<ix:header><ix:resources>{CONTEXT}{UNIT}</ix:resources></ix:header>
            <p><ix:nonFraction name="dei:N" contextRef="c-1" unitRef="usd" decimals="0" scale="3">1.5</ix:nonFraction>
            <ix:nonNumeric name="dei:T" contextRef="c-1">plain</ix:nonNumeric></p>"#
        ));
        let report = read(html.as_bytes()).unwrap();
        let sources: Vec<_> = report
            .facts
            .iter()
            .map(|fact| fact.inline.clone().unwrap())
            .collect();
        for source in &sources {
            let offset = usize::try_from(source.offset).unwrap();
            assert!(html.get(offset..).unwrap().starts_with("<ix:non"));
        }
        assert_eq!(
            sources
                .iter()
                .map(|source| source.displayed.as_deref())
                .collect::<Vec<_>>(),
            [Some("1.5"), None]
        );
    }

    fn targeted_document() -> String {
        document(&format!(
            r#"<ix:header>
            <ix:references><link:schemaRef xlink:type="simple" xlink:href="main.xsd"/></ix:references>
            <ix:references target="notes"><link:schemaRef xlink:type="simple" xlink:href="notes.xsd"/></ix:references>
            <ix:resources>{CONTEXT}</ix:resources></ix:header>
            <ix:nonNumeric name="dei:A" contextRef="c-1">a</ix:nonNumeric>
            <ix:nonNumeric name="dei:B" contextRef="c-1" target=" notes ">b</ix:nonNumeric>
            <ix:nonNumeric name="dei:C" contextRef="c-1" target="notes">c</ix:nonNumeric>
            <ix:nonNumeric name="dei:D" contextRef="c-1" target="other">d</ix:nonNumeric>"#
        ))
    }

    fn local_names(report: &Report) -> Vec<&str> {
        report
            .facts
            .iter()
            .map(|fact| fact.concept.local_name())
            .collect()
    }

    #[test]
    fn reads_the_default_target_document() {
        let report = read(targeted_document().as_bytes()).unwrap();
        assert_eq!(local_names(&report), ["A"]);
        assert_eq!(report.schema_refs, ["main.xsd"]);
        assert_eq!(
            report.warnings,
            [
                Warning::OtherTarget {
                    target: Some("notes".to_owned()),
                    facts: 2
                },
                Warning::OtherTarget {
                    target: Some("other".to_owned()),
                    facts: 1
                },
            ]
        );
    }

    #[test]
    fn reads_a_named_target_document() {
        let report = Reader::default()
            .with_target("notes")
            .read(targeted_document().as_bytes())
            .unwrap();
        assert_eq!(local_names(&report), ["B", "C"]);
        assert_eq!(report.schema_refs, ["notes.xsd"]);
        assert_eq!(
            report.warnings,
            [
                Warning::OtherTarget {
                    target: None,
                    facts: 1
                },
                Warning::OtherTarget {
                    target: Some("other".to_owned()),
                    facts: 1
                },
            ]
        );
    }

    #[test]
    fn facts_of_other_targets_are_still_checked() {
        let html = document(&format!(
            r#"<ix:header><ix:resources>{CONTEXT}</ix:resources></ix:header>
            <ix:nonNumeric name="dei:A" contextRef="missing" target="notes">a</ix:nonNumeric>"#
        ));
        assert!(matches!(
            read(html.as_bytes()),
            Err(Error::UnknownContext { .. })
        ));
    }

    #[test]
    fn documents_without_header_produce_an_empty_report() {
        assert_eq!(read(document("").as_bytes()).unwrap(), Report::default());
    }
}
