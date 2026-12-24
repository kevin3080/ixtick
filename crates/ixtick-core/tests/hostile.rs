//! Checks the property of every attack in the hostile corpus (`fuzz/hostile/`, see its
//! README) and of attacks too large to commit, which are generated here. Each attack
//! runs with a time limit.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails loudly on purpose"
)]

use std::{
    cell::Cell,
    collections::HashMap,
    fmt::Write as _,
    fs,
    io::{Cursor, Write as _},
    path::{Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

use ixtick_core::{
    CalculationMode, DocumentSet, DocumentSource, Error, FactValue, Limit, Limits, Reader, Report,
    ReportPackage, Result, Rule, SourceError, Taxonomy, TaxonomyLoader, TaxonomyPackage, Validator,
};
use rust_decimal::Decimal;
use zip::{ZipWriter, write::SimpleFileOptions};

/// Generous for a debug build reading a small input, far below what a superlinear
/// algorithm needs on the generated attacks.
const SMALL: Duration = Duration::from_secs(10);
const LARGE: Duration = Duration::from_secs(30);

fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/hostile")
}

fn input(name: &str) -> Vec<u8> {
    fs::read(corpus().join(name)).unwrap()
}

/// Runs `work` on another thread, failing when it panics or takes longer than `limit`.
fn within<T: Send + 'static>(limit: Duration, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || sender.send(work()).unwrap_or_default());
    match receiver.recv_timeout(limit) {
        Ok(value) => value,
        Err(RecvTimeoutError::Timeout) => panic!("took longer than {limit:?}"),
        Err(RecvTimeoutError::Disconnected) => panic!("panicked"),
    }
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

fn text_values(report: &Report) -> Vec<&str> {
    report
        .facts
        .iter()
        .filter_map(|fact| match &fact.value {
            FactValue::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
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

/// Whether `result` failed in the document whose URL ends with `name`, with an error
/// that `holds`.
fn in_document(result: &Result<Report>, name: &str, holds: fn(&Error) -> bool) -> bool {
    matches!(result, Err(Error::InDocument { document, error }) if document.ends_with(name) && holds(error))
}

/// Reads `documents` as a document set, each under `file:///set/<name>`, with `limits`.
fn read_set(documents: Vec<(String, Vec<u8>)>, limits: Limits) -> Result<Report> {
    within(LARGE, move || {
        let set = documents
            .iter()
            .fold(DocumentSet::new(), |set, (name, bytes)| {
                set.with_document(format!("file:///set/{name}"), bytes)
            });
        Reader::default()
            .with_limits(limits)
            .read_document_set(&set)
    })
}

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

const SET_HEAD: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:xbrli="http://www.xbrl.org/2003/instance" xmlns:link="http://www.xbrl.org/2003/linkbase" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:ex="urn:ex"><body>
<ix:header><ix:references><link:schemaRef xlink:type="simple" xlink:href="ex.xsd"/></ix:references><ix:resources><xbrli:context id="c"><xbrli:entity><xbrli:identifier scheme="urn:s">1</xbrli:identifier></xbrli:entity><xbrli:period><xbrli:instant>2026-12-31</xbrli:instant></xbrli:period></xbrli:context></ix:resources></ix:header>"#;

/// A document of a set with `body`, which declares the prefixes the corpus uses.
fn set_document(body: &str) -> Vec<u8> {
    format!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:ex="urn:ex"><body>{body}</body></html>"#
    )
    .into_bytes()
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
fn a_continuation_chain_through_every_document_reads_in_linear_time() {
    let documents_count = Limits::default().max_set_documents - 1;
    let per_document = 100;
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
    let report = read_set(documents, Limits::default()).unwrap();
    let expected = 1 + documents_count * per_document;
    assert_eq!(
        text_values(&report).first().map(|text| text.len()),
        Some(expected)
    );
}

#[test]
fn identifiers_of_many_documents_are_checked_in_linear_time() {
    let documents_count = Limits::default().max_set_documents - 2;
    let per_document = 50;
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
    let result = read_set(documents, Limits::default());
    assert!(
        in_document(&result, "999-clash.htm", |error| matches!(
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

/// The text of the UTF-16 document of the corpus, without its byte order mark.
fn utf_16_text() -> String {
    let bytes = input("encoding/utf-16.htm");
    let units: Vec<u16> = bytes[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    String::from_utf16(&units).unwrap()
}

/// `text` in UTF-16 of the byte order `big_endian`, after a byte order mark if `bom`.
fn utf_16(text: &str, big_endian: bool, bom: bool) -> Vec<u8> {
    let units = bom.then_some(0xFEFF).into_iter().chain(text.encode_utf16());
    units
        .flat_map(|unit| {
            if big_endian {
                unit.to_be_bytes()
            } else {
                unit.to_le_bytes()
            }
        })
        .collect()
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

/// The length of the byte order mark the UTF-16 documents of these tests start with.
const UTF_16_BOM_BYTES: u64 = 2;

/// The text of `text` before its byte `offset` in UTF-8, which must fall on a character
/// boundary.
fn utf_8_prefix(text: &str, offset: u64) -> &str {
    usize::try_from(offset)
        .ok()
        .and_then(|end| text.get(..end))
        .unwrap_or_else(|| panic!("byte {offset} is not a character boundary of the text"))
}

/// The offset in `text` written in UTF-16 after a byte order mark of the byte at
/// `offset` of `text` in UTF-8.
fn utf_16_offset(text: &str, offset: u64) -> u64 {
    let units = u64::try_from(utf_8_prefix(text, offset).encode_utf16().count()).unwrap();
    UTF_16_BOM_BYTES + 2 * units
}

/// The byte offset an error message gives after `at byte`.
fn byte_in(message: &str) -> u64 {
    let (_, after) = message.split_once("at byte ").unwrap();
    let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().unwrap()
}

fn fact_offsets(report: &Report) -> Vec<u64> {
    report
        .facts
        .iter()
        .filter_map(|fact| fact.inline.as_ref().map(|inline| inline.offset))
        .collect()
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
fn positions_of_many_facts_in_a_utf_16_document_are_translated_in_linear_time() {
    let facts = 20_000;
    let fact = "<ix:nonNumeric name=\"ex:T\" contextRef=\"c\">\u{1F600}</ix:nonNumeric>\n";
    let text = utf_16_text().replace(
        "<ix:nonNumeric name=\"ex:T\" contextRef=\"c\" >caf\u{e9}</ix:nonNumeric>",
        &fact.repeat(facts),
    );
    let bytes = utf_16(&text, false, true);
    let report = within(SMALL, move || ixtick_core::read_inline(&bytes)).unwrap();
    let offsets = fact_offsets(&report);
    assert_eq!(offsets.len(), facts);
    let last = text.rfind("<ix:nonNumeric").unwrap() as u64;
    assert_eq!(offsets.last().copied(), Some(utf_16_offset(&text, last)));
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
fn many_lines_and_columns_are_found_in_linear_time() {
    let line = "<a>\u{1F600}\u{e9}</a>\r\n";
    let bytes = utf_16(&line.repeat(100_000), true, true);
    let length = bytes.len() as u64;
    let offsets: Vec<u64> = (0..200_000)
        .map(|index| length - 1 - index * 7 % length)
        .collect();
    let places = within(SMALL, move || ixtick_core::line_columns(&bytes, &offsets));
    assert_eq!(places.len(), 200_000);
    assert_eq!(
        places[0],
        ixtick_core::LineColumn {
            line: 100_001,
            column: 1
        }
    );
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

fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        writer
            .start_file(*name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(content).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

const METADATA: &[u8] = br#"<tp:taxonomyPackage xmlns:tp="http://xbrl.org/2016/taxonomy-package">
    <tp:identifier>urn:hostile</tp:identifier><tp:name>Hostile</tp:name>
  </tp:taxonomyPackage>"#;

/// The members of the `reportPackage.json` of an Inline XBRL report package, without
/// the closing brace, so that tests can add more.
const INLINE_PACKAGE: &str =
    r#"{"documentInfo": {"documentType": "https://xbrl.org/report-package/2023/xbri"}"#;

const PACKAGE_URL: &str = "file:///filings/acme.xbri";

/// The URL of the extension schema of the packages of [`packaged_taxonomy`].
const PACKAGED_SCHEMA: &str = "file:///filings/acme.xbri/acme/e/ex.xsd";

/// A report package with `json` as its `reportPackage.json`, one Inline XBRL report
/// and `files`.
fn report_package(json: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut entries: Vec<(&str, &[u8])> = vec![
        ("acme/META-INF/reportPackage.json", json.as_bytes()),
        ("acme/reports/acme.xhtml", b"<html/>"),
    ];
    entries.extend_from_slice(files);
    archive(&entries)
}

/// An Inline XBRL report package holding `files`.
fn inline_package(files: &[(&str, &[u8])]) -> Vec<u8> {
    report_package(&format!("{INLINE_PACKAGE}}}"), files)
}

/// An Inline XBRL report package that is also a taxonomy package with `catalog`,
/// whose extension schema is `schema`.
fn packaged_taxonomy(catalog: &str, schema: &str) -> Vec<u8> {
    inline_package(&[
        ("acme/META-INF/taxonomyPackage.xml", METADATA),
        ("acme/META-INF/catalog.xml", catalog.as_bytes()),
        ("acme/e/ex.xsd", schema.as_bytes()),
    ])
}

/// Reads the package `bytes` and loads the taxonomy of [`PACKAGED_SCHEMA`] from it,
/// within the time limit for large inputs.
fn load_packaged_schema(bytes: Vec<u8>) -> Result<Taxonomy> {
    within(LARGE, move || {
        let package = ReportPackage::read(PACKAGE_URL, bytes)?;
        TaxonomyLoader::new(&package).load(&[PACKAGED_SCHEMA.to_owned()], BASE)
    })
}

/// A catalog rewriting each of `starts` to the folder `a`.
fn catalog(starts: impl IntoIterator<Item = String>) -> String {
    let mut catalog =
        String::from(r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">"#);
    for start in starts {
        write!(
            catalog,
            r#"<rewriteURI uriStartString="{start}" rewritePrefix="../a/"/>"#
        )
        .unwrap();
    }
    catalog.push_str("</catalog>");
    catalog
}

#[test]
fn report_package_json_with_many_keys_is_read_in_linear_time() {
    const KEYS: usize = 160_000;
    let mut json = INLINE_PACKAGE.to_owned();
    for index in 0..KEYS {
        write!(json, r#", "k{index}": 0"#).unwrap();
    }
    json.push('}');
    let bytes = report_package(&json, &[]);
    let package = within(LARGE, move || {
        ReportPackage::read(PACKAGE_URL, bytes).map(|_| ())
    });
    assert!(package.is_ok());
}

const BASE: &str = "file:///filing/r.htm";

const LINKBASE: &str = r#"<link:linkbase xmlns:link="http://www.xbrl.org/2003/linkbase"
    xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
    xmlns:xml="http://www.w3.org/XML/1998/namespace">"#;

fn schema(linkbases: &[String], elements: &str) -> String {
    let mut references = String::new();
    for href in linkbases {
        write!(
            references,
            r#"<link:linkbaseRef xlink:type="simple" xlink:href="{href}"
                xlink:arcrole="http://www.w3.org/1999/xlink/properties/linkbase"/>"#
        )
        .unwrap();
    }
    format!(
        r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
            xmlns:xbrli="http://www.xbrl.org/2003/instance"
            xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
            xmlns:link="http://www.xbrl.org/2003/linkbase"
            xmlns:xlink="http://www.w3.org/1999/xlink" targetNamespace="urn:ex">
          <xs:annotation><xs:appinfo>{references}</xs:appinfo></xs:annotation>
          {elements}
        </xs:schema>"#
    )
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

/// A catalog with `rewrites` distinct start strings.
fn large_catalog(rewrites: usize) -> String {
    catalog((0..rewrites).map(|index| format!("http://example.com/{index}/")))
}

#[test]
fn rewrites_of_a_large_catalog_are_read_in_linear_time() {
    let catalog = large_catalog(160_000);
    let bytes = archive(&[
        ("t/META-INF/taxonomyPackage.xml", METADATA),
        ("t/META-INF/catalog.xml", catalog.as_bytes()),
    ]);
    let package = within(LARGE, move || TaxonomyPackage::read(bytes).map(|_| ()));
    assert!(package.is_ok());
}

#[test]
fn the_large_catalog_of_a_report_package_is_read_in_linear_time() {
    const DOCUMENTS: usize = 4_000;
    let catalog = large_catalog(160_000);
    let references: Vec<String> = (0..DOCUMENTS)
        .map(|index| format!("http://example.com/{index}/missing.xml"))
        .collect();
    let loaded = load_packaged_schema(packaged_taxonomy(&catalog, &schema(&references, "")));
    assert_eq!(loaded.unwrap().missing.len(), DOCUMENTS);
}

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

fn filing(documents: [(&str, String); 2]) -> HashMap<String, Vec<u8>> {
    documents
        .into_iter()
        .map(|(name, content)| (format!("file:///filing/{name}"), content.into_bytes()))
        .collect()
}

#[test]
fn unresolved_locators_resolve_in_linear_time() {
    const LOCATORS: usize = 40_000;
    let mut links = String::from(LINKBASE);
    links.push_str(
        r#"<link:labelLink xlink:type="extended" xlink:role="http://www.xbrl.org/2003/role/link">"#,
    );
    for index in 0..LOCATORS {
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
    let taxonomy = within(LARGE, move || {
        TaxonomyLoader::new(&source).load(&["ex.xsd".to_owned()], BASE)
    });
    assert_eq!(taxonomy.unwrap().findings.len(), LOCATORS);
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

#[test]
fn dimensional_checks_share_work_between_primary_items() {
    const PRIMARY_ITEMS: usize = 1_000;
    const MEMBERS: usize = 10_000;
    let mut taxonomy = Dimensional::default();
    taxonomy.concept("Cube", "xbrldt:hypercubeItem", true);
    taxonomy.concept("Dim", "xbrldt:dimensionItem", true);
    taxonomy.concept("Dom", "xbrli:item", true);
    for index in 0..PRIMARY_ITEMS {
        let name = format!("P{index}");
        taxonomy.concept(&name, "xbrli:item", false);
        taxonomy.arc("all", &name, "Cube");
    }
    taxonomy.arc("hypercube-dimension", "Cube", "Dim");
    taxonomy.arc("dimension-domain", "Dim", "Dom");
    taxonomy.chain("Dom", MEMBERS);
    assert_eq!(taxonomy.validate().unwrap(), []);
}

#[test]
fn nested_primary_items_are_checked_in_linear_time() {
    const PRIMARY_ITEMS: usize = 10_000;
    let mut taxonomy = Dimensional::default();
    taxonomy.concept("Cube", "xbrldt:hypercubeItem", true);
    taxonomy.concept("Dim", "xbrldt:dimensionItem", true);
    taxonomy.concept("Dom", "xbrli:item", true);
    taxonomy.arc("hypercube-dimension", "Cube", "Dim");
    taxonomy.arc("dimension-domain", "Dim", "Dom");
    for index in 0..PRIMARY_ITEMS {
        let name = format!("P{index}");
        taxonomy.concept(&name, "xbrli:item", false);
        taxonomy.arc("all", &name, "Cube");
        if let Some(above) = index.checked_sub(1) {
            taxonomy.arc("domain-member", &format!("P{above}"), &name);
        }
    }
    assert_eq!(taxonomy.validate().unwrap(), []);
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

/// An Inline XBRL document referring to `ex.xsd`, with one context per entity
/// identifier up to `contexts`, a unit `u`, and `resources` and `body` added as they
/// are.
fn inline(contexts: usize, resources: &str, body: &str) -> String {
    let mut document = String::from(
        r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
            xmlns:xbrli="http://www.xbrl.org/2003/instance" xmlns:link="http://www.xbrl.org/2003/linkbase"
            xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
            xmlns:ex="urn:ex" xml:lang="en"><body><ix:header><ix:references>
            <link:schemaRef xlink:type="simple" xlink:href="ex.xsd"/></ix:references><ix:resources>"#,
    );
    for index in 0..contexts {
        write!(
            document,
            r#"<xbrli:context id="c{index}"><xbrli:entity><xbrli:identifier scheme="urn:s">{index}</xbrli:identifier>
            </xbrli:entity><xbrli:period><xbrli:instant>2026-12-31</xbrli:instant></xbrli:period>
            </xbrli:context>"#
        )
        .unwrap();
    }
    write!(
        document,
        r#"<xbrli:unit id="u"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>{resources}
        </ix:resources></ix:header>{body}</body></html>"#
    )
    .unwrap();
    document
}

fn fact(name: &str, context: usize, attributes: &str) -> String {
    format!(
        r#"<ix:nonFraction name="ex:{name}" contextRef="c{context}" unitRef="u" decimals="0"
            {attributes}>1</ix:nonFraction>"#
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

#[test]
fn facts_of_nested_primary_items_are_checked_in_linear_time() {
    const PRIMARY_ITEMS: usize = 3_000;
    const CONTEXTS: usize = 6_000;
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
    let arc = |arcrole: &str, from: &str, to: &str, extra: &str| {
        format!(
            r#"<link:definitionArc xlink:type="arc" xlink:from="{from}" xlink:to="{to}"
                xlink:arcrole="http://xbrl.org/int/dim/arcrole/{arcrole}" {extra}/>"#
        )
    };
    links.push_str(&arc(
        "all",
        "P0",
        "Cube",
        r#"xbrldt:contextElement="segment""#,
    ));
    links.push_str(&arc("hypercube-dimension", "Cube", "Dim", ""));
    links.push_str(&arc("dimension-domain", "Dim", "Dom", ""));
    links.push_str(&arc("dimension-default", "Dim", "Dom", ""));
    for index in 0..=PRIMARY_ITEMS {
        let name = format!("P{index}");
        elements.push_str(&monetary(&name));
        links.push_str(&locator(&name));
        if index > 0 {
            links.push_str(&arc("domain-member", &format!("P{}", index - 1), &name, ""));
        }
    }
    let bottom = format!("P{PRIMARY_ITEMS}");
    let body: String = (0..CONTEXTS)
        .map(|context| fact(&bottom, context, ""))
        .collect();
    let findings = validate_filing(
        &elements,
        ("definitionLink", &links),
        &inline(CONTEXTS, "", &body),
        Validator::new(),
    );
    assert_eq!(findings.unwrap(), []);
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
    let arc = |arcrole: &str, from: &str, to: &str, extra: &str| {
        format!(
            r#"<link:definitionArc xlink:type="arc" xlink:from="{from}" xlink:to="{to}"
                xlink:arcrole="http://xbrl.org/int/dim/arcrole/{arcrole}" {extra}/>"#
        )
    };
    links.push_str(&arc("hypercube-dimension", "Cube", "Dim", ""));
    links.push_str(&arc("dimension-domain", "Dim", "Dom", ""));
    links.push_str(&arc("dimension-default", "Dim", "Dom", ""));
    let mut body = String::new();
    for index in 0..PRIMARY_ITEMS {
        let name = format!("P{index}");
        elements.push_str(&monetary(&name));
        links.push_str(&locator(&name));
        let segment = r#"xbrldt:contextElement="segment""#;
        links.push_str(&arc("all", &name, "Cube", segment));
        if let Some(above) = index.checked_sub(1) {
            links.push_str(&arc("domain-member", &format!("P{above}"), &name, ""));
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

#[test]
fn a_total_with_many_items_is_checked_in_linear_time() {
    assert_eq!(
        total_without_items(40_000, 1, Validator::new()).unwrap(),
        []
    );
}

#[test]
fn relationships_with_many_references_are_checked_in_linear_time() {
    const RELATIONSHIPS: usize = 20;
    const REFERENCES: usize = 10_000;
    let mut body = String::new();
    for index in 0..REFERENCES {
        body.push_str(&fact("T", 0, &format!(r#"id="f{index}""#)));
        write!(body, r#"<ix:footnote id="n{index}">x</ix:footnote>"#).unwrap();
    }
    let from: Vec<String> = (0..REFERENCES).map(|index| format!("f{index}")).collect();
    let to: Vec<String> = (0..REFERENCES).map(|index| format!("n{index}")).collect();
    let relationship = format!(
        r#"<ix:relationship fromRefs="{}" toRefs="{}"/>"#,
        from.join(" "),
        to.join(" ")
    );
    let findings = validate_filing(
        &monetary("T"),
        ("calculationLink", &locator("T")),
        &inline(1, &relationship.repeat(RELATIONSHIPS), &body),
        Validator::new(),
    );
    assert!(findings.is_ok());
}

#[test]
fn facts_of_many_other_targets_are_counted_in_linear_time() {
    const FACTS: usize = 50_000;
    let body: String = (0..FACTS)
        .map(|index| fact("T", 0, &format!(r#"target="t{index}""#)))
        .collect();
    let document = inline(1, "", &body);
    let report = within(LARGE, move || ixtick_core::read_inline(document.as_bytes()));
    let report = report.unwrap();
    assert_eq!(report.facts.len(), 0);
    assert_eq!(report.warnings.len(), FACTS);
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
