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
    fmt::Write as _,
    fs,
    io::{Cursor, Write as _},
    path::{Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

use ixtick_core::{
    Error, FactValue, Report, ReportPackage, Result,
    dts::{DocumentSource, SourceError},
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
            FactValue::Nil | FactValue::Numeric(_) => None,
        })
        .collect()
}

/// The property an attack must keep, checked on the result of reading it.
type Property = fn(&Result<Report>) -> bool;

/// Corpus inputs read as an Inline XBRL document, each with the property it must keep.
const DOCUMENTS: [(&str, Property); 20] = [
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
const CHECKED_ELSEWHERE: [&str; 3] = [
    "semantic/duplicate-context.htm",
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
            || CHECKED_ELSEWHERE
                .iter()
                .any(|name| file == *name || (name.ends_with('/') && file.starts_with(name)))
    };
    let unchecked: Vec<&String> = files.iter().filter(|file| !checked(file)).collect();
    assert!(unchecked.is_empty(), "no test checks {unchecked:?}");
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

const INLINE_PACKAGE: &str =
    r#"{"documentInfo": {"documentType": "https://xbrl.org/report-package/2023/xbri"}"#;

#[test]
fn report_package_json_with_many_keys_is_read_in_linear_time() {
    const KEYS: usize = 160_000;
    let mut json = INLINE_PACKAGE.to_owned();
    for index in 0..KEYS {
        write!(json, r#", "k{index}": 0"#).unwrap();
    }
    json.push('}');
    let bytes = archive(&[
        ("acme/META-INF/reportPackage.json", json.as_bytes()),
        ("acme/reports/acme.xhtml", b"<html/>"),
    ]);
    let package = within(LARGE, move || {
        ReportPackage::read("file:///filings/acme.xbri", bytes).map(|_| ())
    });
    assert!(package.is_ok());
}
