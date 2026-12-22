# 0009. Standard taxonomies come from taxonomy packages the user supplies

- Status: Accepted
- Date: 2026-12-21

## Context

ADR 0007 loads a filing's taxonomy from its own folder and leaves out the standard
taxonomies it imports. Rules about the period type, unit and balance of a US GAAP
concept, and the labels of the SEC taxonomies (`dei`, `cyd`, `ecd`), need those
schemas and linkbases. ixtick never downloads them.

The publishers distribute them as ZIP archives:

- FASB publishes US GAAP and SRT as taxonomy packages (Taxonomy Packages 1.0, 2016):
  one top-level folder with `META-INF/taxonomyPackage.xml`, which names the package
  and its entry points, and `META-INF/catalog.xml`, an XML catalog that maps URL
  prefixes such as `https://xbrl.fasb.org/us-gaap/2025/` onto folders of the archive.
- The SEC publishes one archive a year with its taxonomies,
  `https://xbrl.sec.gov/2025.zip`, which is not a taxonomy package: it has no
  `META-INF`, and its folders mirror the URLs of the documents
  (`2025/xbrl.sec.gov/dei/2025/dei-2025.xsd`).
- XBRL International publishes no package of its own schemas (`xbrl-instance`,
  `xbrldt`, the DTR types).

## Decision

- **`dts::TaxonomyPackage` reads a package from the bytes of its archive** and is a
  `DocumentSource`. It maps a URL through the longest matching catalog prefix
  (`rewriteURI` and `rewriteSystem`) and decompresses an entry only when the loader
  asks for it. A package that breaks the specification is an
  `Error::InvalidPackage` with the error code the specification defines
  (`tpe:invalidDirectoryStructure`, `tpe:metadataFileNotFound`, ...).
- **Archives that mirror URLs are read too**, as an extension of the specification:
  an archive without `META-INF` whose second-level folders are host names maps
  `https://<host>/<path>` and `http://<host>/<path>` onto `<top>/<host>/<path>`.
  `TaxonomyPackage::layout` tells which one an archive is. Without it, the SEC
  taxonomies could not be supplied.
- **Sources are chained**: a slice of sources asks each in order, so the filing's
  folder answers first and packages follow in the order given. The CLI takes them
  with `--taxonomy-package`, on `validate` and on `extract --labels`.
- **Archives are untrusted**: entries are read from memory and never written to
  disk, catalog prefixes cannot lead out of the archive, the number of entries is
  bounded (`max_package_entries`), and each entry is bounded by
  `max_document_bytes` whatever size its header declares.
- ZIP support comes from the `zip` crate (MIT), with only deflate decompression in
  pure Rust (`zlib-rs`).

## Consequences

- With the US GAAP, SRT and SEC archives of a filing's year, every concept of the
  four filings in `fixtures/edgar` is declared by a loaded schema and has the same
  labels as in Arelle, with no concept resolved by convention.
- The schemas of XBRL International stay missing unless the user supplies an archive
  with them; the rules that need their types know the XBRL 2.1 item types
  themselves.
- `scripts/fetch_packages.py` downloads the packages of the filings in
  `fixtures/edgar`, which the tests use when present.
