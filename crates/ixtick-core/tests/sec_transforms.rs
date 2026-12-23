//! Runs the SEC transformation test cases shipped with the EDGAR plugin for Arelle.
//! See `scripts/README.md` to install the plugin; without it the test is skipped.
#![cfg(feature = "sec")]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly on purpose"
)]

use std::{collections::BTreeMap, fs, path::Path};

use ixtick_core::{QName, TransformError, transform::TransformRegistry};
use quick_xml::{
    Reader, XmlVersion,
    events::{BytesStart, Event},
};

const TESTS: &str = "../../scripts/.vendor/EDGAR/transform/conf/tests.xml";

struct Variation {
    transform: String,
    input: String,
    output: String,
    valid: bool,
}

fn variations(xml: &str) -> Vec<Variation> {
    let mut reader = Reader::from_str(xml);
    let mut transform = String::new();
    let mut variations = Vec::new();
    loop {
        match reader.read_event().unwrap() {
            Event::Start(element) | Event::Empty(element) => {
                let attribute = |name: &str| attribute(&element, name);
                match element.local_name().as_ref() {
                    "transform" => transform = attribute("name"),
                    "variation" => variations.push(Variation {
                        transform: transform.clone(),
                        input: attribute("input"),
                        output: attribute("output"),
                        valid: attribute("result") == "valid",
                    }),
                    _ => {}
                }
            }
            Event::Eof => return variations,
            _ => {}
        }
    }
}

fn attribute(element: &BytesStart<'_>, name: &str) -> String {
    element
        .try_get_attribute(name)
        .unwrap()
        .map_or_else(String::new, |value| {
            value
                .normalized_value(XmlVersion::Implicit1_0)
                .unwrap()
                .into_owned()
        })
}

#[test]
fn sec_test_cases_pass() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(TESTS);
    let Ok(xml) = fs::read_to_string(&path) else {
        eprintln!("skipped: {} not found", path.display());
        return;
    };
    let sec = ixtick_core::regulator::find("sec").unwrap();
    let [namespace] = sec.transform_namespaces() else {
        panic!("the SEC defines one namespace of transformations");
    };
    let mut registry = TransformRegistry::new();
    sec.register_transforms(&mut registry);
    let mut passed = BTreeMap::<String, usize>::new();
    let mut unregistered = BTreeMap::<String, usize>::new();
    let mut failures = Vec::new();
    for variation in variations(&xml) {
        let local_name = variation.transform.trim_start_matches("ixt-sec:");
        let name = QName::new(*namespace, local_name);
        let result = registry.apply(&name, &variation.input);
        let ok = match (&result, variation.valid) {
            (Err(TransformError::Unknown { .. }), _) => {
                *unregistered.entry(local_name.to_owned()).or_default() += 1;
                continue;
            }
            (Ok(output), true) => *output == variation.output,
            (Err(_), false) => true,
            _ => false,
        };
        if ok {
            *passed.entry(local_name.to_owned()).or_default() += 1;
        } else {
            failures.push(format!(
                "{local_name}({:?}) = {result:?}, expected {:?}",
                variation.input, variation.output
            ));
        }
    }
    eprintln!("passed: {passed:?}");
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(unregistered.is_empty(), "not registered: {unregistered:?}");
}
