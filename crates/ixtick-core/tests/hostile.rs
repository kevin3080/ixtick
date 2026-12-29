//! Checks the property of every attack in the hostile corpus (`fuzz/hostile/`, see its
//! README) and of attacks too large to commit, which are generated here. Each attack
//! runs with a time limit that only guards against hangs; the attacks whose point is
//! how long they take are in `timed.rs`.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails loudly on purpose"
)]

use std::{cell::Cell, collections::HashMap, fs, path::Path, thread};

use ixtick_core::{
    DocumentSource, Error, FactValue, Limit, Limits, Reader, Report, ReportPackage, Result, Rule,
    SourceError, TaxonomyLoader, TaxonomyPackage,
};
use rust_decimal::Decimal;

#[allow(dead_code, reason = "each test binary uses part of the shared helpers")]
mod support;

use support::{
    BASE, INLINE_PACKAGE, LARGE, LINKBASE, METADATA, PACKAGE_URL, PACKAGED_SCHEMA, SET_HEAD, SMALL,
    archive, corpus, fact_offsets, in_document, inline, inline_package, input, read_set,
    report_package, schema, set_document, text_values, utf_16, utf_16_offset, utf_16_text, within,
};

/// The inputs here are small, so their time limit always applies.
fn asserts_time() -> bool {
    true
}

fn read(name: &str) -> Result<Report> {
    let bytes = input(name);
    within(SMALL, move || ixtick_core::read_inline(&bytes))
}

fn is_xml_error(result: &Result<Report>) -> bool {
    matches!(result, Err(Error::Xml { .. }))
}

fn is_number_error(result: &Result<Report>) -> bool {
    matches!(
        result,
        Err(Error::InvalidNumber { .. }
            | Error::NumberOutOfRange { .. }
            | Error::InvalidAttribute { .. })
    )
}

/// The property an attack must keep, checked on the result of reading it.
type Property = fn(&Result<Report>) -> bool;

/// Corpus inputs read as an Inline XBRL document, each with the property it must keep.
const DOCUMENTS: [(&str, Property); 22] = [
    ("entities/billion-laughs.htm", is_xml_error),
    ("entities/xxe-file.htm", is_xml_error),
    ("entities/xxe-network.htm", is_xml_error),
    ("entities/external-dtd.htm", is_xml_error),
    ("entities/parameter-entity.htm", |result| {
        result
            .as_ref()
            .is_ok_and(|report| text_values(report) == ["x"])
    }),
    ("exhaustion/deep-nesting.htm", |result| {
        matches!(result, Err(Error::LimitExceeded { .. }))
    }),
    ("cycles/continuation-loop.htm", |result| {
        matches!(result, Err(Error::ContinuationReused { .. }))
    }),
    ("cycles/continuation-self.htm", |result| {
        matches!(result, Err(Error::ContinuationReused { .. }))
    }),
    ("cycles/continuation-nested.htm", |result| {
        matches!(result, Err(Error::NestedContinuation { .. }))
    }),
    ("numbers/beyond-decimal.htm", is_number_error),
    ("numbers/beyond-decimal-scale.htm", is_number_error),
    ("numbers/extreme-scale.htm", is_number_error),
    ("numbers/decimals-out-of-range.htm", is_number_error),
    ("numbers/doubled-sign.htm", is_number_error),
    ("numbers/negative-display.htm", is_number_error),
    ("numbers/exponent.htm", is_number_error),
    ("numbers/fullwidth-digits.htm", is_number_error),
    ("encoding/nul-reference.htm", is_xml_error),
    ("encoding/control-character.htm", is_xml_error),
    ("encoding/noncharacter-reference.htm", is_xml_error),
    ("encoding/surrogate-reference.htm", is_xml_error),
    ("semantic/duplicate-id.htm", |result| {
        matches!(result, Err(Error::DuplicateId { .. }))
    }),
];

const PATHS: [&str; 5] = [
    "paths/schema-ref-local-file.htm",
    "paths/schema-ref-outside-folder.htm",
    "paths/schema-ref-metadata-service.htm",
    "paths/schema-ref-jar.htm",
    "paths/schema-ref-data.htm",
];

/// Corpus inputs checked by their own tests below, or by the CLI hostile tests (the
/// `output` folder).
const CHECKED_ELSEWHERE: [&str; 7] = [
    "encoding/utf-16.htm",
    "numbers/trailing-zeros-beyond-precision.htm",
    "semantic/duplicate-context.htm",
    "semantic/undeclared-concepts/r.htm",
    "semantic/undeclared-concepts/ex.xsd",
    "regulator/sec-transformation-without-profile.htm",
    "output/",
];

fn corpus_files(directory: &Path, files: &mut Vec<String>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            corpus_files(&path, files);
        } else if path.file_name().is_some_and(|name| name != "README.md") {
            let relative = path.strip_prefix(corpus()).unwrap();
            files.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

#[test]
fn every_corpus_input_is_checked() {
    let mut files = Vec::new();
    corpus_files(&corpus(), &mut files);
    let checked = |file: &str| {
        DOCUMENTS.iter().any(|(name, _)| *name == file)
            || PATHS.contains(&file)
            || SETS
                .iter()
                .any(|(folder, _)| file.starts_with(&format!("{folder}/")))
            || CHECKED_ELSEWHERE
                .iter()
                .any(|name| file == *name || (name.ends_with('/') && file.starts_with(name)))
    };
    let unchecked: Vec<&String> = files.iter().filter(|file| !checked(file)).collect();
    assert!(unchecked.is_empty(), "no test checks {unchecked:?}");
}

/// Corpus folders read as one Inline XBRL document set, their files in name order,
/// each with the property it must keep.
const SETS: [(&str, Property); 5] = [
    ("sets/continuation-cycle", |result| {
        matches!(
            result.as_ref().map_err(Error::root),
            Err(Error::ContinuationReused { .. } | Error::NestedContinuation { .. })
        )
    }),
    ("sets/shared-continuation", |result| {
        matches!(
            result.as_ref().map_err(Error::root),
            Err(Error::ContinuationReused { .. })
        )
    }),
    ("sets/context-in-two-documents", |result| {
        in_document(
            result,
            "2-again.htm",
            |error| matches!(error, Error::DuplicateId { id, .. } if id == "c"),
        )
    }),
    ("sets/fact-id-in-two-documents", |result| {
        in_document(
            result,
            "2-again.htm",
            |error| matches!(error, Error::DuplicateId { id, .. } if id == "f"),
        )
    }),
    ("sets/unknown-context-in-a-later-document", |result| {
        in_document(
            result,
            "2-fact.htm",
            |error| matches!(error, Error::UnknownContext { id, .. } if id == "elsewhere"),
        )
    }),
];

#[test]
fn document_sets_of_the_corpus_keep_their_property() {
    for (folder, holds) in SETS {
        let mut names: Vec<String> = fs::read_dir(corpus().join(folder))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        let documents = names
            .into_iter()
            .map(|name| {
                let bytes = input(&format!("{folder}/{name}"));
                (name, bytes)
            })
            .collect();
        let result = read_set(documents, Limits::default());
        assert!(holds(&result), "{folder}: {result:?}");
    }
}

#[test]
fn too_many_documents_are_rejected_before_any_is_read() {
    let max = Limits::default().max_set_documents;
    // Each would fail as XML if it were read.
    let documents = (0..=max)
        .map(|index| (format!("{index}.htm"), b"<".to_vec()))
        .collect();
    let result = read_set(documents, Limits::default());
    assert!(
        matches!(result, Err(Error::LimitExceeded { limit: Limit::SetDocuments, actual, .. }) if actual == max + 1),
        "{result:?}"
    );
}

#[test]
fn documents_each_within_their_limit_stop_at_the_limit_of_the_set() {
    let limits = Limits::default()
        .with_max_document_bytes(4096)
        .with_max_document_set_bytes(64 * 1024);
    let filler = format!("<p>{}</p>", "x".repeat(3900));
    let documents = (0..20)
        .map(|index| (format!("{index}.htm"), set_document(&filler)))
        .collect();
    let result = read_set(documents, limits);
    assert!(
        matches!(
            result,
            Err(Error::LimitExceeded {
                limit: Limit::DocumentSetBytes,
                ..
            })
        ),
        "{result:?}"
    );
}

#[test]
fn one_document_under_several_spellings_is_rejected_or_clashes() {
    let head = format!("{SET_HEAD}</body></html>").into_bytes();
    for spelling in ["head.htm?again", "./head.htm#part", "x/../head.htm"] {
        let result = read_set(
            vec![
                ("head.htm".into(), head.clone()),
                (spelling.into(), head.clone()),
            ],
            Limits::default(),
        );
        assert!(
            matches!(result, Err(Error::RepeatedDocument { .. })),
            "{spelling}: {result:?}"
        );
    }
    // A spelling the normalization keeps apart reads the bytes twice, and their
    // identifiers clash.
    let result = read_set(
        vec![
            ("head.htm".into(), head.clone()),
            ("h%65ad.htm".into(), head),
        ],
        Limits::default(),
    );
    assert!(
        in_document(&result, "h%65ad.htm", |error| matches!(
            error,
            Error::DuplicateId { .. }
        )),
        "{result:?}"
    );
}

#[test]
fn positions_in_a_utf_16_document_of_a_set_point_into_that_document() {
    let fact = r#"<ix:nonNumeric name="ex:T" contextRef="nowhere">é</ix:nonNumeric>"#;
    let text = String::from_utf8(set_document(&format!("caf\u{e9} {fact}"))).unwrap();
    let result = read_set(
        vec![
            (
                "head.htm".into(),
                format!("{SET_HEAD}</body></html>").into_bytes(),
            ),
            ("body.htm".into(), utf_16(&text, false, true)),
        ],
        Limits::default(),
    );
    let units = text.split_once("é</ix").unwrap().0.encode_utf16().count();
    let expected = u64::try_from(2 + 2 * units).unwrap();
    assert!(
        in_document(&result, "body.htm", |_| true)
            && matches!(
                result.as_ref().map_err(Error::root),
                Err(Error::UnknownContext { position, .. }) if *position == expected
            ),
        "{result:?}"
    );
}

#[test]
fn documents_of_the_corpus_keep_their_property() {
    for (name, holds) in DOCUMENTS {
        let result = read(name);
        assert!(holds(&result), "{name}: {result:?}");
    }
}

#[test]
fn duplicate_contexts_are_rejected() {
    let result = read("semantic/duplicate-context.htm");
    assert!(
        matches!(&result, Err(Error::DuplicateId { id, .. }) if id == "c"),
        "{result:?}"
    );
}

/// A source that supplies nothing and notes every URL it is asked for.
#[derive(Default)]
struct Recording(std::cell::RefCell<Vec<String>>);

impl DocumentSource for Recording {
    fn document(&self, url: &str) -> std::result::Result<Option<Vec<u8>>, SourceError> {
        self.0.borrow_mut().push(url.to_owned());
        Ok(None)
    }
}

#[test]
fn references_out_of_the_filing_are_only_asked_of_the_source() {
    for name in PATHS {
        let report = read(name).unwrap();
        let taxonomy = within(SMALL, move || {
            let source = Recording::default();
            let taxonomy =
                ixtick_core::load_taxonomy(&report, "file:///filing/r.htm", &source).unwrap();
            (taxonomy, source.0.into_inner())
        });
        let (taxonomy, asked) = taxonomy;
        assert!(taxonomy.documents.is_empty(), "{name}");
        assert_eq!(taxonomy.missing, asked, "{name}");
    }
}

#[test]
fn characters_xml_forbids_are_rejected() {
    for name in [
        "encoding/control-character.htm",
        "encoding/noncharacter-reference.htm",
    ] {
        let result = read(name);
        assert!(is_xml_error(&result), "{name}: {result:?}");
    }
}

#[test]
fn utf_16_documents_are_read() {
    let report = read("encoding/utf-16.htm").unwrap();
    assert_eq!(text_values(&report), ["caf\u{e9}"]);
}

fn read_bytes(bytes: Vec<u8>) -> Result<Report> {
    within(SMALL, move || ixtick_core::read_inline(&bytes))
}

fn xml_message(result: &Result<Report>) -> String {
    match result {
        Err(Error::Xml { message, .. }) => message.clone(),
        other => format!("not an XML error: {other:?}"),
    }
}

#[test]
fn utf_16_of_either_byte_order_is_read_with_or_without_a_byte_order_mark() {
    let text = utf_16_text();
    let declared = format!("<?xml version=\"1.0\" encoding=\"UTF-16\"?>{text}");
    for (bytes, case) in [
        (
            utf_16(&text, true, true),
            "big endian with a byte order mark",
        ),
        (
            utf_16(&declared, false, true),
            "little endian with a mark and a declaration",
        ),
        (
            utf_16(&declared, true, true),
            "big endian with a mark and a declaration",
        ),
        (
            utf_16(&declared, false, false),
            "little endian with a declaration only",
        ),
        (
            utf_16(&declared, true, false),
            "big endian with a declaration only",
        ),
    ] {
        let report = read_bytes(bytes).unwrap_or_else(|error| panic!("{case}: {error}"));
        assert_eq!(text_values(&report), ["caf\u{e9}"], "{case}");
    }
}

#[test]
fn a_declared_encoding_must_be_the_one_the_document_is_in() {
    let text = utf_16_text();
    let declaring =
        |encoding: &str| format!("<?xml version=\"1.0\" encoding=\"{encoding}\"?>{text}");
    for (bytes, expected) in [
        (
            declaring("UTF-16").into_bytes(),
            "declares the encoding UTF-16 but is in UTF-8",
        ),
        (
            utf_16(&declaring("UTF-8"), false, true),
            "declares the encoding UTF-8 but is in UTF-16LE",
        ),
        (
            utf_16(&declaring("UTF-16BE"), false, true),
            "declares the encoding UTF-16BE but is in UTF-16LE",
        ),
    ] {
        let message = xml_message(&read_bytes(bytes));
        assert!(message.contains(expected), "{expected}: {message}");
    }
}

#[test]
fn single_byte_encodings_are_read_only_for_ascii_documents() {
    let text = utf_16_text();
    let ascii = text.replace("caf\u{e9}", "cafe");
    let declaring = |encoding: &str, body: &str| {
        format!("<?xml version=\"1.0\" encoding=\"{encoding}\"?>{body}").into_bytes()
    };
    for encoding in ["US-ASCII", "ascii", "ISO-8859-1", "windows-1252"] {
        let report = read_bytes(declaring(encoding, &ascii)).unwrap();
        assert_eq!(text_values(&report), ["cafe"], "{encoding}");
    }
    let mut latin = declaring("ISO-8859-1", &ascii);
    let at = latin
        .windows(4)
        .position(|window| window == b"cafe")
        .unwrap();
    latin[at + 3] = 0xE9;
    for (bytes, expected) in [
        (latin, "encoding ISO-8859-1 and holds bytes outside ASCII"),
        (
            declaring("windows-1252", &text),
            "encoding windows-1252 and holds bytes outside ASCII",
        ),
        (
            declaring("Shift_JIS", &ascii),
            "encoding Shift_JIS are not supported",
        ),
        (
            vec![0xFF, 0xFE, 0, 0, b'<', 0, 0, 0],
            "UTF-32 are not supported",
        ),
        (
            utf_16(&text, false, false),
            "UTF-16 without a byte order mark or an XML declaration",
        ),
    ] {
        let message = xml_message(&read_bytes(bytes));
        assert!(message.contains(expected), "{expected}: {message}");
    }
}

#[test]
fn malformed_utf_16_is_rejected_in_order() {
    let text = utf_16_text();
    let mut odd = utf_16(&text, false, true);
    odd.push(b'<');
    let mut lone = utf_16(&text, false, true);
    let at = lone.len() - 2;
    lone.splice(at..at, 0xDC00_u16.to_le_bytes());
    let mut utf_8_after_mark = vec![0xFF, 0xFE];
    utf_8_after_mark.extend(text.as_bytes());
    let cases = [
        (odd, "odd number of bytes"),
        (lone, "unpaired surrogate"),
        (
            utf_16(&text.replace("caf\u{e9}", "caf\u{FFFE}"), false, true),
            "character U+FFFE is not allowed",
        ),
        (
            utf_16(&text.replace("caf\u{e9}", "caf\u{1}"), true, true),
            "character U+0001 is not allowed",
        ),
    ];
    for (bytes, expected) in cases {
        let message = xml_message(&read_bytes(bytes));
        assert!(message.contains(expected), "{expected}: {message}");
    }
    assert!(is_xml_error(&read_bytes(utf_8_after_mark)));
}

#[test]
fn decoded_text_larger_than_the_document_limit_is_rejected() {
    let text = utf_16_text().replace("caf\u{e9}", &"\u{8868}".repeat(4000));
    let bytes = utf_16(&text, false, true);
    let limits = Limits::default().with_max_document_bytes(bytes.len());
    let result = within(SMALL, move || {
        ixtick_core::Reader::new(ixtick_core::transform::TransformRegistry::xbrl_international())
            .with_limits(limits)
            .read(&bytes)
    });
    assert!(
        matches!(
            result,
            Err(Error::LimitExceeded {
                limit: Limit::DocumentBytes,
                ..
            })
        ),
        "{result:?}"
    );
}

#[test]
fn decoded_documents_count_against_the_taxonomy_size_limit() {
    let wide = format!("<!--{}-->", "\u{8868}".repeat(10_000));
    let linkbase = format!("{LINKBASE}{wide}</link:linkbase>");
    let entry = schema(&["lab.xml".to_owned()], &wide);
    let source: HashMap<String, Vec<u8>> = [
        ("file:///filing/ex.xsd", utf_16(&entry, false, true)),
        ("file:///filing/lab.xml", utf_16(&linkbase, true, true)),
    ]
    .into_iter()
    .map(|(url, bytes)| (url.to_owned(), bytes))
    .collect();
    let read: usize = source.values().map(Vec::len).sum();
    let decoded = entry.len() + linkbase.len();
    assert!(read < decoded);
    let limits = Limits::default().with_max_taxonomy_bytes(read);
    let result = within(SMALL, move || {
        TaxonomyLoader::new(&source)
            .with_limits(limits)
            .load(&["ex.xsd".to_owned()], BASE)
            .map(|taxonomy| taxonomy.documents)
    });
    assert!(
        matches!(
            result,
            Err(Error::LimitExceeded {
                limit: Limit::TaxonomyBytes,
                ..
            })
        ),
        "{result:?}"
    );
}

#[test]
fn a_utf_16_catalog_of_a_taxonomy_package_is_read() {
    let catalog = r#"<?xml version="1.0" encoding="UTF-16"?>
      <catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
        <rewriteURI uriStartString="http://example.com/" rewritePrefix="../e/"/>
      </catalog>"#;
    let package = TaxonomyPackage::read(archive(&[
        ("t/META-INF/taxonomyPackage.xml", METADATA),
        ("t/META-INF/catalog.xml", &utf_16(catalog, true, true)),
        ("t/e/ex.xsd", schema(&[], "").as_bytes()),
    ]))
    .unwrap();
    let document = package.document("http://example.com/ex.xsd").unwrap();
    assert!(document.is_some());
}

#[test]
fn decoding_a_document_never_fails_without_an_error() {
    let text = utf_16_text();
    let mut lone = utf_16(&text, true, true);
    lone.extend(0xD800_u16.to_be_bytes());
    for bytes in [
        lone,
        vec![0xFE, 0xFF, 0x00],
        vec![0x00, 0x00, 0xFE, 0xFF],
        vec![0x00, b'<'],
        vec![0xFF, 0xFE],
        Vec::new(),
    ] {
        let decoded = within(SMALL, move || {
            ixtick_core::decode_document(&bytes).map(|text| text.len())
        });
        assert!(
            decoded.is_ok() || matches!(decoded, Err(Error::Xml { .. })),
            "{decoded:?}"
        );
    }
    let utf_8 = text.into_bytes();
    let decoded = ixtick_core::decode_document(&utf_8).unwrap();
    assert!(std::ptr::eq(decoded.as_ref(), utf_8.as_slice()));
    assert_eq!(
        ixtick_core::decode_document(&utf_16(&utf_16_text(), false, true))
            .unwrap()
            .as_ref(),
        utf_8.as_slice()
    );
}

/// The byte offset an error message gives after `at byte`.
fn byte_in(message: &str) -> u64 {
    let (_, after) = message.split_once("at byte ").unwrap();
    let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().unwrap()
}

#[test]
fn positions_in_utf_16_documents_are_byte_offsets_in_the_input() {
    let text = utf_16_text()
        .replace("<body>", "<body>\u{1F600}\r\n")
        .replace("contextRef=\"c\" >", "contextRef=\"c\" bogus=\"1\">");
    let utf_8 = read_bytes(text.clone().into_bytes()).unwrap();
    let in_utf_16 = |offsets: Vec<u64>| -> Vec<u64> {
        offsets
            .into_iter()
            .map(|offset| utf_16_offset(&text, offset))
            .collect()
    };
    let findings = |report: &Report| -> Vec<u64> {
        report
            .findings
            .iter()
            .filter_map(|finding| finding.position)
            .collect()
    };
    assert_eq!(findings(&utf_8).len(), 1, "{:?}", utf_8.findings);
    for big_endian in [false, true] {
        let report = read_bytes(utf_16(&text, big_endian, true)).unwrap();
        assert_eq!(fact_offsets(&report), in_utf_16(fact_offsets(&utf_8)));
        assert_eq!(findings(&report), in_utf_16(findings(&utf_8)));
    }
    let broken = text.replace("caf\u{e9}", "caf\u{FFFE}");
    let position = |result: Result<Report>| match result {
        Err(Error::Xml { position, .. }) => position,
        other => panic!("not an XML error: {other:?}"),
    };
    let in_utf_8 = position(read_bytes(broken.clone().into_bytes()));
    let in_input = position(read_bytes(utf_16(&broken, false, true)));
    assert_eq!(in_input, utf_16_offset(&broken, in_utf_8));
}

#[test]
fn positions_of_a_utf_16_taxonomy_document_are_byte_offsets_in_it() {
    let linkbase = format!("{LINKBASE}\u{1F600}<!--\u{FFFE}--></link:linkbase>");
    let messages = |linkbase: Vec<u8>| -> Vec<String> {
        let source: HashMap<String, Vec<u8>> = HashMap::from([
            (
                "file:///filing/ex.xsd".to_owned(),
                schema(&["lab.xml".to_owned()], "").into_bytes(),
            ),
            ("file:///filing/lab.xml".to_owned(), linkbase),
        ]);
        TaxonomyLoader::new(&source)
            .load(&["ex.xsd".to_owned()], BASE)
            .unwrap()
            .findings
            .into_iter()
            .map(|finding| finding.message)
            .collect()
    };
    let in_utf_8 = messages(linkbase.clone().into_bytes());
    let in_input = messages(utf_16(&linkbase, false, true));
    assert_eq!(in_utf_8.len(), 1, "{in_utf_8:?}");
    assert_eq!(
        byte_in(&in_input[0]),
        utf_16_offset(&linkbase, byte_in(&in_utf_8[0]))
    );
}

#[test]
fn positions_in_a_utf_16_catalog_are_byte_offsets_in_it() {
    let catalog = "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\u{1F600}\u{FFFE}</catalog>";
    let message = |bytes: &[u8]| -> String {
        match TaxonomyPackage::read(archive(&[
            ("t/META-INF/taxonomyPackage.xml", METADATA),
            ("t/META-INF/catalog.xml", bytes),
        ])) {
            Err(Error::InvalidPackage { message, .. }) => message,
            other => panic!("not a package error: {other:?}"),
        }
    };
    let in_utf_8 = byte_in(&message(catalog.as_bytes()));
    let in_input = byte_in(&message(&utf_16(catalog, true, true)));
    assert_eq!(in_input, utf_16_offset(catalog, in_utf_8));
}

#[test]
fn exact_values_with_trailing_zeros_are_read() {
    let report = read("numbers/trailing-zeros-beyond-precision.htm").unwrap();
    let values: Vec<Option<Decimal>> = report
        .facts
        .iter()
        .map(|fact| fact.value.as_numeric())
        .collect();
    assert_eq!(values, [Some(Decimal::ONE)]);
}

#[cfg(feature = "sec")]
#[test]
fn transformations_of_a_regulator_apply_only_when_it_is_chosen() {
    let name = "regulator/sec-transformation-without-profile.htm";
    let error = read(name).unwrap_err();
    assert!(matches!(error, Error::Transform { .. }), "{error:?}");
    assert!(error.to_string().contains("`sec` regulator"), "{error}");
    let sec = ixtick_core::Profile::named("sec").unwrap().reader();
    let report = sec.read(&input(name)).unwrap();
    let values: Vec<Option<Decimal>> = report
        .facts
        .iter()
        .map(|fact| fact.value.as_numeric())
        .collect();
    assert_eq!(values, [Some(Decimal::ONE)]);
}

/// A source that hands out the documents of another and counts their bytes.
struct Counting<'s> {
    inner: &'s dyn DocumentSource,
    bytes: Cell<usize>,
}

impl DocumentSource for Counting<'_> {
    fn document(&self, url: &str) -> std::result::Result<Option<Vec<u8>>, SourceError> {
        let document = self.inner.document(url)?;
        let size = document.as_ref().map_or(0, Vec::len);
        self.bytes.set(self.bytes.get().saturating_add(size));
        Ok(document)
    }
}

fn u16_at(bytes: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

fn u32_at(bytes: &[u8], at: usize) -> usize {
    let value = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    usize::try_from(value).unwrap()
}

/// `archive` with its central directory naming the data of `shared` again under each
/// of `aliases`, which have the length of `shared`'s name: entries that overlap.
fn overlapping(archive: &[u8], shared: &str, aliases: &[String]) -> Vec<u8> {
    let end = archive
        .windows(4)
        .rposition(|window| window == [0x50, 0x4b, 0x05, 0x06])
        .unwrap();
    let entries = u16_at(archive, end + 10);
    let directory_size = u32_at(archive, end + 12);
    let directory = u32_at(archive, end + 16);
    let mut at = directory;
    let record = loop {
        let length =
            46 + u16_at(archive, at + 28) + u16_at(archive, at + 30) + u16_at(archive, at + 32);
        let record = &archive[at..at + length];
        if &record[46..46 + u16_at(archive, at + 28)] == shared.as_bytes() {
            break record;
        }
        at += length;
    };
    let mut patched = archive[..directory + directory_size].to_vec();
    for alias in aliases {
        assert_eq!(alias.len(), shared.len());
        let mut copy = record.to_vec();
        copy[46..46 + alias.len()].copy_from_slice(alias.as_bytes());
        patched.extend(copy);
    }
    let added = aliases.len() * record.len();
    let mut tail = archive[end..].to_vec();
    let count = u16::try_from(entries + aliases.len())
        .unwrap()
        .to_le_bytes();
    tail[8..10].copy_from_slice(&count);
    tail[10..12].copy_from_slice(&count);
    let size = u32::try_from(directory_size + added).unwrap().to_le_bytes();
    tail[12..16].copy_from_slice(&size);
    patched.extend(tail);
    patched
}

#[test]
fn overlapping_entries_are_not_decompressed_again() {
    const COPIES: usize = 64;
    let padding = " ".repeat(1024 * 1024);
    let big = format!("{LINKBASE}{padding}</link:linkbase>");
    let names: Vec<String> = (0..COPIES)
        .map(|index| format!("acme/e/e{index:02}.xml"))
        .collect();
    let references: Vec<String> = (0..COPIES)
        .map(|index| format!("e{index:02}.xml"))
        .collect();
    let entry = schema(&references, "");
    let plain = inline_package(&[
        ("acme/e/ex.xsd", entry.as_bytes()),
        ("acme/e/e00.xml", big.as_bytes()),
    ]);
    let bytes = overlapping(&plain, "acme/e/e00.xml", names.get(1..).unwrap());
    let Ok(package) = ReportPackage::read(PACKAGE_URL, bytes) else {
        return;
    };
    let limit = big.len().saturating_mul(2);
    let (loaded, bytes) = within(LARGE, move || load_counting(&package, PACKAGED_SCHEMA));
    assert!(
        matches!(loaded, Err(Error::LimitExceeded { .. })) || bytes <= limit,
        "decompressed {bytes} bytes from one entry of {} bytes",
        big.len()
    );
}

fn package_code(result: &Result<ReportPackage>) -> Option<&'static str> {
    match result {
        Err(Error::InvalidPackage { code, .. }) => Some(code),
        _ => None,
    }
}

#[test]
fn report_package_json_rejects_signs_in_unicode_escapes() {
    let json =
        r#"{"documentInfo": {"documentType": "https://xbrl.org/report-package/2023/xbr\u+069"}}"#;
    let result = ReportPackage::read(PACKAGE_URL, report_package(json, &[]));
    assert_eq!(package_code(&result), Some("rpe:invalidJSON"));
}

/// Set when this test binary runs again as a child to read a nested JSON on a small
/// stack, so that a stack overflow aborts the child and not the whole run.
const NESTED_JSON_CHILD: &str = "IXTICK_HOSTILE_NESTED_JSON_CHILD";

#[test]
fn report_package_json_at_the_depth_limit_needs_little_stack() {
    if std::env::var_os(NESTED_JSON_CHILD).is_some() {
        let depth = ixtick_core::Limits::default().max_depth.saturating_sub(1);
        let json = format!(
            r#"{}, "x": {}{}}}"#,
            INLINE_PACKAGE,
            "[".repeat(depth),
            "]".repeat(depth)
        );
        let bytes = report_package(&json, &[]);
        let reader = thread::Builder::new()
            .stack_size(128 * 1024)
            .spawn(move || ReportPackage::read(PACKAGE_URL, bytes).map(|_| ()));
        let result = reader.unwrap().join();
        assert!(result.is_ok());
        return;
    }
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "report_package_json_at_the_depth_limit_needs_little_stack",
            "--exact",
        ])
        .env(NESTED_JSON_CHILD, "1")
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
}

/// Set when this test binary runs again as a child to read nested elements on a small
/// stack, so that a stack overflow aborts the child and not the whole run.
const NESTED_ELEMENTS_CHILD: &str = "IXTICK_HOSTILE_NESTED_ELEMENTS_CHILD";

/// Close to the default depth limit, with room for the elements around the nested ones.
const NESTED: usize = 500;

/// Reading one numeric fact without optimizations already takes over 128 KiB, whatever
/// its depth.
const SMALL_STACK_BYTES: usize = if cfg!(debug_assertions) { 256 } else { 64 } * 1024;

/// `content` inside `levels` elements, whose tags `open` writes given the level.
fn nested(levels: usize, open: impl Fn(usize) -> String, close: &str, content: &str) -> String {
    let start: String = (0..levels).map(open).collect();
    format!("{start}{content}{}", close.repeat(levels))
}

fn read_on_a_small_stack(document: Vec<u8>) -> Result<Report> {
    thread::Builder::new()
        .stack_size(SMALL_STACK_BYTES)
        .spawn(move || Reader::default().read(&document))
        .unwrap()
        .join()
        .unwrap()
}

/// The report of a document with `body`, read on a small stack.
fn read_nested(body: &str) -> Result<Report> {
    read_on_a_small_stack(inline(1, "", body).into_bytes())
}

fn nested_facts_are_read() {
    let text = |_: usize| r#"<ix:nonNumeric name="ex:A" contextRef="c0">"#.to_owned();
    let report = read_nested(&nested(NESTED, text, "</ix:nonNumeric>", "x")).unwrap();
    assert_eq!(text_values(&report), ["x"; NESTED]);

    let number = |_: usize| {
        r#"<ix:nonFraction name="ex:N" contextRef="c0" unitRef="u" decimals="0">"#.to_owned()
    };
    let report = read_nested(&nested(NESTED, number, "</ix:nonFraction>", "7")).unwrap();
    assert_eq!(report.facts.len(), NESTED);
    assert!(report.facts.iter().all(|fact| {
        matches!(&fact.value, FactValue::Numeric(number) if number.to_string() == "7")
    }));
}

fn elements_nested_in_a_fact_are_read() {
    let footnote = |level: usize| format!(r#"<ix:footnote id="n{level}" xml:lang="en">"#);
    let ids: Vec<String> = (0..NESTED).map(|level| format!("n{level}")).collect();
    let related = format!(
        r#"<ix:relationship fromRefs="f" toRefs="{}"/>"#,
        ids.join(" ")
    );
    let fact = r#"<ix:nonNumeric id="f" name="ex:A" contextRef="c0">x</ix:nonNumeric>"#;
    let footnotes = nested(NESTED, footnote, "</ix:footnote>", "x");
    let document = inline(1, &related, &format!("{fact}{footnotes}"));
    let report = read_on_a_small_stack(document.into_bytes()).unwrap();
    assert_eq!(report.footnotes.len(), NESTED);
    assert!(report.footnotes.iter().all(|note| note.content == "x"));

    let escaped = |content: &str| {
        format!(
            r#"<ix:nonNumeric name="ex:A" contextRef="c0" escape="true">{content}</ix:nonNumeric>"#
        )
    };
    let markup = nested(NESTED, |_| "<div>".to_owned(), "</div>", "x");
    let report = read_nested(&escaped(&markup)).unwrap();
    assert_eq!(text_values(&report), [markup]);

    let excluded = nested(NESTED, |_| "<ix:exclude>".to_owned(), "</ix:exclude>", "x");
    let report = read_nested(&escaped(&format!("a{excluded}b"))).unwrap();
    assert_eq!(text_values(&report), ["ab"]);
}

fn nested_continuations_are_rejected() {
    let continuation = |level: usize| {
        format!(
            r#"<ix:continuation id="k{level}" continuedAt="k{}">"#,
            level + 1
        )
    };
    let chain = nested(NESTED, continuation, "</ix:continuation>", "x");
    let fact = r#"<ix:nonNumeric name="ex:A" contextRef="c0" continuedAt="k0">x</ix:nonNumeric>"#;
    let result = read_nested(&format!("{fact}{chain}"));
    assert!(matches!(result, Err(Error::DanglingContinuation { .. })));
}

fn nested_headers_are_read() {
    let fact = r#"<ix:nonNumeric name="ex:A" contextRef="c0">x</ix:nonNumeric>"#;
    let headers = nested(
        NESTED / 2,
        |_| "<ix:header><ix:hidden>".to_owned(),
        "</ix:hidden></ix:header>",
        fact,
    );
    let report = read_nested(&headers).unwrap();
    assert_eq!(text_values(&report), ["x"]);
    assert!(report.facts[0].inline.as_ref().unwrap().hidden);
    let misplaced = report
        .findings
        .iter()
        .filter(|finding| finding.message.contains("ix:header is not allowed here"))
        .count();
    assert_eq!(misplaced, NESTED / 2 - 1);
}

fn nested_segment_content_is_read() {
    let content = nested(NESTED, |_| "<ex:a>".to_owned(), "</ex:a>", "");
    let segment = format!("</xbrli:identifier><xbrli:segment>{content}</xbrli:segment>");
    let document = inline(1, "", "").replacen("</xbrli:identifier>", &segment, 1);
    let report = read_on_a_small_stack(document.into_bytes()).unwrap();
    assert_eq!(report.contexts.len(), 1);
}

#[test]
fn elements_nested_to_the_depth_limit_need_little_stack() {
    if std::env::var_os(NESTED_ELEMENTS_CHILD).is_some() {
        nested_facts_are_read();
        elements_nested_in_a_fact_are_read();
        nested_continuations_are_rejected();
        nested_headers_are_read();
        nested_segment_content_is_read();
        return;
    }
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "elements_nested_to_the_depth_limit_need_little_stack",
            "--exact",
        ])
        .env(NESTED_ELEMENTS_CHILD, "1")
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
}

/// Loads `schema` from `source`, returning the result and the bytes it handed out.
fn load_counting(source: &(dyn DocumentSource + Send + Sync), schema: &str) -> (Result<()>, usize) {
    let source = Counting {
        inner: source,
        bytes: Cell::new(0),
    };
    let loaded = TaxonomyLoader::new(&source).load(&[schema.to_owned()], BASE);
    (loaded.map(|_| ()), source.bytes.get())
}

#[test]
fn a_packaged_document_is_read_once_whatever_its_query() {
    const REFERENCES: usize = 64;
    let padding = " ".repeat(1024 * 1024);
    let big = format!("{LINKBASE}{padding}</link:linkbase>");
    let references: Vec<String> = (0..REFERENCES)
        .map(|index| format!("big.xml?{index}"))
        .collect();
    let entry = schema(&references, "");
    let distinct = entry.len().saturating_add(big.len());
    let report_package = ReportPackage::read(
        PACKAGE_URL,
        inline_package(&[
            ("acme/e/ex.xsd", entry.as_bytes()),
            ("acme/e/big.xml", big.as_bytes()),
        ]),
    )
    .unwrap();
    let catalog = br#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
        <rewriteURI uriStartString="http://example.com/" rewritePrefix="../e/"/>
      </catalog>"#;
    let taxonomy_package = TaxonomyPackage::read(archive(&[
        ("t/META-INF/taxonomyPackage.xml", METADATA),
        ("t/META-INF/catalog.xml", catalog),
        ("t/e/ex.xsd", entry.as_bytes()),
        ("t/e/big.xml", big.as_bytes()),
    ]))
    .unwrap();
    let (from_report_package, from_taxonomy_package) = within(LARGE, move || {
        (
            load_counting(&report_package, PACKAGED_SCHEMA),
            load_counting(&taxonomy_package, "http://example.com/ex.xsd"),
        )
    });
    for (loaded, bytes) in [from_report_package, from_taxonomy_package] {
        assert!(
            matches!(loaded, Err(Error::LimitExceeded { .. })) || bytes <= distinct,
            "read {bytes} bytes from {distinct} bytes of distinct documents"
        );
    }
}

#[test]
fn facts_of_undeclared_concepts_are_reported() {
    let report = read("semantic/undeclared-concepts/r.htm").unwrap();
    let source = HashMap::from([(
        "file:///filing/ex.xsd".to_owned(),
        input("semantic/undeclared-concepts/ex.xsd"),
    )]);
    let taxonomy = ixtick_core::load_taxonomy(&report, "file:///filing/r.htm", &source).unwrap();
    let findings = ixtick_core::validate(&report, &taxonomy).unwrap();
    let messages: Vec<&str> = findings
        .iter()
        .chain(&report.findings)
        .chain(&taxonomy.findings)
        .map(|finding| finding.message.as_str())
        .collect();
    for concept in ["ex:Undeclared", "ex:Assets\u{200b}"] {
        assert!(
            messages.iter().any(|message| message.contains(concept)),
            "no finding names {concept:?}: {messages:?}"
        );
    }
}

/// The rules of validating the undeclared concepts document with `ex:Undeclared`
/// renamed `fake:Assets`, `schema_ref` added to its schema references and `ex.xsd`
/// importing `import`, with the taxonomy loaded completely or not.
fn fake_concept_rules(schema_ref: &str, import: &str, complete: bool) -> Vec<Rule> {
    let document = String::from_utf8(input("semantic/undeclared-concepts/r.htm"))
        .unwrap()
        .replace(
            r#"<link:schemaRef xlink:type="simple" xlink:href="ex.xsd"/>"#,
            &format!(r#"<link:schemaRef xlink:type="simple" xlink:href="ex.xsd"/>{schema_ref}"#),
        )
        .replace(
            r#"xmlns:ex="urn:ex""#,
            r#"xmlns:ex="urn:ex" xmlns:fake="urn:fake""#,
        )
        .replace("ex:Undeclared", "fake:Assets");
    let report = ixtick_core::read_inline(document.as_bytes()).unwrap();
    let schema = String::from_utf8(input("semantic/undeclared-concepts/ex.xsd"))
        .unwrap()
        .replace("<xs:element", &format!("{import}<xs:element"));
    let source = HashMap::from([("file:///filing/ex.xsd".to_owned(), schema.into_bytes())]);
    let loader = TaxonomyLoader::new(&source);
    let loader = if complete { loader.complete() } else { loader };
    let taxonomy = loader
        .load(&report.schema_refs, "file:///filing/r.htm")
        .unwrap();
    let findings = ixtick_core::validate(&report, &taxonomy).unwrap();
    let mut rules: Vec<Rule> = taxonomy
        .findings
        .iter()
        .chain(&findings)
        .map(|finding| finding.rule)
        .collect();
    rules.sort_by_key(|rule| rule.code());
    rules
}

#[test]
fn a_reference_to_a_missing_document_does_not_hide_undeclared_concepts() {
    let schema_ref =
        r#"<link:schemaRef xlink:type="simple" xlink:href="https://example.com/absent.xsd"/>"#;
    let undeclared = [Rule::UndeclaredConcept, Rule::UndeclaredConcept];
    assert_eq!(fake_concept_rules(schema_ref, "", false), undeclared);
    let mut complete = vec![Rule::TaxonomyDocumentUnreadable];
    complete.extend(undeclared);
    complete.sort_by_key(|rule| rule.code());
    assert_eq!(fake_concept_rules(schema_ref, "", true), complete);
}

#[test]
fn an_import_of_a_missing_schema_leaves_concepts_unchecked_only_when_exploring() {
    let import =
        r#"<xs:import namespace="urn:absent" schemaLocation="https://example.com/absent.xsd"/>"#;
    // Exploring, the missing schema may import urn:fake: a warning, but ex:Assets with
    // a zero-width space is still in a namespace a schema read declares.
    assert_eq!(
        fake_concept_rules("", import, false),
        [Rule::ConceptsNotChecked, Rule::UndeclaredConcept]
    );
    let mut complete = vec![
        Rule::TaxonomyDocumentUnreadable,
        Rule::UndeclaredConcept,
        Rule::UndeclaredConcept,
    ];
    complete.sort_by_key(|rule| rule.code());
    assert_eq!(fake_concept_rules("", import, true), complete);
}

#[test]
fn a_complete_taxonomy_leaves_out_only_the_listed_xbrl_international_schemas() {
    let listed = r#"<xs:import namespace="http://www.xbrl.org/2003/instance"
        schemaLocation="http://www.xbrl.org/2003/xbrl-instance-2003-12-31.xsd"/>"#;
    let undeclared = vec![Rule::UndeclaredConcept, Rule::UndeclaredConcept];
    assert_eq!(fake_concept_rules("", listed, true), undeclared);
    for unlisted in [
        "http://www.xbrl.org/2003/absent.xsd",
        "https://www.xbrl.org/2003/xbrl-instance-2003-12-31.xsd.bak",
        "http://xbrl.org/2003/xbrl-instance-2003-12-31.xsd",
    ] {
        let import = format!(r#"<xs:import namespace="urn:absent" schemaLocation="{unlisted}"/>"#);
        let mut complete = vec![Rule::TaxonomyDocumentUnreadable];
        complete.extend(&undeclared);
        complete.sort_by_key(|rule| rule.code());
        assert_eq!(
            fake_concept_rules("", &import, true),
            complete,
            "{unlisted}"
        );
    }
}

#[test]
fn a_missing_document_of_a_complete_taxonomy_names_it_and_its_package() {
    let source: HashMap<String, Vec<u8>> = HashMap::new();
    let taxonomy = TaxonomyLoader::new(&source)
        .complete()
        .load(&["ex.xsd".to_owned()], "file:///filing/r.htm")
        .unwrap();
    let messages: Vec<&str> = taxonomy
        .findings
        .iter()
        .map(|finding| finding.message.as_str())
        .collect();
    assert_eq!(
        messages,
        ["file:///filing/ex.xsd was not supplied: pass the taxonomy package that holds it"]
    );
}

#[test]
fn facts_of_schemas_not_supplied_are_left_unchecked_and_said_so() {
    let gaap = "https://xbrl.fasb.org/us-gaap/2026/elts/us-gaap-2026.xsd";
    let dei = "https://xbrl.sec.gov/dei/2026/dei-2026.xsd";
    let schema = format!(
        r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="urn:ex">
           <xs:import namespace="http://fasb.org/us-gaap/2026" schemaLocation="{gaap}"/>
           <xs:import namespace="http://xbrl.sec.gov/dei/2026" schemaLocation="{dei}"/>
           </xs:schema>"#
    );
    let document = String::from_utf8(input("semantic/undeclared-concepts/r.htm"))
        .unwrap()
        .replace(
            r#"xmlns:ex="urn:ex""#,
            r#"xmlns:ex="urn:ex" xmlns:us-gaap="http://fasb.org/us-gaap/2026"
               xmlns:dei="http://xbrl.sec.gov/dei/2026""#,
        )
        .replace(
            "ex:Assets\u{200b}",
            "dei:EntityCommonStockSharesOutstanding",
        )
        .replace("ex:Undeclared", "us-gaap:Liabilities")
        .replace("ex:Assets", "us-gaap:Assets");
    let report = ixtick_core::read_inline(document.as_bytes()).unwrap();
    let source = HashMap::from([("file:///filing/ex.xsd".to_owned(), schema.into_bytes())]);
    let taxonomy = ixtick_core::load_taxonomy(&report, "file:///filing/r.htm", &source).unwrap();
    let findings = ixtick_core::validate(&report, &taxonomy).unwrap();
    let rules: Vec<(Rule, &str)> = findings
        .iter()
        .map(|finding| (finding.rule, finding.message.as_str()))
        .collect();
    assert_eq!(
        rules.iter().map(|(rule, _)| *rule).collect::<Vec<_>>(),
        [Rule::ConceptsNotChecked, Rule::ConceptsNotChecked],
        "{rules:?}"
    );
    assert!(rules.iter().any(|(_, message)| message.contains(gaap)));
    assert!(rules.iter().any(|(_, message)| message.contains(dei)));
}
