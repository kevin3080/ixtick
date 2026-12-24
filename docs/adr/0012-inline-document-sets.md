# 0012. A document set is read as one report in one position space

- Status: Accepted
- Date: 2026-12-23

## Context

Inline XBRL 1.1 lets one report be spread over several documents, an Inline XBRL
document set: the header, its references and resources may be in any document,
identifiers are unique across the set, and a continuation may continue a fact of
another document. ESEF reports and parts of the Inline XBRL conformance suite use
sets. Reading each document as its own report and merging the reports afterwards
would duplicate every cross-document rule (identifiers, continuations, absent parts,
target documents) in a merge step, and checking a rule twice risks the two copies
drifting apart.

Every fact and finding carries a byte position, translated back to the document's own
encoding (UTF-16 documents count their own bytes). With several documents a position
must also say which document it is in.

## Decision

- `Reader::read_document_set(&DocumentSet)` feeds every document, in the order the
  caller gives, to one report builder. The rules that look across documents are the
  ones already written for a single document, run once over the set.
- Documents share one position space: each document starts one past the end of the
  decoded text of the previous one, and the XML reader adds that start to every
  position it reports. After reading, positions are mapped back with a binary search
  over the starts, then translated within their document. Facts get
  `InlineSource::document` and findings `Finding::document`, the index of their
  document; `Report::documents` lists the URLs.
- Errors name their document: `Error::InDocument` wraps the error of the document it
  happened in, and `Error::root` gives the innermost error to match on.
- Documents are identified by URL, normalized as the taxonomy loader does; a URL named
  twice is `Error::RepeatedDocument`. Relative references, such as a schemaRef, resolve
  against the URL of their own document, so the schema references of a set are
  absolute.
- Two limits bound a set before and while it is read: `max_set_documents` (checked
  before any document is read) and `max_document_set_bytes` (the larger of each
  document's bytes and its decoded text, summed). Each document is still held to the
  single-document limits, and the fact, context and unit limits count over the set.
- `Reader::read` is unchanged; a set of one document reads as that document, apart from
  the URL its relative references resolve against.

## Consequences

- One builder means a later reader (the plain XML instance, ESEF) gets the
  cross-document rules without a merge step to maintain.
- The position space of a set is an implementation detail: callers only see document
  indexes and positions within each document.
- A set is read whole into memory, as a single document already is, bounded by
  `max_document_set_bytes`.
- The CLI reads loose files in command-line order, and the documents of a package's
  report in file name order; both are documented, since the order sets the order of
  facts and findings.
