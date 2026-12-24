//! Inputs and helpers shared by the hostile tests and the timed tests.

use std::{
    collections::HashMap,
    fmt::Write as _,
    fs,
    io::{Cursor, Write as _},
    path::{Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

use ixtick_core::{DocumentSet, Error, FactValue, Limits, Reader, Report, Result};
use zip::{ZipWriter, write::SimpleFileOptions};

pub fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/hostile")
}

pub fn input(name: &str) -> Vec<u8> {
    fs::read(corpus().join(name)).unwrap()
}

/// An Inline XBRL report package holding `files`.
pub fn inline_package(files: &[(&str, &[u8])]) -> Vec<u8> {
    report_package(&format!("{INLINE_PACKAGE}}}"), files)
}

/// Generous for a debug build reading a small input, far below what a superlinear
/// algorithm needs on the generated attacks.
pub const SMALL: Duration = Duration::from_secs(10);
/// For a large input: in a debug build, or in a release build under the timed job.
pub const LARGE: Duration = Duration::from_secs(30);

/// Runs `work` on another thread, failing when it panics or, if the test binary asserts
/// time (`crate::asserts_time`), when it takes longer than `limit`.
pub fn within<T: Send + 'static>(limit: Duration, work: impl FnOnce() -> T + Send + 'static) -> T {
    if !crate::asserts_time() {
        return work();
    }
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || sender.send(work()).unwrap_or_default());
    match receiver.recv_timeout(limit) {
        Ok(value) => value,
        Err(RecvTimeoutError::Timeout) => panic!("took longer than {limit:?}"),
        Err(RecvTimeoutError::Disconnected) => panic!("panicked"),
    }
}

pub fn text_values(report: &Report) -> Vec<&str> {
    report
        .facts
        .iter()
        .filter_map(|fact| match &fact.value {
            FactValue::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// Whether `result` failed in the document whose URL ends with `name`, with an error
/// that `holds`.
pub fn in_document(result: &Result<Report>, name: &str, holds: fn(&Error) -> bool) -> bool {
    matches!(result, Err(Error::InDocument { document, error }) if document.ends_with(name) && holds(error))
}

/// Reads `documents` as a document set, each under `file:///set/<name>`, with `limits`.
pub fn read_set(documents: Vec<(String, Vec<u8>)>, limits: Limits) -> Result<Report> {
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

pub const SET_HEAD: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:xbrli="http://www.xbrl.org/2003/instance" xmlns:link="http://www.xbrl.org/2003/linkbase" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:ex="urn:ex"><body>
<ix:header><ix:references><link:schemaRef xlink:type="simple" xlink:href="ex.xsd"/></ix:references><ix:resources><xbrli:context id="c"><xbrli:entity><xbrli:identifier scheme="urn:s">1</xbrli:identifier></xbrli:entity><xbrli:period><xbrli:instant>2026-12-31</xbrli:instant></xbrli:period></xbrli:context></ix:resources></ix:header>"#;

/// A document of a set with `body`, which declares the prefixes the corpus uses.
pub fn set_document(body: &str) -> Vec<u8> {
    format!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:ex="urn:ex"><body>{body}</body></html>"#
    )
    .into_bytes()
}

/// The text of the UTF-16 document of the corpus, without its byte order mark.
pub fn utf_16_text() -> String {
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
pub fn utf_16(text: &str, big_endian: bool, bom: bool) -> Vec<u8> {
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

/// The length of the byte order mark the UTF-16 documents of these tests start with.
pub const UTF_16_BOM_BYTES: u64 = 2;

/// The text of `text` before its byte `offset` in UTF-8, which must fall on a character
/// boundary.
pub fn utf_8_prefix(text: &str, offset: u64) -> &str {
    usize::try_from(offset)
        .ok()
        .and_then(|end| text.get(..end))
        .unwrap_or_else(|| panic!("byte {offset} is not a character boundary of the text"))
}

/// The offset in `text` written in UTF-16 after a byte order mark of the byte at
/// `offset` of `text` in UTF-8.
pub fn utf_16_offset(text: &str, offset: u64) -> u64 {
    let units = u64::try_from(utf_8_prefix(text, offset).encode_utf16().count()).unwrap();
    UTF_16_BOM_BYTES + 2 * units
}

pub fn fact_offsets(report: &Report) -> Vec<u64> {
    report
        .facts
        .iter()
        .filter_map(|fact| fact.inline.as_ref().map(|inline| inline.offset))
        .collect()
}

pub fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        writer
            .start_file(*name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(content).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

pub const METADATA: &[u8] =
    br#"<tp:taxonomyPackage xmlns:tp="http://xbrl.org/2016/taxonomy-package">
    <tp:identifier>urn:hostile</tp:identifier><tp:name>Hostile</tp:name>
  </tp:taxonomyPackage>"#;

/// The members of the `reportPackage.json` of an Inline XBRL report package, without
/// the closing brace, so that tests can add more.
pub const INLINE_PACKAGE: &str =
    r#"{"documentInfo": {"documentType": "https://xbrl.org/report-package/2023/xbri"}"#;

pub const PACKAGE_URL: &str = "file:///filings/acme.xbri";

/// The URL of the extension schema of the packages of [`packaged_taxonomy`].
pub const PACKAGED_SCHEMA: &str = "file:///filings/acme.xbri/acme/e/ex.xsd";

/// A report package with `json` as its `reportPackage.json`, one Inline XBRL report
/// and `files`.
pub fn report_package(json: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut entries: Vec<(&str, &[u8])> = vec![
        ("acme/META-INF/reportPackage.json", json.as_bytes()),
        ("acme/reports/acme.xhtml", b"<html/>"),
    ];
    entries.extend_from_slice(files);
    archive(&entries)
}

/// An Inline XBRL report package that is also a taxonomy package with `catalog`,
/// whose extension schema is `schema`.
pub fn packaged_taxonomy(catalog: &str, schema: &str) -> Vec<u8> {
    inline_package(&[
        ("acme/META-INF/taxonomyPackage.xml", METADATA),
        ("acme/META-INF/catalog.xml", catalog.as_bytes()),
        ("acme/e/ex.xsd", schema.as_bytes()),
    ])
}

/// A catalog rewriting each of `starts` to the folder `a`.
pub fn catalog(starts: impl IntoIterator<Item = String>) -> String {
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

pub const BASE: &str = "file:///filing/r.htm";

pub const LINKBASE: &str = r#"<link:linkbase xmlns:link="http://www.xbrl.org/2003/linkbase"
    xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
    xmlns:xml="http://www.w3.org/XML/1998/namespace">"#;

pub fn schema(linkbases: &[String], elements: &str) -> String {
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

pub fn filing(documents: [(&str, String); 2]) -> HashMap<String, Vec<u8>> {
    documents
        .into_iter()
        .map(|(name, content)| (format!("file:///filing/{name}"), content.into_bytes()))
        .collect()
}

/// An Inline XBRL document referring to `ex.xsd`, with one context per entity
/// identifier up to `contexts`, a unit `u`, and `resources` and `body` added as they
/// are.
pub fn inline(contexts: usize, resources: &str, body: &str) -> String {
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

pub fn fact(name: &str, context: usize, attributes: &str) -> String {
    format!(
        r#"<ix:nonFraction name="ex:{name}" contextRef="c{context}" unitRef="u" decimals="0"
            {attributes}>1</ix:nonFraction>"#
    )
}
