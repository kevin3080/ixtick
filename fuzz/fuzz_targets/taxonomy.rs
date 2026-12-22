//! Loads a taxonomy of two documents from arbitrary bytes: the schema the report
//! refers to, and after the first zero byte a linkbase the schema can refer to as
//! `ex_lab.xml`. Then validates a fixed report, whose facts the seeds' concepts and
//! calculation arcs bind, against the taxonomy in every calculation mode, and looks up
//! the label of every labelled concept in the languages of its labels.
#![no_main]

use std::{collections::HashMap, sync::LazyLock};

use ixtick_core::{CalculationMode, Report, Validator};
use libfuzzer_sys::fuzz_target;

const REPORT: &[u8] = br#"<html xmlns="http://www.w3.org/1999/xhtml"
    xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
    xmlns:xbrli="http://www.xbrl.org/2003/instance"
    xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
    xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
    xmlns:ex="urn:ex" xmlns:std="urn:std"><body>
  <ix:header><ix:resources>
    <xbrli:context id="c"><xbrli:entity><xbrli:identifier scheme="urn:s">1</xbrli:identifier>
    </xbrli:entity><xbrli:period><xbrli:instant>2026-12-31</xbrli:instant></xbrli:period></xbrli:context>
    <xbrli:context id="d"><xbrli:entity><xbrli:identifier scheme="urn:s">1</xbrli:identifier>
    <xbrli:segment><xbrldi:explicitMember dimension="ex:Axis">ex:M</xbrldi:explicitMember>
    <xbrldi:typedMember dimension="ex:Typed"><ex:Id>1</ex:Id></xbrldi:typedMember></xbrli:segment>
    </xbrli:entity><xbrli:period><xbrli:instant>2026-12-31</xbrli:instant></xbrli:period></xbrli:context>
    <xbrli:unit id="u"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
  </ix:resources></ix:header>
  <ix:nonFraction name="ex:A" contextRef="c" unitRef="u" decimals="-3">10000</ix:nonFraction>
  <ix:nonFraction name="std:B" contextRef="c" unitRef="u" decimals="0">12345</ix:nonFraction>
  <ix:nonFraction name="ex:A" contextRef="d" unitRef="u" decimals="0">5</ix:nonFraction>
  <ix:nonFraction name="std:B" contextRef="c" unitRef="u" decimals="INF">12345.4</ix:nonFraction>
</body></html>"#;

static FIXED: LazyLock<Report> = LazyLock::new(|| ixtick_core::read_inline(REPORT).unwrap());

fuzz_target!(|input: &[u8]| {
    let (schema, linkbase) = match input.iter().position(|&byte| byte == 0) {
        Some(split) => (&input[..split], &input[split + 1..]),
        None => (input, &[][..]),
    };
    let source = HashMap::from([
        ("file:///t/ex.xsd".to_owned(), schema.to_vec()),
        ("file:///t/ex_lab.xml".to_owned(), linkbase.to_vec()),
    ]);
    if let Ok(taxonomy) = ixtick_core::dts::TaxonomyLoader::new(&source)
        .load(&["ex.xsd".to_owned()], "file:///t/r.htm")
    {
        for mode in [CalculationMode::Calc11, CalculationMode::Xbrl21] {
            let _ = Validator::new()
                .with_calculations(mode)
                .validate(&FIXED, &taxonomy);
        }
        for label in &taxonomy.labels {
            let labeler = taxonomy.labeler(label.language.as_deref());
            let _ = labeler.label(&label.concept, Some(&label.role));
        }
    }
});
