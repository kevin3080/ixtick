//! Reads arbitrary text as the resources of an Inline XBRL header, so contexts and
//! units are reached without first having to find a valid document structure.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|resources: &str| {
    let html = format!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml"
            xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
            xmlns:xbrli="http://www.xbrl.org/2003/instance"
            xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
            xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
            xmlns:us-gaap="http://fasb.org/us-gaap/2025"><body>
          <ix:header><ix:resources>{resources}</ix:resources></ix:header>
          <ix:nonFraction name="us-gaap:Assets" contextRef="c-1" unitRef="u-1" decimals="0">1</ix:nonFraction>
        </body></html>"#
    );
    let _ = ixtick_core::read_inline(html.as_bytes());
});
