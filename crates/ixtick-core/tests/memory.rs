//! Attacks whose point is how much memory they take: small linkbases whose arcs ask for
//! gigabytes of relationships. The peak is that of the whole process, so they run in one
//! test, alone in its binary. Only Linux tells the peak; elsewhere the attacks still run
//! and check their results.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails loudly on purpose"
)]

use std::fmt::Write as _;

use ixtick_core::{Error, Limit, Result, Taxonomy, TaxonomyLoader};

#[allow(dead_code, reason = "each test binary uses part of the shared helpers")]
mod support;

use support::{BASE, LINKBASE, filing};

/// What the budget for the relationships arcs multiply allows, with as much again for
/// the inputs, the program and what the allocator keeps.
const PEAK_KIB: usize = 96 * 1024;

fn asserts_time() -> bool {
    false
}

/// The most memory this process has had resident, in KiB.
fn peak_kib() -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))?;
    line.split_whitespace().next()?.parse().ok()
}

/// Locators named `label` to `count` elements of the schema, from `m0` on.
fn locators(label: &str, count: usize) -> String {
    let mut locators = String::new();
    for index in 0..count {
        write!(
            locators,
            r#"<link:loc xlink:type="locator" xlink:href="ex.xsd#m{index}" xlink:label="{label}"/>"#
        )
        .unwrap();
    }
    locators
}

fn arc(from: &str, to: &str) -> String {
    format!(
        r#"<link:labelArc xlink:type="arc" xlink:arcrole="urn:a" xlink:from="{from}" xlink:to="{to}"/>"#
    )
}

fn label(text: &str) -> String {
    format!(r#"<link:label xlink:type="resource" xlink:label="b">{text}</link:label>"#)
}

/// Loads a schema of `namespace` with `elements` elements, and a linkbase whose one
/// extended link holds `nodes`, with the default limits.
fn load(namespace: &str, elements: usize, nodes: &str) -> Result<Taxonomy> {
    let mut schema = format!(
        r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:link="http://www.xbrl.org/2003/linkbase" xmlns:xlink="http://www.w3.org/1999/xlink" targetNamespace="{namespace}"><xs:annotation><xs:appinfo><link:linkbaseRef xlink:type="simple" xlink:href="links.xml"/></xs:appinfo></xs:annotation>"#
    );
    for index in 0..elements {
        write!(schema, r#"<xs:element name="E{index}" id="m{index}"/>"#).unwrap();
    }
    schema.push_str("</xs:schema>");
    let links = format!(
        r#"{LINKBASE}<link:labelLink xlink:type="extended" xlink:role="urn:r">{nodes}</link:labelLink></link:linkbase>"#
    );
    let source = filing([("ex.xsd", schema), ("links.xml", links)]);
    TaxonomyLoader::new(&source).load(&["ex.xsd".to_owned()], BASE)
}

/// Checks the peak so far, which `attack` may have raised.
fn check_peak(attack: &str) {
    if let Some(peak) = peak_kib() {
        assert!(peak < PEAK_KIB, "{attack}: peak of {peak} KiB");
        eprintln!("{attack}: peak of {peak} KiB");
    }
}

fn is_rejected(result: &Result<Taxonomy>, attack: &str) {
    assert!(
        matches!(
            result,
            Err(Error::LimitExceeded {
                limit: Limit::MultipliedBytes | Limit::Relationships,
                ..
            })
        ),
        "{attack}: not rejected"
    );
    check_peak(attack);
}

#[test]
fn arcs_that_multiply_their_nodes_take_little_memory() {
    let attack = "locators to one concept";
    let same = r#"<link:loc xlink:type="locator" xlink:href="ex.xsd#m0" xlink:label="a"/>"#;
    let pointer =
        r#"<link:loc xlink:type="locator" xlink:href="ex.xsd#element(m0)" xlink:label="a"/>"#;
    let nodes = format!("{}{pointer}{}", same.repeat(20_000), arc("a", "a"));
    assert_eq!(load("urn:ex", 1, &nodes).unwrap().arcs.len(), 1, "{attack}");
    check_peak(attack);

    let nodes = format!("{}{}", locators("a", 180), arc("a", "a"));
    let taxonomy = load("urn:ex", 180, &nodes).unwrap();
    assert_eq!(taxonomy.arcs.len(), 180 * 180);
    drop(taxonomy);
    check_peak("an arc within the budget");

    let nodes = format!("{}{}", locators("a", 180), arc("a", "a").repeat(1_000));
    is_rejected(&load("urn:ex", 180, &nodes), "many arcs within the budget");

    let nodes = format!("{}{}", locators("a", 20_000), arc("a", "a"));
    is_rejected(&load("urn:ex", 1, &nodes), "an arc between many locators");

    let nodes = format!(
        "{}{}{}",
        locators("a", 20_000),
        label("x").repeat(20_000),
        arc("a", "b")
    );
    is_rejected(
        &load("urn:ex", 1, &nodes),
        "an arc from many locators to many labels",
    );

    let namespace = format!("urn:{}", "x".repeat(60_000));
    let nodes = format!("{}{}", locators("a", 100), arc("a", "a"));
    is_rejected(
        &load(&namespace, 100, &nodes),
        "concepts of a long namespace",
    );

    let text = "x".repeat(1_000_000);
    let nodes = format!("{}{}{}", locators("a", 1_000), label(&text), arc("a", "b"));
    is_rejected(
        &load("urn:ex", 1_000, &nodes),
        "a long label of many concepts",
    );

    let nodes = format!(
        "{}{}{}",
        locators("a", 1),
        label(&text),
        arc("a", "b").repeat(1_000)
    );
    is_rejected(&load("urn:ex", 1, &nodes), "a long label of many arcs");
}
