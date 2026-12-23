//! Serialization of the model with the `serde` feature.
#![cfg(feature = "serde")]
#![allow(clippy::unwrap_used, reason = "a test fails loudly on purpose")]

use ixtick_core::Report;

/// A report with a value in every part of the model: a context, a unit, a numeric
/// fact with its Inline XBRL details, a footnote and a relationship to it.
fn report_with(value: &str) -> Report {
    let html = format!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml"
            xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
            xmlns:xbrli="http://www.xbrl.org/2003/instance"
            xmlns:link="http://www.xbrl.org/2003/linkbase"
            xmlns:xlink="http://www.w3.org/1999/xlink"
            xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
            xmlns:us-gaap="http://fasb.org/us-gaap/2025"><body>
          <ix:header>
            <ix:references><link:schemaRef xlink:type="simple" xlink:href="aapl-20260926.xsd"/></ix:references>
            <ix:resources>
              <xbrli:context id="c-1">
                <xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">0000320193</xbrli:identifier></xbrli:entity>
                <xbrli:period><xbrli:instant>2026-09-26</xbrli:instant></xbrli:period>
              </xbrli:context>
              <xbrli:unit id="usd"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
              <ix:relationship fromRefs="f-1" toRefs="n-1" order="2.50"/>
            </ix:resources>
          </ix:header>
          <ix:nonFraction id="f-1" name="us-gaap:Assets" contextRef="c-1" unitRef="usd"
            decimals="-6" scale="0">{value}</ix:nonFraction>
          <ix:footnote id="n-1" xml:lang="en-US">Restated <b>2025</b>.</ix:footnote>
        </body></html>"#
    );
    let report = ixtick_core::read_inline(html.as_bytes()).unwrap();
    assert_eq!(report.findings, []);
    assert_eq!((report.footnotes.len(), report.relationships.len()), (1, 1));
    report
}

#[test]
fn numeric_values_are_serialized_as_exact_strings() {
    let json = serde_json::to_value(report_with("50642000000000.1234567")).unwrap();
    let serialized = json
        .pointer("/facts/0/value/Numeric")
        .and_then(serde_json::Value::as_str);
    assert_eq!(serialized, Some("50642000000000.1234567"));
}

#[test]
fn report_round_trips_through_json() {
    let report = report_with("391035000000");
    let json = serde_json::to_string(&report).unwrap();
    assert_eq!(serde_json::from_str::<Report>(&json).unwrap(), report);
}

#[test]
fn findings_round_trip_through_json() {
    let html = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body/></html>"#;
    let report = ixtick_core::read_inline(html).unwrap();
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(
        json.pointer("/findings/0/rule"),
        Some(&"HeaderAbsent".into())
    );
    assert_eq!(serde_json::from_value::<Report>(json).unwrap(), report);
}

#[test]
fn taxonomy_round_trips_through_json() {
    let source = std::collections::HashMap::from([(
        "file:///f/ex.xsd".to_owned(),
        br#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
            xmlns:xbrli="http://www.xbrl.org/2003/instance" targetNamespace="urn:ex">
          <xs:element name="A" id="ex_A" xbrli:periodType="instant" xbrli:balance="debit"/>
        </xs:schema>"#
            .to_vec(),
    )]);
    let mut report = Report::default();
    report.schema_refs = vec!["ex.xsd".into()];
    let taxonomy = ixtick_core::load_taxonomy(&report, "file:///f/r.htm", &source).unwrap();
    let json = serde_json::to_string(&taxonomy).unwrap();
    assert_eq!(
        serde_json::from_str::<ixtick_core::Taxonomy>(&json).unwrap(),
        taxonomy
    );
}
