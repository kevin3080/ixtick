//! Serialization of the model with the `serde` feature.
#![cfg(feature = "serde")]
#![allow(clippy::unwrap_used, reason = "a test fails loudly on purpose")]

use std::str::FromStr;

use ixtick_core::{
    Context, Decimals, Entity, Fact, FactValue, Footnote, InlineSource, Period, PeriodDate, QName,
    Relationship, Report, Unit,
};
use rust_decimal::Decimal;

const GAAP: &str = "http://fasb.org/us-gaap/2025";

fn report_with(value: Decimal) -> Report {
    let date = jiff::civil::date(2026, 9, 26);
    Report {
        schema_refs: vec!["aapl-20260926.xsd".into()],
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
        facts: vec![Fact {
            id: Some("f-1".into()),
            concept: QName::new(GAAP, "Assets").with_prefix("us-gaap"),
            context_ref: "c-1".into(),
            unit_ref: Some("usd".into()),
            value: FactValue::Numeric(value),
            decimals: Some(Decimals::Places(-6)),
            language: None,
            inline: Some(InlineSource {
                scale: Some(6),
                ..InlineSource::default()
            }),
        }],
        footnotes: vec![Footnote {
            id: "n-1".into(),
            role: Footnote::DEFAULT_ROLE.into(),
            language: Some("en-US".into()),
            title: None,
            content: "Restated <b>2025</b>.".into(),
        }],
        relationships: vec![Relationship {
            arcrole: Relationship::FACT_FOOTNOTE.into(),
            link_role: Relationship::DEFAULT_LINK_ROLE.into(),
            from: vec!["f-1".into()],
            to: vec!["n-1".into()],
            order: Some(Decimal::new(250, 2)),
        }],
        warnings: vec![],
        findings: vec![],
    }
}

#[test]
fn numeric_values_are_serialized_as_exact_strings() {
    let value = Decimal::from_str("50642000000000.1234567").unwrap();
    let json = serde_json::to_value(report_with(value)).unwrap();
    let serialized = json
        .pointer("/facts/0/value/Numeric")
        .and_then(serde_json::Value::as_str);
    assert_eq!(serialized, Some("50642000000000.1234567"));
}

#[test]
fn report_round_trips_through_json() {
    let report = report_with(Decimal::from_str("391035000000").unwrap());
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
    let report = Report {
        schema_refs: vec!["ex.xsd".into()],
        ..Report::default()
    };
    let taxonomy = ixtick_core::load_taxonomy(&report, "file:///f/r.htm", &source).unwrap();
    let json = serde_json::to_string(&taxonomy).unwrap();
    assert_eq!(
        serde_json::from_str::<ixtick_core::Taxonomy>(&json).unwrap(),
        taxonomy
    );
}
