//! Reads elements nested as the input says, on a small stack, and checks the text of the
//! fact around them all: each byte opens an element, closes one or adds text.
#![no_main]

use std::thread;

use ixtick_core::FactValue;
use libfuzzer_sys::fuzz_target;

const FACT: &str = r#"ix:nonNumeric name="ex:A" contextRef="c""#;
const NUMBER: &str = r#"<ix:nonFraction name="ex:N" contextRef="c" unitRef="u" decimals="0"><ix:nonFraction name="ex:N" contextRef="c" unitRef="u" decimals="0">7</ix:nonFraction></ix:nonFraction>"#;

/// Far below the stack that reading 500 nested elements by recursion takes, with room for
/// the larger frames of a build with sanitizers.
const STACK_BYTES: usize = 256 * 1024;
/// Below the default depth limit, with room for the elements around the nested ones.
const MAX_OPEN: usize = 500;

/// The content of a fact built from `data`, and the text it must have.
fn content(data: &[u8]) -> (String, String) {
    let mut markup = String::new();
    let mut text = String::new();
    let mut open: Vec<&str> = Vec::new();
    for (index, byte) in data.iter().enumerate() {
        let shown = !open.contains(&"ix:exclude");
        let start = match byte % 8 {
            0 | 1 => FACT.to_owned(),
            2 => format!(r#"ix:footnote id="n{index}" xml:lang="en""#),
            3 => "ix:exclude".to_owned(),
            4 => "b".to_owned(),
            5 => {
                markup.push_str(NUMBER);
                text.push_str(if shown { "7" } else { "" });
                continue;
            }
            6 => {
                markup.push('x');
                text.push_str(if shown { "x" } else { "" });
                continue;
            }
            _ => {
                if let Some(name) = open.pop() {
                    markup.push_str(&format!("</{name}>"));
                }
                continue;
            }
        };
        if open.len() < MAX_OPEN {
            markup.push_str(&format!("<{start}>"));
            open.push(match byte % 8 {
                0 | 1 => "ix:nonNumeric",
                2 => "ix:footnote",
                3 => "ix:exclude",
                _ => "b",
            });
        }
    }
    while let Some(name) = open.pop() {
        markup.push_str(&format!("</{name}>"));
    }
    (markup, text)
}

fuzz_target!(|data: &[u8]| {
    let (markup, text) = content(data);
    let html = format!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml"
            xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
            xmlns:xbrli="http://www.xbrl.org/2003/instance"
            xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
            xmlns:ex="urn:ex"><body>
          <ix:header><ix:resources>
            <xbrli:context id="c">
              <xbrli:entity><xbrli:identifier scheme="urn:s">1</xbrli:identifier></xbrli:entity>
              <xbrli:period><xbrli:instant>2026-12-31</xbrli:instant></xbrli:period>
            </xbrli:context>
            <xbrli:unit id="u"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
          </ix:resources></ix:header>
          <{FACT}>{markup}</ix:nonNumeric>
        </body></html>"#
    );
    let report = thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(move || ixtick_core::read_inline(html.as_bytes()))
        .expect("the thread starts")
        .join()
        .expect("reading does not panic")
        .expect("the document is valid");
    let value = report.facts.first().map(|fact| &fact.value);
    assert_eq!(value, Some(&FactValue::Text(text)));
});
