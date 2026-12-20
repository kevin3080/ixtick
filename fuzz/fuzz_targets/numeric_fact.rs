//! Reads arbitrary text as the content of a numeric fact, with a format and scale
//! chosen by the first two bytes, and checks that a value is never rounded.
#![no_main]

use ixtick_core::FactValue;
use libfuzzer_sys::fuzz_target;

const FORMATS: [&str; 8] = [
    "",
    r#" format="ixt:num-dot-decimal""#,
    r#" format="ixt:num-comma-decimal""#,
    r#" format="ixt:num-unit-decimal""#,
    r#" format="ixt:fixed-zero""#,
    r#" format="ixt:num-dot-decimal-apos""#,
    r#" format="ixt-sec:numwordsen""#,
    r#" format="ixt-sec:durwordsen""#,
];

fuzz_target!(|data: &[u8]| {
    let [format, scale, content @ ..] = data else {
        return;
    };
    let Ok(content) = std::str::from_utf8(content) else {
        return;
    };
    let format = FORMATS[usize::from(*format) % FORMATS.len()];
    let scale = i8::from_ne_bytes([*scale]);
    let html = format!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml"
            xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
            xmlns:ixt="http://www.xbrl.org/inlineXBRL/transformation/2022-02-16"
            xmlns:ixt-sec="http://www.sec.gov/inlineXBRL/transformation/2015-08-31"
            xmlns:xbrli="http://www.xbrl.org/2003/instance"
            xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
            xmlns:us-gaap="http://fasb.org/us-gaap/2025"><body>
          <ix:header><ix:resources>
            <xbrli:context id="c-1">
              <xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">1</xbrli:identifier></xbrli:entity>
              <xbrli:period><xbrli:instant>2026-09-26</xbrli:instant></xbrli:period>
            </xbrli:context>
            <xbrli:unit id="u-1"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
          </ix:resources></ix:header>
          <ix:nonFraction name="us-gaap:Assets" contextRef="c-1" unitRef="u-1" decimals="0" scale="{scale}"{format}>{content}</ix:nonFraction>
        </body></html>"#
    );
    let Ok(report) = ixtick_core::read_inline(html.as_bytes()) else {
        return;
    };
    for fact in &report.facts {
        if let FactValue::Numeric(number) = fact.value {
            assert_eq!(
                number,
                number.normalize(),
                "values are kept in canonical form"
            );
        }
    }
});
