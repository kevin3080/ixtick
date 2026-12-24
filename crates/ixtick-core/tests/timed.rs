//! Attacks whose point is how long they take: inputs large enough that superlinear work
//! would show. Their time is asserted only with `IXTICK_ASSERT_TIME` set, as the timed
//! CI job does in a release build with nothing else running; elsewhere, such as under
//! coverage, they still run and check their results.
//!
//! Where the size of an attack can be doubled, the attack runs at a size and at twice
//! that size, and doubling it may at most about double the time. The attacks that
//! stop at a step limit, or whose input does not grow in proportion to their size,
//! keep an absolute time limit.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails loudly on purpose"
)]

use std::{
    fmt::Write as _,
    time::{Duration, Instant},
};

use ixtick_core::{
    CalculationMode, Error, Limit, Limits, Report, ReportPackage, Result, Taxonomy, TaxonomyLoader,
    TaxonomyPackage, Validator,
};

#[allow(dead_code, reason = "each test binary uses part of the shared helpers")]
mod support;

use support::{
    BASE, INLINE_PACKAGE, LARGE, LINKBASE, METADATA, PACKAGE_URL, PACKAGED_SCHEMA, SET_HEAD,
    archive, catalog, fact, fact_offsets, filing, in_document, inline, packaged_taxonomy, read_set,
    report_package, schema, set_document, text_values, utf_16, utf_16_offset, utf_16_text, within,
};

const ASSERT_TIME: &str = "IXTICK_ASSERT_TIME";

/// Whether time is asserted: only in the timed CI job, or when asked for locally.
fn asserts_time() -> bool {
    std::env::var_os(ASSERT_TIME).is_some()
}

/// How many times longer an attack may take at twice its size: linear work doubles,
/// quadratic work quadruples, and the rest is margin for a shared machine.
const GROWTH: u32 = 3;
/// Added to what twice the size may take, so that runs of a few milliseconds are not
/// judged on noise.
const NOISE: Duration = Duration::from_millis(20);
/// Each size runs this many times and keeps its fastest run, the one least disturbed.
const RUNS: usize = 5;
/// A machine busy for a moment slows one measurement; work that is superlinear fails
/// every one of them.
const ATTEMPTS: usize = 2;

/// Runs the attack `prepare` builds at `size`, timing only the work it returns. When
/// time is asserted, also runs it at twice `size` and fails unless the time grows about
/// linearly.
fn grows_linearly<W: FnOnce()>(size: usize, prepare: impl Fn(usize) -> W) {
    if !asserts_time() {
        prepare(size)();
        return;
    }
    let mut measured = Vec::new();
    for _ in 0..ATTEMPTS {
        let single = fastest(|| prepare(size));
        let double = fastest(|| prepare(size * 2));
        if double <= single * GROWTH + NOISE {
            return;
        }
        measured.push((single, double));
    }
    panic!("at size {size} and twice that size, took {measured:?}");
}

fn fastest<W: FnOnce()>(prepare: impl Fn() -> W) -> Duration {
    (0..RUNS)
        .map(|_| {
            let work = prepare();
            let start = Instant::now();
            work();
            start.elapsed()
        })
        .min()
        .unwrap_or_default()
}

/// A document set whose header starts a continuation chain going through
/// `per_document` continuations in each of as many documents as a set may hold.
fn continuation_chain(per_document: usize) -> Vec<(String, Vec<u8>)> {
    let documents_count = Limits::default().max_set_documents - 1;
    let head = format!(
        r#"{SET_HEAD}<ix:nonNumeric name="ex:T" contextRef="c" continuedAt="k0-0">x</ix:nonNumeric></body></html>"#
    );
    let mut documents = vec![("000-head.htm".to_owned(), head.into_bytes())];
    for document in 0..documents_count {
        let mut body = String::new();
        for link in 0..per_document {
            let next = if link + 1 < per_document {
                format!(r#" continuedAt="k{document}-{}""#, link + 1)
            } else if document + 1 < documents_count {
                format!(r#" continuedAt="k{}-0""#, document + 1)
            } else {
                String::new()
            };
            write!(
                body,
                r#"<ix:continuation id="k{document}-{link}"{next}>y</ix:continuation>"#
            )
            .unwrap();
        }
        documents.push((format!("{:03}.htm", document + 1), set_document(&body)));
    }
    documents
}

#[test]
fn a_continuation_chain_through_every_document_reads_in_linear_time() {
    grows_linearly(50, |per_document| {
        let documents = continuation_chain(per_document);
        let expected = 1 + (documents.len() - 1) * per_document;
        move || {
            let report = read_set(documents, Limits::default()).unwrap();
            assert_eq!(
                text_values(&report).first().map(|text| text.len()),
                Some(expected)
            );
        }
    });
}

/// A document set with `per_document` facts with identifiers in each of as many
/// documents as a set may hold, the last of them repeating the first identifier.
fn identifiers_with_a_clash(per_document: usize) -> Vec<(String, Vec<u8>)> {
    let documents_count = Limits::default().max_set_documents - 2;
    let head = format!("{SET_HEAD}</body></html>").into_bytes();
    let mut documents = vec![("000-head.htm".to_owned(), head)];
    for document in 0..documents_count {
        let mut body = String::new();
        for fact in 0..per_document {
            write!(
                body,
                r#"<ix:nonNumeric id="f{document}-{fact}" name="ex:T" contextRef="c">v</ix:nonNumeric>"#
            )
            .unwrap();
        }
        documents.push((format!("{:03}.htm", document + 1), set_document(&body)));
    }
    // The clash is in the last document, so every identifier before it is checked.
    let clash =
        set_document(r#"<ix:nonNumeric id="f0-0" name="ex:T" contextRef="c">v</ix:nonNumeric>"#);
    documents.push(("999-clash.htm".into(), clash));
    documents
}

#[test]
fn identifiers_of_many_documents_are_checked_in_linear_time() {
    grows_linearly(25, |per_document| {
        let documents = identifiers_with_a_clash(per_document);
        move || {
            let result = read_set(documents, Limits::default());
            assert!(
                in_document(&result, "999-clash.htm", |error| matches!(
                    error,
                    Error::DuplicateId { .. }
                )),
                "{result:?}"
            );
        }
    });
}

#[test]
fn positions_of_many_facts_in_a_utf_16_document_are_translated_in_linear_time() {
    grows_linearly(10_000, |facts| {
        let fact = "<ix:nonNumeric name=\"ex:T\" contextRef=\"c\">\u{1F600}</ix:nonNumeric>\n";
        let text = utf_16_text().replace(
            "<ix:nonNumeric name=\"ex:T\" contextRef=\"c\" >caf\u{e9}</ix:nonNumeric>",
            &fact.repeat(facts),
        );
        let bytes = utf_16(&text, false, true);
        let last = text.rfind("<ix:nonNumeric").unwrap() as u64;
        let expected = utf_16_offset(&text, last);
        move || {
            let report = ixtick_core::read_inline(&bytes).unwrap();
            let offsets = fact_offsets(&report);
            assert_eq!(offsets.len(), facts);
            assert_eq!(offsets.last().copied(), Some(expected));
        }
    });
}

#[test]
fn many_lines_and_columns_are_found_in_linear_time() {
    grows_linearly(50_000, |lines| {
        let line = "<a>\u{1F600}\u{e9}</a>\r\n";
        let bytes = utf_16(&line.repeat(lines), true, true);
        let length = bytes.len() as u64;
        let count = 2 * lines;
        let offsets: Vec<u64> = (0..count as u64)
            .map(|index| length - 1 - index * 7 % length)
            .collect();
        move || {
            let places = ixtick_core::line_columns(&bytes, &offsets);
            assert_eq!(places.len(), count);
            assert_eq!(
                places[0],
                ixtick_core::LineColumn {
                    line: lines + 1,
                    column: 1
                }
            );
        }
    });
}

#[test]
fn report_package_json_with_many_keys_is_read_in_linear_time() {
    grows_linearly(80_000, |keys| {
        let mut json = INLINE_PACKAGE.to_owned();
        for index in 0..keys {
            write!(json, r#", "k{index}": 0"#).unwrap();
        }
        json.push('}');
        let bytes = report_package(&json, &[]);
        move || assert!(ReportPackage::read(PACKAGE_URL, bytes).is_ok())
    });
}

#[test]
fn rewrites_of_a_large_catalog_are_read_in_linear_time() {
    grows_linearly(80_000, |rewrites| {
        let catalog = large_catalog(rewrites);
        let bytes = archive(&[
            ("t/META-INF/taxonomyPackage.xml", METADATA),
            ("t/META-INF/catalog.xml", catalog.as_bytes()),
        ]);
        move || assert!(TaxonomyPackage::read(bytes).is_ok())
    });
}

#[test]
fn the_large_catalog_of_a_report_package_is_read_in_linear_time() {
    grows_linearly(2_000, |documents| {
        let catalog = large_catalog(40 * documents);
        let references: Vec<String> = (0..documents)
            .map(|index| format!("http://example.com/{index}/missing.xml"))
            .collect();
        let bytes = packaged_taxonomy(&catalog, &schema(&references, ""));
        move || {
            assert_eq!(
                load_packaged_schema(bytes).unwrap().missing.len(),
                documents
            );
        }
    });
}

/// The input is quadratic in the number of lengths, so the time is bounded instead.
#[test]
fn rewrites_of_many_lengths_are_looked_up_in_linear_time() {
    const LENGTHS: usize = 4_000;
    let long = format!("http://e.com/{}", "a".repeat(LENGTHS));
    let catalog = catalog((1..=LENGTHS).map(|length| long.get(..13 + length).unwrap().to_owned()));
    // As long as the longest start string, and begun by none but the shortest.
    let unmatched = format!("http://e.com/a{}", "b".repeat(LENGTHS));
    let references: Vec<String> = (0..LENGTHS)
        .map(|index| format!("{unmatched}/{index}.xml"))
        .collect();
    let loaded = load_packaged_schema(packaged_taxonomy(&catalog, &schema(&references, "")));
    assert_eq!(loaded.unwrap().missing.len(), LENGTHS);
}

/// Arcs to resources the taxonomy keeps nothing of do not go through them.
#[test]
fn many_arcs_to_many_references_read_in_linear_time() {
    grows_linearly(20_000, |count| {
        let links = format!(
            r#"{LINKBASE}<link:referenceLink xlink:type="extended" xlink:role="urn:r">{}{}{}</link:referenceLink></link:linkbase>"#,
            r#"<link:loc xlink:type="locator" xlink:href="ex.xsd#ex_A" xlink:label="a"/>"#
                .repeat(count),
            r#"<link:reference xlink:type="resource" xlink:label="r"/>"#.repeat(count),
            r#"<link:referenceArc xlink:type="arc" xlink:from="a" xlink:to="r"/>"#.repeat(count)
        );
        let source = filing([
            (
                "ex.xsd",
                schema(
                    &["ref.xml".to_owned()],
                    r#"<xs:element name="A" id="ex_A"/>"#,
                ),
            ),
            ("ref.xml", links),
        ]);
        move || {
            let taxonomy = TaxonomyLoader::new(&source).load(&["ex.xsd".to_owned()], BASE);
            assert_eq!(taxonomy.unwrap().arcs, []);
        }
    });
}

#[test]
fn unresolved_locators_resolve_in_linear_time() {
    grows_linearly(20_000, |locators| {
        let mut links = String::from(LINKBASE);
        links.push_str(
            r#"<link:labelLink xlink:type="extended" xlink:role="http://www.xbrl.org/2003/role/link">"#,
        );
        for index in 0..locators {
            write!(
                links,
                r#"<link:loc xlink:type="locator" xlink:href="ex.xsd#m{index}" xlink:label="l{index}"/>
                <link:label xlink:type="resource" xlink:label="t{index}" xml:lang="en"
                    xlink:role="http://www.xbrl.org/2003/role/label">x</link:label>
                <link:labelArc xlink:type="arc" xlink:from="l{index}" xlink:to="t{index}"
                    xlink:arcrole="http://www.xbrl.org/2003/arcrole/concept-label"/>"#
            )
            .unwrap();
        }
        links.push_str("</link:labelLink></link:linkbase>");
        let source = filing([
            ("ex.xsd", schema(&["lab.xml".to_owned()], "")),
            ("lab.xml", links),
        ]);
        move || {
            let taxonomy = TaxonomyLoader::new(&source).load(&["ex.xsd".to_owned()], BASE);
            assert_eq!(taxonomy.unwrap().findings.len(), locators);
        }
    });
}

#[test]
fn dimensional_checks_share_work_between_primary_items() {
    grows_linearly(500, |primary_items| {
        let mut taxonomy = Dimensional::default();
        taxonomy.concept("Cube", "xbrldt:hypercubeItem", true);
        taxonomy.concept("Dim", "xbrldt:dimensionItem", true);
        taxonomy.concept("Dom", "xbrli:item", true);
        for index in 0..primary_items {
            let name = format!("P{index}");
            taxonomy.concept(&name, "xbrli:item", false);
            taxonomy.arc("all", &name, "Cube");
        }
        taxonomy.arc("hypercube-dimension", "Cube", "Dim");
        taxonomy.arc("dimension-domain", "Dim", "Dom");
        taxonomy.chain("Dom", 10 * primary_items);
        move || assert_eq!(taxonomy.validate().unwrap(), [])
    });
}

#[test]
fn nested_primary_items_are_checked_in_linear_time() {
    grows_linearly(5_000, |primary_items| {
        let mut taxonomy = Dimensional::default();
        taxonomy.concept("Cube", "xbrldt:hypercubeItem", true);
        taxonomy.concept("Dim", "xbrldt:dimensionItem", true);
        taxonomy.concept("Dom", "xbrli:item", true);
        taxonomy.arc("hypercube-dimension", "Cube", "Dim");
        taxonomy.arc("dimension-domain", "Dim", "Dom");
        for index in 0..primary_items {
            let name = format!("P{index}");
            taxonomy.concept(&name, "xbrli:item", false);
            taxonomy.arc("all", &name, "Cube");
            if let Some(above) = index.checked_sub(1) {
                taxonomy.arc("domain-member", &format!("P{above}"), &name);
            }
        }
        move || assert_eq!(taxonomy.validate().unwrap(), [])
    });
}

#[test]
fn dimensions_sharing_a_domain_stop_at_the_step_limit() {
    const DIMENSIONS: usize = 500;
    const MEMBERS: usize = 5_000;
    let mut taxonomy = Dimensional::default();
    taxonomy.concept("Cube", "xbrldt:hypercubeItem", true);
    taxonomy.concept("Dom", "xbrli:item", true);
    taxonomy.concept("P", "xbrli:item", false);
    taxonomy.arc("all", "P", "Cube");
    for index in 0..DIMENSIONS {
        let name = format!("D{index}");
        taxonomy.concept(&name, "xbrldt:dimensionItem", true);
        taxonomy.arc("hypercube-dimension", "Cube", &name);
        taxonomy.arc("dimension-domain", &name, "Dom");
    }
    taxonomy.chain("Dom", MEMBERS);
    // Far below the default, so a debug build reaches it in a moment; the default
    // only changes where the walks stop.
    let limits = Limits::default().with_max_dimensional_steps(100_000);
    assert!(matches!(
        taxonomy.validate_within(limits),
        Err(Error::LimitExceeded {
            limit: Limit::DimensionalSteps,
            ..
        })
    ));
}

#[test]
fn facts_of_concepts_with_many_inherited_hypercubes_stop_at_the_step_limit() {
    const PRIMARY_ITEMS: usize = 1_000;
    let mut elements = String::new();
    let mut links = String::new();
    for (name, group) in [
        ("Cube", "xbrldt:hypercubeItem"),
        ("Dim", "xbrldt:dimensionItem"),
        ("Dom", "xbrli:item"),
    ] {
        write!(
            elements,
            r#"<xs:element name="{name}" id="ex_{name}" substitutionGroup="{group}"
                abstract="true" xbrli:periodType="instant" type="xbrli:stringItemType"/>"#
        )
        .unwrap();
        links.push_str(&locator(name));
    }
    links.push_str(&dimensional_arc("hypercube-dimension", "Cube", "Dim", ""));
    links.push_str(&dimensional_arc("dimension-domain", "Dim", "Dom", ""));
    links.push_str(&dimensional_arc("dimension-default", "Dim", "Dom", ""));
    let mut body = String::new();
    for index in 0..PRIMARY_ITEMS {
        let name = format!("P{index}");
        elements.push_str(&monetary(&name));
        links.push_str(&locator(&name));
        let segment = r#"xbrldt:contextElement="segment""#;
        links.push_str(&dimensional_arc("all", &name, "Cube", segment));
        if let Some(above) = index.checked_sub(1) {
            links.push_str(&dimensional_arc(
                "domain-member",
                &format!("P{above}"),
                &name,
                "",
            ));
        }
        body.push_str(&fact(&name, index, ""));
    }
    // Each concept inherits the hypercubes of every primary item above it, which
    // XBRL Dimensions requires checking in each context: legitimate work that grows
    // with the square of the chain, so the budget is what stops it.
    let limits = Limits::default().with_max_dimensional_steps(100_000);
    let findings = validate_filing(
        &elements,
        ("definitionLink", &links),
        &inline(PRIMARY_ITEMS, "", &body),
        Validator::new().with_limits(limits),
    );
    assert!(matches!(
        findings,
        Err(Error::LimitExceeded {
            limit: Limit::DimensionalSteps,
            ..
        })
    ));
}

/// A chain of `primary_items` monetary primary items below one with a hypercube, and
/// a document reporting the lowest of them in `contexts` contexts.
fn nested_primary_items_filing(primary_items: usize, contexts: usize) -> (String, String, String) {
    let mut elements = String::new();
    let mut links = String::new();
    for (name, group) in [
        ("Cube", "xbrldt:hypercubeItem"),
        ("Dim", "xbrldt:dimensionItem"),
        ("Dom", "xbrli:item"),
    ] {
        write!(
            elements,
            r#"<xs:element name="{name}" id="ex_{name}" substitutionGroup="{group}"
                abstract="true" xbrli:periodType="instant" type="xbrli:stringItemType"/>"#
        )
        .unwrap();
        links.push_str(&locator(name));
    }
    links.push_str(&dimensional_arc(
        "all",
        "P0",
        "Cube",
        r#"xbrldt:contextElement="segment""#,
    ));
    links.push_str(&dimensional_arc("hypercube-dimension", "Cube", "Dim", ""));
    links.push_str(&dimensional_arc("dimension-domain", "Dim", "Dom", ""));
    links.push_str(&dimensional_arc("dimension-default", "Dim", "Dom", ""));
    for index in 0..=primary_items {
        let name = format!("P{index}");
        elements.push_str(&monetary(&name));
        links.push_str(&locator(&name));
        if index > 0 {
            links.push_str(&dimensional_arc(
                "domain-member",
                &format!("P{}", index - 1),
                &name,
                "",
            ));
        }
    }
    let bottom = format!("P{primary_items}");
    let body: String = (0..contexts)
        .map(|context| fact(&bottom, context, ""))
        .collect();
    (elements, links, inline(contexts, "", &body))
}

fn dimensional_arc(arcrole: &str, from: &str, to: &str, extra: &str) -> String {
    format!(
        r#"<link:definitionArc xlink:type="arc" xlink:from="{from}" xlink:to="{to}"
            xlink:arcrole="http://xbrl.org/int/dim/arcrole/{arcrole}" {extra}/>"#
    )
}

#[test]
fn facts_of_nested_primary_items_are_checked_in_linear_time() {
    grows_linearly(1_500, |primary_items| {
        let (elements, links, document) =
            nested_primary_items_filing(primary_items, 2 * primary_items);
        move || {
            let findings = validate_filing(
                &elements,
                ("definitionLink", &links),
                &document,
                Validator::new(),
            );
            assert_eq!(findings.unwrap(), []);
        }
    });
}

#[test]
fn a_total_with_many_items_is_checked_in_linear_time() {
    grows_linearly(20_000, |items| {
        move || assert_eq!(total_without_items(items, 1, Validator::new()).unwrap(), [])
    });
}

#[test]
fn relationships_with_many_references_are_checked_in_linear_time() {
    const RELATIONSHIPS: usize = 20;
    grows_linearly(5_000, |references| {
        let mut body = String::new();
        for index in 0..references {
            body.push_str(&fact("T", 0, &format!(r#"id="f{index}""#)));
            write!(body, r#"<ix:footnote id="n{index}">x</ix:footnote>"#).unwrap();
        }
        let from: Vec<String> = (0..references).map(|index| format!("f{index}")).collect();
        let to: Vec<String> = (0..references).map(|index| format!("n{index}")).collect();
        let relationship = format!(
            r#"<ix:relationship fromRefs="{}" toRefs="{}"/>"#,
            from.join(" "),
            to.join(" ")
        );
        let document = inline(1, &relationship.repeat(RELATIONSHIPS), &body);
        move || {
            let findings = validate_filing(
                &monetary("T"),
                ("calculationLink", &locator("T")),
                &document,
                Validator::new(),
            );
            assert!(findings.is_ok());
        }
    });
}

#[test]
fn facts_of_many_other_targets_are_counted_in_linear_time() {
    grows_linearly(25_000, |facts| {
        let body: String = (0..facts)
            .map(|index| fact("T", 0, &format!(r#"target="t{index}""#)))
            .collect();
        let document = inline(1, "", &body);
        move || {
            let report = ixtick_core::read_inline(document.as_bytes()).unwrap();
            assert_eq!(report.facts.len(), 0);
            assert_eq!(report.warnings.len(), facts);
        }
    });
}

/// Reads the package `bytes` and loads the taxonomy of [`PACKAGED_SCHEMA`] from it,
/// within the time limit for large inputs.
fn load_packaged_schema(bytes: Vec<u8>) -> Result<Taxonomy> {
    within(LARGE, move || {
        let package = ReportPackage::read(PACKAGE_URL, bytes)?;
        TaxonomyLoader::new(&package).load(&[PACKAGED_SCHEMA.to_owned()], BASE)
    })
}

/// A catalog with `rewrites` distinct start strings.
fn large_catalog(rewrites: usize) -> String {
    catalog((0..rewrites).map(|index| format!("http://example.com/{index}/")))
}

/// A schema and a definition linkbase built from concept names and dimensional arcs.
#[derive(Default)]
struct Dimensional {
    elements: String,
    links: String,
    concepts: usize,
}

impl Dimensional {
    fn concept(&mut self, name: &str, group: &str, is_abstract: bool) {
        write!(
            self.elements,
            r#"<xs:element name="{name}" id="ex_{name}" substitutionGroup="{group}"
                abstract="{is_abstract}" xbrli:periodType="instant" type="xbrli:stringItemType"/>"#
        )
        .unwrap();
        write!(
            self.links,
            r#"<link:loc xlink:type="locator" xlink:href="ex.xsd#ex_{name}" xlink:label="{name}"/>"#
        )
        .unwrap();
        self.concepts += 1;
    }

    fn arc(&mut self, arcrole: &str, from: &str, to: &str) {
        let element = if arcrole == "all" {
            r#"xbrldt:contextElement="segment""#
        } else {
            ""
        };
        write!(
            self.links,
            r#"<link:definitionArc xlink:type="arc" xlink:from="{from}" xlink:to="{to}"
                xlink:arcrole="http://xbrl.org/int/dim/arcrole/{arcrole}" {element}/>"#
        )
        .unwrap();
    }

    /// A chain of `length` abstract members below `top`.
    fn chain(&mut self, top: &str, length: usize) {
        let mut above = top.to_owned();
        for index in 0..length {
            let name = format!("M{index}");
            self.concept(&name, "xbrli:item", true);
            self.arc("domain-member", &above, &name);
            above = name;
        }
    }

    /// Loads the taxonomy and validates an empty report against it.
    fn validate(self) -> Result<Vec<ixtick_core::Finding>> {
        self.validate_within(Limits::default())
    }

    fn validate_within(self, limits: Limits) -> Result<Vec<ixtick_core::Finding>> {
        let links = format!(
            r#"{LINKBASE}<link:definitionLink xlink:type="extended"
                xlink:role="http://www.xbrl.org/2003/role/link">{}</link:definitionLink>
                </link:linkbase>"#,
            self.links
        );
        let source = filing([
            ("ex.xsd", schema(&["def.xml".to_owned()], &self.elements)),
            ("def.xml", links),
        ]);
        let mut report = Report::default();
        report.schema_refs = vec!["ex.xsd".to_owned()];
        let taxonomy = ixtick_core::load_taxonomy(&report, BASE, &source).unwrap();
        assert_eq!(taxonomy.concepts.len(), self.concepts);
        within(LARGE, move || {
            Validator::new()
                .with_limits(limits)
                .validate(&report, &taxonomy)
        })
    }
}

fn monetary(name: &str) -> String {
    format!(
        r#"<xs:element name="{name}" id="ex_{name}" substitutionGroup="xbrli:item"
            abstract="false" nillable="true" xbrli:periodType="instant" xbrli:balance="debit"
            type="xbrli:monetaryItemType"/>"#
    )
}

fn locator(name: &str) -> String {
    format!(
        r#"<link:loc xlink:type="locator" xlink:href="ex.xsd#ex_{name}" xlink:label="{name}"/>"#
    )
}

/// Reads `document`, loads `ex.xsd` with `elements` and the extended link `link`
/// (its element name and content), and validates the report, all within [`LARGE`].
fn validate_filing(
    elements: &str,
    link: (&str, &str),
    document: &str,
    validator: Validator,
) -> Result<Vec<ixtick_core::Finding>> {
    let (element, content) = link;
    let links = format!(
        r#"{LINKBASE}<link:{element} xlink:type="extended"
            xlink:role="http://www.xbrl.org/2003/role/link">{content}</link:{element}></link:linkbase>"#
    );
    let source = filing([
        ("ex.xsd", schema(&["links.xml".to_owned()], elements)),
        ("links.xml", links),
    ]);
    let document = document.to_owned();
    within(LARGE, move || {
        let report = ixtick_core::read_inline(document.as_bytes())?;
        let taxonomy = ixtick_core::load_taxonomy(&report, BASE, &source)?;
        validator.validate(&report, &taxonomy)
    })
}

fn summation(total: &str, item: &str) -> String {
    format!(
        r#"<link:calculationArc xlink:type="arc" xlink:from="{total}" xlink:to="{item}" weight="1"
            xlink:arcrole="http://www.xbrl.org/2003/arcrole/summation-item"/>"#
    )
}

/// A total with `items` contributing concepts, reported in `contexts` contexts where
/// none of its items is.
fn total_without_items(
    items: usize,
    contexts: usize,
    validator: Validator,
) -> Result<Vec<ixtick_core::Finding>> {
    let mut elements = monetary("T");
    let mut links = locator("T");
    for index in 0..items {
        let name = format!("I{index}");
        elements.push_str(&monetary(&name));
        links.push_str(&locator(&name));
        links.push_str(&summation("T", &name));
    }
    let body: String = (0..contexts)
        .map(|context| fact("T", context, ""))
        .collect();
    validate_filing(
        &elements,
        ("calculationLink", &links),
        &inline(contexts, "", &body),
        validator,
    )
}

/// Set when this test binary runs again as a child under an address space limit, so
/// that running out of memory aborts the child and not the whole run.
const TOTALS_CHILD: &str = "IXTICK_HOSTILE_TOTALS_CHILD";

#[cfg(unix)]
#[test]
fn totals_reported_in_many_contexts_need_memory_linear_in_the_filing() {
    const TEST: &str = "totals_reported_in_many_contexts_need_memory_linear_in_the_filing";
    if std::env::var_os(TOTALS_CHILD).is_some() {
        for mode in [CalculationMode::Calc11, CalculationMode::Xbrl21] {
            let validator = Validator::new().with_calculations(mode);
            assert_eq!(total_without_items(2_000, 4_000, validator).unwrap(), []);
        }
        return;
    }
    let child = std::process::Command::new("sh")
        .args(["-c", r#"ulimit -v 1500000; exec "$0" "$@""#])
        .arg(std::env::current_exe().unwrap())
        .args([TEST, "--exact", "--include-ignored", "--test-threads=1"])
        .env(TOTALS_CHILD, "1")
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
}
