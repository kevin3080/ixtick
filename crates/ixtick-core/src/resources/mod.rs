//! Readers for the contexts and units of an XBRL report.
//!
//! These elements have the same XML form in every XBRL format, so all format readers
//! share this module.

mod context;
mod unit;

use quick_xml::events::{BytesStart, Event};

pub(crate) use context::{ContextNotes, read_context};
pub(crate) use unit::read_unit;

use crate::{
    error::{Error, Result},
    model::QName,
    xml::XmlReader,
};

/// An element of segment or scenario content without dimensional meaning, which XBRL
/// 2.1 allows and a format may restrict.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct OtherContent {
    pub(crate) name: QName,
    pub(crate) position: u64,
}

/// Skips the element whose start tag was just read, noting it and each descendant.
fn skip_noting(
    reader: &mut XmlReader<'_>,
    element: &BytesStart<'_>,
    other: &mut Vec<OtherContent>,
) -> Result<()> {
    let depth = reader.depth();
    let mut note = |reader: &XmlReader<'_>, element: &BytesStart<'_>| {
        other.push(OtherContent {
            name: reader.element_name(element),
            position: reader.event_start(),
        });
    };
    note(reader, element);
    loop {
        match reader.next()? {
            Event::Start(descendant) => note(reader, &descendant),
            Event::End(_) if reader.depth() < depth => return Ok(()),
            Event::Eof => return Err(reader.unexpected_eof()),
            _ => {}
        }
    }
}

/// Calls `visit` for each child element of the element whose start tag was just
/// read, then consumes its end tag. `visit` must consume the child entirely.
pub(crate) fn for_each_child<'i>(
    reader: &mut XmlReader<'i>,
    mut visit: impl FnMut(&mut XmlReader<'i>, &BytesStart<'i>) -> Result<()>,
) -> Result<()> {
    let depth = reader.depth();
    loop {
        match reader.next()? {
            Event::Start(child) => visit(reader, &child)?,
            Event::End(_) if reader.depth() < depth => return Ok(()),
            Event::Eof => return Err(reader.unexpected_eof()),
            _ => {}
        }
    }
}

pub(crate) fn missing(reader: &XmlReader<'_>, element: &'static str, child: &'static str) -> Error {
    Error::MissingElement {
        element,
        child,
        position: reader.position(),
    }
}

pub(crate) fn unexpected(
    reader: &XmlReader<'_>,
    element: &'static str,
    child: &BytesStart<'_>,
) -> Error {
    Error::UnexpectedElement {
        element,
        child: child.name().as_ref().to_owned(),
        position: reader.position(),
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;
    use crate::{
        limits::Limits,
        model::{Context, Dimension, Period, PeriodDate, QName, Rule, Unit},
    };

    const NAMESPACES: &str = r#"xmlns:xbrli="http://www.xbrl.org/2003/instance"
        xmlns:xbrldi="http://xbrl.org/2006/xbrldi" xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
        xmlns:us-gaap="http://fasb.org/us-gaap/2025" xmlns:ex="http://example.com""#;

    fn with_reader<T>(xml: &str, read: impl FnOnce(&mut XmlReader<'_>, &BytesStart<'_>) -> T) -> T {
        let document = format!("<root {NAMESPACES}>{xml}</root>");
        let decoded =
            crate::xml::Document::decode(document.as_bytes(), &Limits::default()).unwrap();
        let mut reader = XmlReader::new(&decoded, Limits::default()).unwrap();
        let mut seen = 0;
        loop {
            let Event::Start(start) = reader.next().unwrap() else {
                continue;
            };
            seen += 1;
            if seen == 2 {
                return read(&mut reader, &start);
            }
        }
    }

    fn context(xml: &str) -> Result<Context> {
        with_reader(xml, |reader, start| {
            read_context(reader, start, &mut ContextNotes::default())
        })
    }

    fn unit(xml: &str) -> Result<Unit> {
        with_reader(xml, read_unit)
    }

    const ENTITY: &str = r#"<xbrli:entity>
        <xbrli:identifier scheme="http://www.sec.gov/CIK"> 0000320193 </xbrli:identifier>
    </xbrli:entity>"#;

    #[test]
    fn reads_instant_context() {
        let context = context(&format!(
            r#"<xbrli:context id="c-1">{ENTITY}
                <xbrli:period><xbrli:instant>2026-09-26</xbrli:instant></xbrli:period>
            </xbrli:context>"#
        ))
        .unwrap();
        assert_eq!(context.id, "c-1");
        assert_eq!(context.entity.scheme, "http://www.sec.gov/CIK");
        assert_eq!(context.entity.identifier, "0000320193");
        assert_eq!(
            context.period,
            Period::Instant(PeriodDate::Date(date(2026, 9, 26)))
        );
        assert_eq!(context.scenario, []);
    }

    #[test]
    fn reads_duration_with_date_times_and_forever() {
        let duration = context(&format!(
            r#"<xbrli:context id="d">{ENTITY}<xbrli:period>
                <xbrli:startDate>2025-01-01T00:00:00</xbrli:startDate>
                <xbrli:endDate>2025-12-31</xbrli:endDate>
            </xbrli:period></xbrli:context>"#
        ))
        .unwrap();
        assert_eq!(
            duration.period,
            Period::Duration {
                start: PeriodDate::DateTime(date(2025, 1, 1).at(0, 0, 0, 0)),
                end: PeriodDate::Date(date(2025, 12, 31)),
            }
        );
        let forever = context(&format!(
            r#"<xbrli:context id="f">{ENTITY}<xbrli:period><xbrli:forever/></xbrli:period></xbrli:context>"#
        ))
        .unwrap();
        assert_eq!(forever.period, Period::Forever);
    }

    #[test]
    fn reads_explicit_and_typed_dimensions() {
        let context = context(
            r#"<xbrli:context id="c-2">
                <xbrli:entity>
                    <xbrli:identifier scheme="http://www.sec.gov/CIK">1</xbrli:identifier>
                    <xbrli:segment>
                        <xbrldi:explicitMember dimension="us-gaap:StatementClassOfStockAxis">
                            us-gaap:CommonStockMember
                        </xbrldi:explicitMember>
                        <ex:other>ignored <ex:nested/></ex:other>
                    </xbrli:segment>
                </xbrli:entity>
                <xbrli:period><xbrli:instant>2025-12-31</xbrli:instant></xbrli:period>
                <xbrli:scenario>
                    <xbrldi:typedMember dimension="ex:LoanAxis"><ex:id> A-1 </ex:id></xbrldi:typedMember>
                </xbrli:scenario>
            </xbrli:context>"#,
        )
        .unwrap();
        let gaap = "http://fasb.org/us-gaap/2025";
        assert_eq!(
            context.entity.segment,
            vec![Dimension::Explicit {
                dimension: QName::new(gaap, "StatementClassOfStockAxis"),
                member: QName::new(gaap, "CommonStockMember"),
            }]
        );
        assert_eq!(
            context.scenario,
            vec![Dimension::Typed {
                dimension: QName::new("http://example.com", "LoanAxis"),
                value: "A-1".into(),
            }]
        );
    }

    #[test]
    fn notes_segment_content_without_dimensional_meaning() {
        let mut notes = ContextNotes::default();
        with_reader(
            &format!(
                r#"<xbrli:context id="c"><xbrli:entity>
                    <xbrli:identifier scheme="s">1</xbrli:identifier>
                    <xbrli:segment><ex:other>a <ex:nested/></ex:other></xbrli:segment>
                </xbrli:entity>{}</xbrli:context>"#,
                "<xbrli:period><xbrli:instant>2025-12-31</xbrli:instant></xbrli:period>"
            ),
            |reader, start| read_context(reader, start, &mut notes),
        )
        .unwrap();
        let names: Vec<String> = notes
            .other
            .iter()
            .map(|other| other.name.to_string())
            .collect();
        assert_eq!(names, ["ex:other", "ex:nested"]);
        assert_eq!(notes.findings, []);
    }

    fn context_findings(xml: &str) -> Vec<Rule> {
        let mut notes = ContextNotes::default();
        with_reader(xml, |reader, start| read_context(reader, start, &mut notes)).unwrap();
        notes.findings.iter().map(|finding| finding.rule).collect()
    }

    fn duration(start: &str, end: &str) -> String {
        format!(
            r#"<xbrli:context id="c">{ENTITY}<xbrli:period>
                <xbrli:startDate>{start}</xbrli:startDate><xbrli:endDate>{end}</xbrli:endDate>
            </xbrli:period></xbrli:context>"#
        )
    }

    #[test]
    fn periods_must_end_after_they_start() {
        assert_eq!(context_findings(&duration("2025-01-01", "2025-01-01")), []);
        assert_eq!(
            context_findings(&duration("2025-01-02", "2025-01-01")),
            [Rule::PeriodStartAfterEnd]
        );
        assert_eq!(
            context_findings(&duration("2025-01-01T12:00:00", "2025-01-01T12:00:00")),
            [Rule::PeriodStartAfterEnd]
        );
        assert_eq!(
            context_findings(&duration("2025-01-01T12:00:00", "2025-01-01")),
            []
        );
    }

    #[test]
    fn segments_and_scenarios_must_not_hold_xbrli_elements() {
        let xml = r#"<xbrli:context id="c"><xbrli:entity>
                <xbrli:identifier scheme="s">1</xbrli:identifier>
                <xbrli:segment><ex:a><xbrli:measure>x</xbrli:measure></ex:a></xbrli:segment>
            </xbrli:entity>
            <xbrli:period><xbrli:instant>2025-12-31</xbrli:instant></xbrli:period>
            <xbrli:scenario><xbrli:instant>2025-12-31</xbrli:instant></xbrli:scenario>
        </xbrli:context>"#;
        assert_eq!(
            context_findings(xml),
            [Rule::SegmentXbrliElement, Rule::ScenarioXbrliElement]
        );
    }

    #[test]
    fn rejects_incomplete_or_invalid_contexts() {
        let period = "<xbrli:period><xbrli:instant>2025-12-31</xbrli:instant></xbrli:period>";
        assert!(matches!(
            context(&format!("<xbrli:context>{ENTITY}{period}</xbrli:context>")),
            Err(Error::MissingAttribute {
                attribute: "id",
                ..
            })
        ));
        assert!(matches!(
            context(&format!(
                r#"<xbrli:context id="c">{period}</xbrli:context>"#
            )),
            Err(Error::MissingElement {
                child: "xbrli:entity",
                ..
            })
        ));
        assert!(matches!(
            context(&format!(
                r#"<xbrli:context id="c">{ENTITY}</xbrli:context>"#
            )),
            Err(Error::MissingElement {
                child: "xbrli:period",
                ..
            })
        ));
        assert!(matches!(
            context(&format!(
                r#"<xbrli:context id="c">{ENTITY}{period}<ex:extra/></xbrli:context>"#
            )),
            Err(Error::UnexpectedElement { child, .. }) if child == "ex:extra"
        ));
        assert!(matches!(
            context(
                r#"<xbrli:context id="c"><xbrli:entity><xbrli:segment/></xbrli:entity></xbrli:context>"#
            ),
            Err(Error::MissingElement {
                child: "xbrli:identifier",
                ..
            })
        ));
    }

    #[test]
    fn rejects_invalid_periods() {
        let cases = [
            ("<xbrli:instant>2025-02-30</xbrli:instant>", "invalid date"),
            ("<xbrli:instant>2025-12-31Z</xbrli:instant>", "invalid date"),
            (
                "<xbrli:startDate>2025-01-01</xbrli:startDate>",
                "missing xbrli:endDate",
            ),
            (
                "<xbrli:endDate>2025-01-01</xbrli:endDate>",
                "missing xbrli:startDate",
            ),
            (
                "<xbrli:instant>2025-01-01</xbrli:instant><xbrli:forever/>",
                "exactly one",
            ),
            ("", "exactly one"),
            ("<xbrli:year>2025</xbrli:year>", "unexpected element"),
        ];
        for (period, expected) in cases {
            let error = context(&format!(
                r#"<xbrli:context id="c">{ENTITY}<xbrli:period>{period}</xbrli:period></xbrli:context>"#
            ))
            .unwrap_err();
            assert!(error.to_string().contains(expected), "{period}: {error}");
        }
    }

    #[test]
    fn reads_simple_multiplied_and_divided_units() {
        let usd = unit(
            r#"<xbrli:unit id="usd"><xbrli:measure> iso4217:USD </xbrli:measure></xbrli:unit>"#,
        )
        .unwrap();
        assert_eq!(usd.to_string(), "iso4217:USD");
        let product = unit(
            r#"<xbrli:unit id="p"><xbrli:measure>ex:a</xbrli:measure><xbrli:measure>ex:b</xbrli:measure></xbrli:unit>"#,
        )
        .unwrap();
        assert_eq!(product.to_string(), "ex:a*ex:b");
        let per_share = unit(
            r#"<xbrli:unit id="eps"><xbrli:divide>
                <xbrli:unitNumerator><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unitNumerator>
                <xbrli:unitDenominator><xbrli:measure>xbrli:shares</xbrli:measure></xbrli:unitDenominator>
            </xbrli:divide></xbrli:unit>"#,
        )
        .unwrap();
        assert_eq!(per_share.to_string(), "iso4217:USD/xbrli:shares");
        assert_eq!(
            per_share.denominators,
            vec![QName::new("http://www.xbrl.org/2003/instance", "shares")]
        );
    }

    #[test]
    fn rejects_invalid_units() {
        let numerator =
            "<xbrli:unitNumerator><xbrli:measure>ex:a</xbrli:measure></xbrli:unitNumerator>";
        let denominator =
            "<xbrli:unitDenominator><xbrli:measure>ex:b</xbrli:measure></xbrli:unitDenominator>";
        let cases = [
            ("", "missing xbrli:measure in xbrli:unit"),
            (
                "<xbrli:measure>missing:USD</xbrli:measure>",
                "unbound namespace prefix `missing`",
            ),
            (
                "<xbrli:measure>ex:a</xbrli:measure><xbrli:divide/>",
                "unexpected element xbrli:divide",
            ),
            (
                &format!("<xbrli:divide>{numerator}</xbrli:divide>"),
                "missing xbrli:unitDenominator",
            ),
            (
                &format!("<xbrli:divide>{denominator}</xbrli:divide>"),
                "missing xbrli:unitNumerator",
            ),
            (
                "<xbrli:divide><xbrli:unitNumerator/></xbrli:divide>",
                "missing xbrli:measure in xbrli:unitNumerator",
            ),
            (
                &format!("<xbrli:divide>{numerator}{denominator}<ex:c/></xbrli:divide>"),
                "unexpected element ex:c in xbrli:divide",
            ),
            (
                "<xbrli:divide><xbrli:unitNumerator><ex:c/></xbrli:unitNumerator></xbrli:divide>",
                "unexpected element ex:c in xbrli:unitNumerator",
            ),
        ];
        for (content, expected) in cases {
            let error = unit(&format!(r#"<xbrli:unit id="u">{content}</xbrli:unit>"#)).unwrap_err();
            assert!(error.to_string().contains(expected), "{content}: {error}");
        }
    }
}
