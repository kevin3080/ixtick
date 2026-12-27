//! Attacks whose point is how much memory they take: small inputs that ask for gigabytes,
//! because an arc multiplies its nodes or because every fact, concept or arc repeats one
//! long text. The peak is that of the whole process, so they run in one test, alone in its
//! binary. Only Linux tells the peak; elsewhere the attacks still run and check their
//! results.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails loudly on purpose"
)]

use std::fmt::Write as _;

use ixtick_core::{Error, Limit, Limits, Profile, Report, Result, Taxonomy, TaxonomyLoader};

#[allow(dead_code, reason = "each test binary uses part of the shared helpers")]
mod support;

use support::{BASE, LINKBASE, SET_HEAD, filing};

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

/// A schema of `namespace` that refers to the linkbase `links.xml`, holding `body`.
fn schema(namespace: &str, body: &str) -> String {
    format!(
        r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xbrldt="http://xbrl.org/2005/xbrldt" xmlns:link="http://www.xbrl.org/2003/linkbase" xmlns:xlink="http://www.w3.org/1999/xlink" targetNamespace="{namespace}"><xs:annotation><xs:appinfo><link:linkbaseRef xlink:type="simple" xlink:href="links.xml"/></xs:appinfo></xs:annotation>{body}</xs:schema>"#
    )
}

/// The declarations of `count` elements, from `m0` on.
fn elements(count: usize) -> String {
    let mut elements = String::new();
    for index in 0..count {
        write!(elements, r#"<xs:element name="E{index}" id="m{index}"/>"#).unwrap();
    }
    elements
}

/// A linkbase whose one extended link, of `role`, holds `nodes`.
fn linkbase(role: &str, nodes: &str) -> String {
    format!(
        r#"{LINKBASE}<link:labelLink xlink:type="extended" xlink:role="{role}">{nodes}</link:labelLink></link:linkbase>"#
    )
}

fn load_documents(schema: String, linkbase: String) -> Result<Taxonomy> {
    let source = filing([("ex.xsd", schema), ("links.xml", linkbase)]);
    TaxonomyLoader::new(&source).load(&["ex.xsd".to_owned()], BASE)
}

/// Loads a schema of `namespace` with `count` elements, and a linkbase whose one
/// extended link holds `nodes`, with the default limits.
fn load(namespace: &str, count: usize, nodes: &str) -> Result<Taxonomy> {
    load_documents(
        schema(namespace, &elements(count)),
        linkbase("urn:r", nodes),
    )
}

/// Checks the peak so far, which `attack` may have raised.
fn check_peak(attack: &str) {
    if let Some(peak) = peak_kib() {
        assert!(peak < PEAK_KIB, "{attack}: peak of {peak} KiB");
        eprintln!("{attack}: peak of {peak} KiB");
    }
}

fn assert_rejected(result: &Result<Taxonomy>, attack: &str) {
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

fn arcs_that_multiply_their_nodes() {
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
    assert_rejected(&load("urn:ex", 180, &nodes), "many arcs within the budget");

    let nodes = format!("{}{}", locators("a", 20_000), arc("a", "a"));
    assert_rejected(&load("urn:ex", 1, &nodes), "an arc between many locators");

    let nodes = format!(
        "{}{}{}",
        locators("a", 20_000),
        label("x").repeat(20_000),
        arc("a", "b")
    );
    assert_rejected(
        &load("urn:ex", 1, &nodes),
        "an arc from many locators to many labels",
    );

    let text = "x".repeat(1_000_000);
    let nodes = format!("{}{}{}", locators("a", 1_000), label(&text), arc("a", "b"));
    assert_rejected(
        &load("urn:ex", 1_000, &nodes),
        "a long label of many concepts",
    );

    let nodes = format!(
        "{}{}{}",
        locators("a", 1),
        label(&text),
        arc("a", "b").repeat(1_000)
    );
    assert_rejected(&load("urn:ex", 1, &nodes), "a long label of many arcs");
}

/// How many facts, concepts or arcs repeat a text.
const REPEATED: usize = 5_000;
/// The length of the text repeated, near the longest attribute allowed.
const LONG: usize = 60_000;

/// Loads a taxonomy that repeats a long text and has `arcs` arcs and `labels` labels.
fn check_loaded(attack: &str, schema: String, linkbase: String, [arcs, labels]: [usize; 2]) {
    let taxonomy = load_documents(schema, linkbase).unwrap();
    let found = [taxonomy.arcs.len(), taxonomy.labels.len()];
    assert_eq!(found, [arcs, labels], "{attack}");
    check_peak(attack);
}

fn texts_repeated_by_a_taxonomy() {
    let long = "x".repeat(LONG);
    let namespace = format!("urn:{long}");
    let two = elements(2);
    let ends = |to: &str| {
        let from = r#"<link:loc xlink:type="locator" xlink:href="ex.xsd#m0" xlink:label="a"/>"#;
        format!(r#"{from}<link:loc xlink:type="locator" xlink:href="{to}" xlink:label="b"/>"#)
    };
    let arcs = arc("a", "b").repeat(REPEATED);
    let related = format!("{}{arcs}", ends("ex.xsd#m1"));
    let one_per_arc = [REPEATED, 0];

    let links = linkbase(&long, &related);
    check_loaded(
        "the role of a link per arc",
        schema("urn:ex", &two),
        links,
        one_per_arc,
    );

    let links = linkbase("urn:r", &related);
    let named = schema(&namespace, &two);
    check_loaded(
        "the namespace of a concept per arc",
        named,
        links,
        one_per_arc,
    );

    let links = linkbase("urn:r", &related);
    let named = format!(r#"<xs:element name="{long}" id="m0"/><xs:element name="B" id="m1"/>"#);
    check_loaded(
        "the name of a concept per arc",
        schema("urn:ex", &named),
        links,
        one_per_arc,
    );

    let imported = |namespace: &str| {
        let import = format!(r#"<xs:import namespace="{namespace}" schemaLocation="o.xsd"/>"#);
        schema("urn:ex", &format!("{import}{two}"))
    };
    let links = linkbase(
        "urn:r",
        &format!("{}{arcs}", ends(&format!("o.xsd#o_{long}"))),
    );
    check_loaded(
        "the fragment of a locator per arc",
        imported("urn:o"),
        links,
        one_per_arc,
    );

    let links = linkbase("urn:r", &format!("{}{arcs}", ends("o.xsd#o_B")));
    check_loaded(
        "an imported namespace per arc",
        imported(&namespace),
        links,
        one_per_arc,
    );

    let mut labels = ends("ex.xsd#m1");
    for index in 0..REPEATED {
        let resource =
            format!(r#"<link:label xlink:type="resource" xlink:label="l{index}">x</link:label>"#);
        labels.push_str(&resource);
        labels.push_str(&arc("a", &format!("l{index}")));
    }
    let language = format!(r#"<link:labelLink xml:lang="{long}""#);
    let links = linkbase("urn:r", &labels).replace("<link:labelLink", &language);
    check_loaded(
        "a language per label",
        schema("urn:ex", &two),
        links,
        [0, REPEATED],
    );

    let empty = || linkbase("urn:r", "");
    let many = schema(&namespace, &elements(REPEATED));
    check_loaded("a namespace per concept", many, empty(), [0, 0]);

    let derived = r#"<xs:simpleType name="T"><xs:restriction base="t:T"/></xs:simpleType>"#;
    let declared = r#"<xs:element name="E" type="t:T" substitutionGroup="t:T"/>"#;
    let body = format!("{}{}", derived.repeat(REPEATED), declared.repeat(REPEATED));
    let bound = format!(r#"<xs:schema xmlns:t="{namespace}""#);
    let uses = schema("urn:ex", &body).replace("<xs:schema", &bound);
    check_loaded("the namespace of a type per concept", uses, empty(), [0, 0]);

    let domains = r##"<xs:element name="D" xbrldt:typedDomainRef="#m0"/>"##.repeat(REPEATED);
    let domains = schema(&namespace, &format!("{two}{domains}"));
    check_loaded(
        "the namespace of a domain per dimension",
        domains,
        empty(),
        [0, 0],
    );
}

/// A short relative reference repeats the URL of the document it is in, which can be long
/// when a package maps it.
fn urls_repeated_by_references() {
    let base = format!("https://example.com/{}/", "x".repeat(LONG));
    let load = |body: &str, links: &str| {
        let url = |name: &str| format!("{base}{name}");
        let source = std::collections::HashMap::from([
            (url("ex.xsd"), schema("urn:ex", body).into_bytes()),
            (url("links.xml"), linkbase("urn:r", links).into_bytes()),
        ]);
        TaxonomyLoader::new(&source).load(&["ex.xsd".to_owned()], &url("r.htm"))
    };
    let many = |element: &str| {
        (0..REPEATED).fold(String::new(), |all, index| {
            all + &element.replace('#', &index.to_string())
        })
    };

    let imports = many(r#"<xs:import namespace="urn:o" schemaLocation="o#.xsd"/>"#);
    assert_rejected(&load(&imports, ""), "a URL per import");

    let locators = many(r#"<link:loc xlink:type="locator" xlink:href="o#.xsd" xlink:label="a"/>"#);
    assert_rejected(&load("", &locators), "a URL per locator");

    let domains = many(r#"<xs:element name="D" xbrldt:typedDomainRef="o#.xsd"/>"#);
    assert_rejected(&load(&domains, ""), "a URL per typed domain");

    let attack = "a URL per locator to one document";
    let locators =
        many(r#"<link:loc xlink:type="locator" xlink:href="ex.xsd%m#" xlink:label="a#"/>"#)
            .replace('%', "#");
    let arcs = many(&arc("a#", "a#"));
    let taxonomy = load(&elements(REPEATED), &format!("{locators}{arcs}")).unwrap();
    assert_eq!(taxonomy.arcs.len(), REPEATED, "{attack}");
    drop(taxonomy);
    check_peak(attack);

    let attack = "a URL per finding";
    let arcs = many(&arc("a#", "a#"));
    let taxonomy = load("", &format!("{locators}{arcs}")).unwrap();
    assert_eq!(taxonomy.findings.len(), REPEATED, "{attack}");
    drop(taxonomy);
    check_peak(attack);

    let invalid = r#"<link:loc xlink:type="locator" xlink:href="http://[" xlink:label="a"/>"#;
    let taxonomy = load("", &invalid.repeat(REPEATED)).unwrap();
    assert_eq!(taxonomy.findings.len(), REPEATED);
    check_peak("a URL per invalid reference");
}

/// Reads a report whose root element has `attributes`, with `resources` in its header and
/// holding `body`.
fn read(attributes: &str, resources: &str, body: &str, limits: Limits) -> Result<Report> {
    let document = SET_HEAD.replacen("<html", &format!("<html {attributes}"), 1);
    let document = document.replace("<ix:resources>", &format!("<ix:resources>{resources}"));
    let document = format!("{document}{body}</body></html>");
    let reader = Profile::generic().reader().with_limits(limits);
    reader.read(document.as_bytes())
}

fn texts_repeated_by_a_report() {
    let long = "x".repeat(LONG);
    let fact = r#"<ix:nonNumeric name="ex:A" contextRef="c">x</ix:nonNumeric>"#;

    let language = format!(r#"xml:lang="{long}""#);
    let report = read(&language, "", &fact.repeat(REPEATED), Limits::default()).unwrap();
    assert_eq!(report.facts.len(), REPEATED);
    drop(report);
    check_peak("a language per fact");

    let mut footnotes = fact.replace("contextRef", r#"id="f" contextRef"#);
    let mut related = String::new();
    for index in 0..REPEATED {
        write!(footnotes, r#"<ix:footnote id="n{index}">x</ix:footnote>"#).unwrap();
        write!(related, "n{index} ").unwrap();
    }
    let relationship = format!(r#"<ix:relationship fromRefs="f" toRefs="{related}"/>"#);
    let report = read(&language, &relationship, &footnotes, Limits::default()).unwrap();
    assert_eq!(report.footnotes.len(), REPEATED);
    drop(report);
    check_peak("a language per footnote");

    let namespace = format!(r#"xmlns:long="urn:{long}""#);
    let facts = fact.replace("ex:A", "long:A").repeat(REPEATED);
    let report = read(&namespace, "", &facts, Limits::default()).unwrap();
    assert_eq!(report.facts.len(), REPEATED);
    drop(report);
    check_peak("a namespace per fact");

    let open = r#"<ix:nonNumeric name="ex:A" contextRef="c">"#;
    // Deeper nesting would overflow the stack of a test thread in a debug build.
    let nested = format!(
        "{}{}{}",
        open.repeat(60),
        "x".repeat(1_000_000),
        "</ix:nonNumeric>".repeat(60)
    );
    let limits = Limits::default().with_max_nested_text_bytes(16 * 1024 * 1024);
    let result = read("", "", &nested, limits);
    let limit = Limit::NestedTextBytes;
    assert!(matches!(result, Err(Error::LimitExceeded { limit: reached, .. }) if reached == limit));
    check_peak("the text of nested facts");
}

#[test]
fn small_inputs_take_little_memory() {
    arcs_that_multiply_their_nodes();
    texts_repeated_by_a_taxonomy();
    urls_repeated_by_references();
    texts_repeated_by_a_report();
}
