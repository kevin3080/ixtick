//! Inline XBRL document sets: one report spread over several documents.

use std::collections::HashSet;

use url::Url;

use crate::{
    dts,
    error::{Error, Result},
    limits::{Limit, Limits},
    model::{Finding, Report},
    xml::Document,
};

/// The documents of an Inline XBRL document set, each with the URL that names it,
/// which [`Reader::read_document_set`](crate::Reader::read_document_set) reads into one
/// report. The documents are borrowed, never copied, and read in the order they are
/// added.
///
/// ```
/// use ixtick_core::{DocumentSet, Reader};
///
/// let first = br#"<html xmlns="http://www.w3.org/1999/xhtml"/>"#;
/// let second = br#"<html xmlns="http://www.w3.org/1999/xhtml"/>"#;
/// let set = DocumentSet::new()
///     .with_document("file:///filing/part-1.xhtml", first)
///     .with_document("file:///filing/part-2.xhtml", second);
/// assert_eq!(set.len(), 2);
/// let report = Reader::default().read_document_set(&set)?;
/// assert_eq!(report.documents, ["file:///filing/part-1.xhtml", "file:///filing/part-2.xhtml"]);
/// # Ok::<(), ixtick_core::Error>(())
/// ```
#[derive(Debug, Clone, Default)]
pub struct DocumentSet<'d> {
    documents: Vec<(String, &'d [u8])>,
}

impl<'d> DocumentSet<'d> {
    /// A document set without documents.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `bytes`, the document at `url`, an absolute URL that the relative
    /// references of the document resolve against.
    #[must_use]
    pub fn with_document(mut self, url: impl Into<String>, bytes: &'d [u8]) -> Self {
        self.documents.push((url.into(), bytes));
        self
    }

    /// The number of documents in the set.
    #[must_use]
    pub fn len(&self) -> usize {
        self.documents.len()
    }

    /// Whether the set has no documents.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.documents.is_empty()
    }

    /// The documents with their URLs normalized, once the set is checked against
    /// `limits`: not too many, and none named twice.
    pub(super) fn checked(&self, limits: &Limits) -> Result<Vec<(Url, &'d [u8])>> {
        limits.check(Limit::SetDocuments, self.documents.len())?;
        let mut seen = HashSet::new();
        let mut documents = Vec::new();
        for (url, bytes) in &self.documents {
            let normalized =
                dts::normalized_url(url).ok_or_else(|| Error::InvalidUrl { url: url.clone() })?;
            if !seen.insert(normalized.clone()) {
                return Err(Error::RepeatedDocument {
                    url: normalized.into(),
                });
            }
            documents.push((normalized, *bytes));
        }
        Ok(documents)
    }
}

/// The documents of a set as they are read: each decoded, with its URL and the
/// position where it starts in the position space of the set, in which every document
/// starts after the end of the previous one, so that positions of different documents
/// never meet.
#[derive(Default)]
pub(super) struct Layout<'d> {
    documents: Vec<Placed<'d>>,
    next_start: u64,
    bytes: usize,
}

/// A document of a set, once read.
pub(super) struct Placed<'d> {
    pub(super) url: Url,
    pub(super) document: Document<'d>,
    pub(super) start: u64,
}

impl<'d> Layout<'d> {
    /// Decodes the next document, counting it against
    /// [`Limits::max_document_set_bytes`] by the larger of its bytes and its text.
    pub(super) fn decode(
        &mut self,
        url: Url,
        bytes: &'d [u8],
        limits: &Limits,
    ) -> Result<Placed<'d>> {
        let document = Document::decode(bytes, limits).map_err(|error| in_document(&url, error))?;
        let size = bytes.len().max(document.text().len());
        self.bytes = self.bytes.saturating_add(size);
        limits.check(Limit::DocumentSetBytes, self.bytes)?;
        let start = self.next_start;
        let length = u64::try_from(document.text().len()).unwrap_or(u64::MAX);
        // One more than the length, so a position at the end of a document, such as
        // that of an unexpected end, stays in it.
        self.next_start = start.saturating_add(length).saturating_add(1);
        Ok(Placed {
            url,
            document,
            start,
        })
    }

    /// Keeps a document once read, for the positions found in it later.
    pub(super) fn push(&mut self, placed: Placed<'d>) {
        self.documents.push(placed);
    }

    /// The URLs of the documents, in the order they were read.
    pub(super) fn urls(&self) -> Vec<String> {
        self.documents
            .iter()
            .map(|placed| placed.url.as_str().to_owned())
            .collect()
    }

    /// `error`, with its position, if it has one, turned into a byte offset in the
    /// document it is in, and naming that document.
    pub(super) fn locate(&self, mut error: Error) -> Error {
        let Some(position) = error.position_mut().map(|position| *position) else {
            return error;
        };
        match self.documents.get(self.index_of(position)) {
            Some(placed) => placed.locate(error),
            None => error,
        }
    }

    /// Gives every fact and finding of `report` its document, and turns its position
    /// into a byte offset in that document: one binary search per position, then one
    /// walk of each document over its sorted positions.
    pub(super) fn place(&self, report: &mut Report) {
        let mut positions: Vec<Vec<&mut u64>> = self.documents.iter().map(|_| Vec::new()).collect();
        for inline in report
            .facts
            .iter_mut()
            .filter_map(|fact| fact.inline.as_mut())
        {
            inline.document = self.rebase(&mut inline.offset, &mut positions);
        }
        for finding in &mut report.findings {
            let Finding {
                position, document, ..
            } = finding;
            if let Some(position) = position.as_mut() {
                *document = Some(self.rebase(position, &mut positions));
            }
        }
        for (placed, found) in self.documents.iter().zip(positions) {
            placed.document.translate(found);
        }
    }

    /// Turns `position`, in the position space of the set, into an offset in the
    /// decoded text of its document, and files it with the positions of that document
    /// to translate; returns the index of the document.
    fn rebase<'p>(&self, position: &'p mut u64, positions: &mut [Vec<&'p mut u64>]) -> usize {
        let index = self.index_of(*position);
        *position = position.saturating_sub(self.start_of(index));
        if let Some(found) = positions.get_mut(index) {
            found.push(position);
        }
        index
    }

    fn index_of(&self, position: u64) -> usize {
        self.documents
            .partition_point(|placed| placed.start <= position)
            .saturating_sub(1)
    }

    fn start_of(&self, index: usize) -> u64 {
        self.documents.get(index).map_or(0, |placed| placed.start)
    }
}

impl Placed<'_> {
    /// `error`, found in this document, with its position turned into a byte offset in
    /// the document, and naming it.
    pub(super) fn locate(&self, mut error: Error) -> Error {
        if let Some(position) = error.position_mut() {
            *position = position.saturating_sub(self.start);
        }
        in_document(&self.url, self.document.locate(error))
    }
}

fn in_document(url: &Url, error: Error) -> Error {
    Error::InDocument {
        document: url.as_str().to_owned(),
        error: Box::new(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FactValue, Reader, Rule};

    fn document(body: &str) -> String {
        format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml"
                xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
                xmlns:xbrli="http://www.xbrl.org/2003/instance"
                xmlns:link="http://www.xbrl.org/2003/linkbase"
                xmlns:xlink="http://www.w3.org/1999/xlink"
                xmlns:ex="http://example.com/ex"><body>{body}</body></html>"#
        )
    }

    fn header(target: &str) -> String {
        document(&format!(
            r#"<ix:header>
            <ix:references{target}><link:schemaRef xlink:type="simple" xlink:href="../ex.xsd"/></ix:references>
            <ix:resources><xbrli:context id="c">
              <xbrli:entity><xbrli:identifier scheme="http://example.com">1</xbrli:identifier></xbrli:entity>
              <xbrli:period><xbrli:instant>2026-12-31</xbrli:instant></xbrli:period>
            </xbrli:context></ix:resources></ix:header>"#
        ))
    }

    const FACT: &str = r#"<ix:nonNumeric name="ex:A" contextRef="c">a</ix:nonNumeric>"#;

    fn read(documents: &[(&str, &[u8])]) -> Result<Report> {
        read_with(&Reader::default(), documents)
    }

    fn read_with(reader: &Reader, documents: &[(&str, &[u8])]) -> Result<Report> {
        let set = documents
            .iter()
            .fold(DocumentSet::new(), |set, (url, bytes)| {
                set.with_document(*url, bytes)
            });
        reader.read_document_set(&set)
    }

    fn offset_of(haystack: &str, needle: &str) -> u64 {
        u64::try_from(haystack.find(needle).unwrap()).unwrap()
    }

    #[test]
    fn facts_name_their_document_and_their_offset_in_it() {
        let (head, body) = (header(""), document(FACT));
        let report = read(&[
            ("file:///f/a/head.xhtml", head.as_bytes()),
            ("file:///f/a/body.xhtml", body.as_bytes()),
        ])
        .unwrap();
        assert!(report.findings.is_empty(), "{:?}", report.findings);
        assert_eq!(
            report.documents,
            ["file:///f/a/head.xhtml", "file:///f/a/body.xhtml"]
        );
        assert_eq!(report.schema_refs, ["file:///f/ex.xsd"]);
        let inline = report.facts.first().unwrap().inline.as_ref().unwrap();
        assert_eq!(
            (inline.document, inline.offset),
            (1, offset_of(&body, "<ix:nonNumeric"))
        );
    }

    #[test]
    fn identifiers_are_unique_across_the_set() {
        let head = header("");
        let error = read(&[
            ("file:///f/one.xhtml", head.as_bytes()),
            ("file:///f/two.xhtml", head.as_bytes()),
        ])
        .unwrap_err();
        let at = offset_of(&head, "</xbrli:context>") + 16;
        assert_eq!(
            error,
            Error::InDocument {
                document: "file:///f/two.xhtml".into(),
                error: Box::new(Error::DuplicateId {
                    id: "c".into(),
                    position: at
                }),
            }
        );
    }

    #[test]
    fn continuations_cross_documents_and_their_cycles_are_caught() {
        let head = header("");
        let start = document(
            r#"<ix:nonNumeric name="ex:A" contextRef="c" continuedAt="k1">one</ix:nonNumeric>"#,
        );
        let end = document(r#"<ix:continuation id="k1"> two</ix:continuation>"#);
        let report = read(&[
            ("file:///f/head.xhtml", head.as_bytes()),
            ("file:///f/start.xhtml", start.as_bytes()),
            ("file:///f/end.xhtml", end.as_bytes()),
        ])
        .unwrap();
        assert_eq!(
            report.facts.first().unwrap().value,
            FactValue::Text("one two".into())
        );

        let looping =
            document(r#"<ix:continuation id="k1" continuedAt="k2">two</ix:continuation>"#);
        let back = document(r#"<ix:continuation id="k2" continuedAt="k1">three</ix:continuation>"#);
        let error = read(&[
            ("file:///f/head.xhtml", head.as_bytes()),
            ("file:///f/start.xhtml", start.as_bytes()),
            ("file:///f/loop.xhtml", looping.as_bytes()),
            ("file:///f/back.xhtml", back.as_bytes()),
        ])
        .unwrap_err();
        assert!(
            matches!(
                error.root(),
                Error::ContinuationReused { .. } | Error::NestedContinuation { .. }
            ),
            "{error:?}"
        );
    }

    #[test]
    fn a_document_named_twice_is_found_as_the_taxonomy_loader_normalizes_urls() {
        let head = header("");
        for second in [
            "file:///f/head.xhtml",
            "file:///f/head.xhtml?copy",
            "file:///f/head.xhtml#part",
            "file:///f/./x/../head.xhtml",
        ] {
            let error = read(&[
                ("file:///f/head.xhtml", head.as_bytes()),
                (second, head.as_bytes()),
            ])
            .unwrap_err();
            assert_eq!(
                error,
                Error::RepeatedDocument {
                    url: "file:///f/head.xhtml".into()
                },
                "{second}"
            );
        }
        assert_eq!(
            read(&[("head.xhtml", head.as_bytes())]).unwrap_err(),
            Error::InvalidUrl {
                url: "head.xhtml".into()
            }
        );
    }

    #[test]
    fn the_number_of_documents_is_checked_before_any_is_read() {
        let reader = Reader::default().with_limits(Limits::default().with_max_set_documents(2));
        let error = read_with(
            &reader,
            &[
                ("file:///a", b"\0"),
                ("file:///b", b"\0"),
                ("file:///c", b"\0"),
            ],
        )
        .unwrap_err();
        assert!(matches!(
            error,
            Error::LimitExceeded {
                limit: Limit::SetDocuments,
                actual: 3,
                max: 2
            }
        ));
    }

    #[test]
    fn the_bytes_of_the_set_count_utf_16_documents_by_their_larger_size() {
        let head = header("");
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain(
                document("é".repeat(64).as_str())
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes),
            )
            .collect();
        let decoded = document("é".repeat(64).as_str()).len();
        assert!(utf16.len() < decoded + head.len());
        let max = head.len() + utf16.len().max(decoded) - 1;
        let reader =
            Reader::default().with_limits(Limits::default().with_max_document_set_bytes(max));
        let error = read_with(
            &reader,
            &[
                ("file:///f/head.xhtml", head.as_bytes()),
                ("file:///f/b.xhtml", &utf16),
            ],
        )
        .unwrap_err();
        assert!(matches!(
            error,
            Error::LimitExceeded {
                limit: Limit::DocumentSetBytes,
                ..
            }
        ));
    }

    #[test]
    fn positions_are_translated_in_the_document_they_are_in() {
        let head = header("");
        let body = document(&format!("{}{FACT}", "é".repeat(10)));
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain(body.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let report = read(&[
            ("file:///f/head.xhtml", head.as_bytes()),
            ("file:///f/body.xhtml", &utf16),
        ])
        .unwrap();
        let units = body
            .split_once("<ix:nonNumeric")
            .unwrap()
            .0
            .encode_utf16()
            .count();
        let inline = report.facts.first().unwrap().inline.as_ref().unwrap();
        assert_eq!(
            (inline.document, inline.offset),
            (1, u64::try_from(2 + 2 * units).unwrap())
        );
    }

    #[test]
    fn errors_found_after_reading_name_the_document_and_their_offset_in_it() {
        let head = header("");
        let body = document(r#"<ix:nonNumeric name="ex:A" contextRef="nowhere">a</ix:nonNumeric>"#);
        let error = read(&[
            ("file:///f/head.xhtml", head.as_bytes()),
            ("file:///f/body.xhtml", body.as_bytes()),
        ])
        .unwrap_err();
        assert_eq!(
            error,
            Error::InDocument {
                document: "file:///f/body.xhtml".into(),
                error: Box::new(Error::UnknownContext {
                    id: "nowhere".into(),
                    position: offset_of(&body, ">a<") + 1,
                }),
            }
        );
    }

    #[test]
    fn a_malformed_document_fails_the_whole_set() {
        let head = header("");
        let error = read(&[
            ("file:///f/head.xhtml", head.as_bytes()),
            ("file:///f/broken.xhtml", b"<html><body></html>"),
            ("file:///f/body.xhtml", document(FACT).as_bytes()),
        ])
        .unwrap_err();
        assert!(
            matches!(&error, Error::InDocument { document, error } if document == "file:///f/broken.xhtml" && matches!(**error, Error::Xml { .. })),
            "{error:?}"
        );
    }

    #[test]
    fn target_documents_are_read_across_the_set() {
        let head = header(r#" target="notes""#);
        let main = header("").replace(r#"id="c""#, r#"id="m""#);
        let body = document(
            r#"<ix:nonNumeric name="ex:A" contextRef="c" target="notes">n</ix:nonNumeric>
               <ix:nonNumeric name="ex:B" contextRef="m">m</ix:nonNumeric>"#,
        );
        let documents: [(&str, &[u8]); 3] = [
            ("file:///f/notes-head.xhtml", head.as_bytes()),
            ("file:///f/main-head.xhtml", main.as_bytes()),
            ("file:///f/body.xhtml", body.as_bytes()),
        ];
        let notes = read_with(&Reader::default().with_target("notes"), &documents).unwrap();
        let names: Vec<&str> = notes
            .facts
            .iter()
            .map(|fact| fact.concept.local_name())
            .collect();
        assert_eq!(names, ["A"]);
        assert_eq!(
            notes
                .facts
                .first()
                .unwrap()
                .inline
                .as_ref()
                .unwrap()
                .document,
            2
        );
        let default = read(&documents).unwrap();
        let names: Vec<&str> = default
            .facts
            .iter()
            .map(|fact| fact.concept.local_name())
            .collect();
        assert_eq!(names, ["B"]);
        assert!(default.findings.is_empty(), "{:?}", default.findings);
    }

    #[test]
    fn parts_the_specification_requires_are_looked_for_in_the_whole_set() {
        let report = read(&[
            ("file:///f/a.xhtml", document("").as_bytes()),
            ("file:///f/b.xhtml", document("").as_bytes()),
        ])
        .unwrap();
        let rules: Vec<Rule> = report.findings.iter().map(|finding| finding.rule).collect();
        assert_eq!(
            rules,
            [
                Rule::HeaderAbsent,
                Rule::ReferencesAbsent,
                Rule::ResourcesAbsent
            ]
        );
        let first = report.findings.first().unwrap();
        assert!(first.message.starts_with("the document set has"));
        assert_eq!(first.document, None);
    }

    #[test]
    fn invalid_schema_references_are_kept_as_written() {
        let head = header("").replace("../ex.xsd", "http://[bad");
        let report = read(&[("file:///f/head.xhtml", head.as_bytes())]).unwrap();
        assert_eq!(report.schema_refs, ["http://[bad"]);
    }
}
