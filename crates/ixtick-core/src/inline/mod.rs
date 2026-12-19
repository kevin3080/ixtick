//! Reader for Inline XBRL 1.1 documents.

use std::collections::HashSet;

use quick_xml::events::{BytesStart, Event};

use crate::{
    error::{Error, Result},
    limits::{Limit, Limits},
    model::{Report, Warning},
    resources::{for_each_child, read_context, read_unit},
    xml::{
        XmlReader,
        names::{ix, link, xbrli, xlink},
    },
};

/// Reads an Inline XBRL document with the default [`Limits`].
///
/// The document must be well-formed XHTML. Taxonomy schemas it references are
/// recorded in [`Report::schema_refs`] and never downloaded.
///
/// ```
/// let html = br#"<html xmlns="http://www.w3.org/1999/xhtml"
///     xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
///     xmlns:xbrli="http://www.xbrl.org/2003/instance"
///     xmlns:iso4217="http://www.xbrl.org/2003/iso4217"><body>
///   <ix:header><ix:resources>
///     <xbrli:unit id="usd"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
///   </ix:resources></ix:header>
/// </body></html>"#;
///
/// let report = ixtick_core::inline::read(html)?;
/// assert_eq!(report.unit("usd").map(ToString::to_string).as_deref(), Some("iso4217:USD"));
/// # Ok::<(), ixtick_core::Error>(())
/// ```
///
/// # Errors
///
/// Returns an [`Error`] when the document is not well-formed, breaks the XBRL rules
/// for contexts and units, or exceeds a limit.
pub fn read(input: &[u8]) -> Result<Report> {
    read_with_limits(input, Limits::default())
}

/// Reads an Inline XBRL document with custom [`Limits`].
///
/// ```
/// use ixtick_core::{Error, Limit, Limits};
///
/// let limits = Limits { max_document_bytes: 8, ..Limits::default() };
/// let result = ixtick_core::inline::read_with_limits(b"<html></html>", limits);
/// assert!(matches!(result, Err(Error::LimitExceeded { limit: Limit::DocumentBytes, .. })));
/// ```
///
/// # Errors
///
/// See [`read`].
pub fn read_with_limits(input: &[u8], limits: Limits) -> Result<Report> {
    let mut reader = XmlReader::new(input, limits)?;
    let mut builder = ReportBuilder::default();
    loop {
        match reader.next()? {
            Event::Start(start) if reader.is(&start, ix::HEADER) => {
                builder.read_header(&mut reader)?;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(builder.report)
}

#[derive(Default)]
struct ReportBuilder {
    report: Report,
    context_ids: HashSet<String>,
    unit_ids: HashSet<String>,
}

impl ReportBuilder {
    fn read_header(&mut self, reader: &mut XmlReader<'_>) -> Result<()> {
        for_each_child(reader, |reader, child| {
            if reader.is(child, ix::REFERENCES) {
                self.read_references(reader)
            } else if reader.is(child, ix::RESOURCES) {
                self.read_resources(reader)
            } else if reader.is(child, ix::HIDDEN) {
                reader.skip()
            } else {
                self.skip_unsupported(reader, child)
            }
        })
    }

    fn read_references(&mut self, reader: &mut XmlReader<'_>) -> Result<()> {
        for_each_child(reader, |reader, child| {
            if reader.is(child, link::SCHEMA_REF) {
                let href = reader.required_attribute(child, "link:schemaRef", xlink::HREF)?;
                self.report.schema_refs.push(href);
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

    fn document(header: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
            <html xmlns="http://www.w3.org/1999/xhtml"
                xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
                xmlns:xbrli="http://www.xbrl.org/2003/instance"
                xmlns:link="http://www.xbrl.org/2003/linkbase"
                xmlns:xlink="http://www.w3.org/1999/xlink"
                xmlns:iso4217="http://www.xbrl.org/2003/iso4217">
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
        assert_eq!(report.facts, []);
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
        let skipped: Vec<String> = report
            .warnings
            .iter()
            .map(|Warning::UnsupportedElement { element }| element.to_string())
            .collect();
        assert_eq!(skipped, ["link:linkbaseRef", "link:roleRef", "ix:extra"]);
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
    fn documents_without_header_produce_an_empty_report() {
        assert_eq!(read(document("").as_bytes()).unwrap(), Report::default());
    }
}
