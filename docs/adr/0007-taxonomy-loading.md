# 0007. Taxonomies load from supplied documents, without downloads

- Status: Accepted
- Date: 2026-12-21

## Context

Calculations, labels and the rules about periods and balances need the taxonomy of a
report: the schemas its `link:schemaRef` points to and everything they lead to (XBRL
2.1 §3, the discoverable taxonomy set). A filing ships its own extension schema and
linkbases, but imports the standard taxonomies (US GAAP, SRT, DEI) from the web, and
most of its locators point to them: 279 of the 358 calculation locators of Apple's
2026 10-K point to `us-gaap-2026.xsd`.

`ixtick-core` never reads files or the network (ADR 0004), and documents are
untrusted: following their references freely would let a filing read any file or
reach any server.

## Decision

- **Documents come from a `DocumentSource`.** `dts::TaxonomyLoader` follows the
  discovery rules of XBRL 2.1 (`schemaRef`, `xs:import`, `xs:include`,
  `link:linkbaseRef`, linkbases embedded in `xs:appinfo`, locators, `roleRef` and
  `arcroleRef`) and asks the source for each document by absolute URL. The source
  decides what it supplies; a document it does not supply is listed in
  `Taxonomy::missing`, and one it should supply but cannot read is a finding.
- **The CLI supplies the folder of the document, and nothing outside it**: no other
  folder, no link leading out of it and no network URL. Standard taxonomies will come
  from taxonomy packages the user supplies, as another source; ixtick never downloads
  them.
- **Locators to schemas that were not supplied are resolved by convention.** The
  namespace comes from the `xs:import` that refers to the schema, and the local name
  from the `prefix_name` form of concept identifiers, which the US GAAP, IFRS and ESEF
  taxonomies follow. Each schema resolved this way is reported once as a warning
  (`ConceptsResolvedByConvention`); with the schema supplied, resolution is exact.
- **Linkbases are kept generic**: every arc between two concepts, whatever its link,
  with its order, weight, priority and `use`. Calculation, presentation and
  dimensional checks read them from the same model.
- **Labels are the ones in effect**: an arc may lead to a label of another linkbase by
  its identifier, and a taxonomy that extends another prohibits its labels that way,
  as the ESEF one does with some of the IFRS labels. A label prohibited by an
  equivalent arc of the same or a higher priority is left out.
- **Repeated texts are shared** (`Arc<str>`): roles, languages, URLs and the parts of
  names, which thousands of concepts and arcs may repeat. A copy per use would let a
  small file ask for hundreds of megabytes. `Rc` appears only in private types, since
  `Taxonomy` is `Send + Sync`.
- URLs are resolved with the `url` crate, and taxonomies are bounded by limits on
  documents, concepts and relationships, besides the limits of each document.

## Consequences

- A filing is checked against its own files with no setup and no network access, and
  its calculations can be checked without the standard taxonomies.
- A taxonomy whose identifiers do not follow the convention needs its schemas
  supplied; until then its relationships are reported as unresolved.
- Rules that need the standard schemas themselves, such as the period type or balance
  of a US GAAP concept, wait for taxonomy packages.
