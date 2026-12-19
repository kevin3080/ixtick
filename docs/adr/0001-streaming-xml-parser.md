# 0001. Streaming XML parser

- Status: Accepted
- Date: 2026-12-19

## Context

Inline XBRL documents are XHTML. The specification requires them to be well-formed
XML, and EDGAR rejects filings that are not. Documents are large (the JPMorgan 10-K is
13 MB) and come from third parties, so the parser must be fast, bounded in memory and
safe against hostile input: no external entity or DTD resolution (XXE, SSRF) and no
entity expansion attacks.

## Decision

Use [`quick-xml`](https://crates.io/crates/quick-xml) with its namespace-aware reader,
in streaming mode. Only the parts of the document that matter to XBRL are retained:
the `ix:header` resources and the content of each fact. The rest of the HTML is read
and discarded.

Input that is not well-formed XML, or that references an entity not predefined by XML,
is rejected with an error. Configurable limits bound document size, nesting depth,
counts of facts, contexts and units, and attribute and text length.

## Consequences

- Memory stays proportional to the extracted data, not to the document size.
- `quick-xml` never resolves DTDs or external entities, which removes XXE and entity
  expansion attacks by construction.
- Malformed HTML that a browser would tolerate is rejected. This matches the
  specification and EDGAR's own acceptance rules.
- Escaped text blocks (`escape="true"`) need their XHTML content serialized from the
  event stream rather than taken from a tree.

## Alternatives considered

- `html5ever`: tolerant HTML parsing would accept documents the specification
  forbids, and it builds a full DOM.
- `roxmltree`: convenient read-only DOM, but it keeps the whole document in memory.
- `xml-rs`: streaming, but considerably slower than `quick-xml`.
