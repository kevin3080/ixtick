# Threat model

ixtick reads XBRL reports and taxonomies published by third parties, often inside
corporate environments. This document lists what an attacker could aim at, who the
attacker is, and, for every input ixtick accepts, what could go wrong and which control
prevents it today. Inputs without a control are where adversarial testing starts.

Weaknesses found and not yet fixed are tracked privately, following
[`SECURITY.md`](../SECURITY.md), and are not described here until they are fixed.

## Assets

| Asset | Why it matters |
|---|---|
| Host memory and CPU | A filing that exhausts them stops the service reading it, and every other filing in its queue. |
| Filesystem | Reading files beyond those the caller supplied leaks them; writing anywhere is worse. |
| Network | A request made while reading a document leaks that it was read, and reaches internal services (SSRF). |
| Exactness of values | ixtick's promise: a value silently rounded, truncated or with its sign flipped is a wrong financial figure. |
| Integrity of the output | A report declared valid when it is not, a fact attributed to another concept, or output that breaks its format or the terminal printing it. |

## Actors

- **Filer**: submits a malicious report (an Inline XBRL document, or a folder or package
  with it and its extension taxonomy). Controls every byte of the report and of the
  extension schemas and linkbases.
- **Taxonomy publisher**: publishes a tampered taxonomy package that users load as a
  trusted standard taxonomy, such as a modified copy of a regulator's package.
- **Integrator** (not an attacker): calls ixtick from the CLI or a binding and chooses
  the limits, the sources and the regulator profile. A wrong choice by them is out of
  scope, but defaults must be safe.

The core performs no I/O: it reads bytes it is given and asks a `DocumentSource` for
taxonomy documents. The CLI is the only component that reads files.

## Inputs, threats and controls

### Inline XBRL document

| Threat | Control today |
|---|---|
| External entities, external DTDs, parameter entities | quick-xml never resolves them; only the five predefined entities and character references are accepted (`xml/mod.rs`). |
| Entity expansion ("billion laughs") | Entities declared in a DTD are never expanded: their references are errors. |
| Huge document | `Limits::max_document_bytes`, checked before parsing. |
| Deep nesting | `Limits::max_depth`, checked on every start tag. Elements the document can nest (facts, footnotes, continuations, markup inside facts, headers, segment content) are read with an explicit stack on the heap, never by recursion, so a small file cannot overflow the stack of a thread, such as a worker of a server. |
| Many facts, contexts, units | `Limits::max_facts`, `max_contexts`, `max_units`. |
| Long attribute values and texts | `Limits::max_attribute_bytes`, `max_text_bytes`. |
| A long text every fact repeats: a namespace or an `xml:lang` declared once on the root element | Names and languages are shared, so a fact that repeats one adds no copy of it. |
| Facts nested in others, each holding the text of those inside it | `Limits::max_nested_text_bytes` bounds the text of the nested ones, as text and as XHTML, counted once per level. |
| Many namespace declarations | `Limits::max_namespace_bindings`. |
| Continuation cycles and shared continuations | The continuation resolver rejects a continuation reached twice or nested in its own chain. |
| Duplicate identifiers | Rejected as an error. |
| Invalid UTF-8 | Rejected by the parser with an error. |
| UTF-16 documents, of either byte order, with or without a byte order mark | Decoded to UTF-8 before parsing, without the mark, with the standard library (`xml/encoding.rs`); an odd length or an unpaired surrogate is an error. `max_document_bytes` bounds the input and the decoded text as it is written, since a character can take three bytes in UTF-8 against two in UTF-16. |
| Positions in UTF-16 documents, and many of them | Readers find positions in the decoded text and turn them into byte offsets in the input before returning, so errors, findings and facts never point elsewhere in the file. The positions of one result are sorted and translated in one walk of the text, and `line_columns` finds lines and columns in one walk of the input, so both are linear in the document plus `O(k log k)` for `k` positions, whatever the number of findings. `line_columns` never fails: malformed input is still counted, and offsets past the end stop there. |
| Other encodings: UTF-32, a declared encoding that is not the detected one, single-byte encodings | UTF-32 and UTF-16 without a byte order mark or an XML declaration are errors that say so. The declared encoding must be the detected one. US-ASCII, ISO-8859-1 and windows-1252 are read only when every byte is ASCII, where they mean the same as UTF-8; no other encoding is ever decoded. |
| Text outside the root element, no root element or a second one | Rejected as not well-formed, so that a document that is not XML, or bytes misread in another encoding, end in an error rather than in an empty report. |
| Characters outside the XML `Char` production (C0 controls other than tab, line feed and carriage return, U+FFFE, U+FFFF), raw or as character references | Rejected as an XML error naming the code point, never the character: raw ones by a scan of the UTF-8 input before parsing, references in text as they are read and in every attribute of every start tag. The scan is valid only on UTF-8, so other encodings are decoded before it. |

### Inline XBRL document sets

A report may be spread over several documents (an Inline XBRL Document Set), read
together into one report by `Reader::read_document_set`. Each document is an Inline
XBRL document: every control of the section above applies to it, and those below to
the set.

| Threat | Control today |
|---|---|
| Many tiny documents, each well inside the document limits | `Limits::max_set_documents`, checked before any document is read. |
| Many large documents, each just below `max_document_bytes` | `Limits::max_document_set_bytes` bounds the bytes of all the documents of the set, counting each by the larger of its bytes and its decoded text, so UTF-16 documents cannot grow past it. |
| One document named twice, under the same URL or another spelling of it | Document URLs are normalized as the taxonomy loader normalizes the URLs it reads (resolved, without query or fragment) and a repeated one is an error. Spellings this does not unify, such as percent-encoded characters, name distinct documents; reading the same bytes twice then fails on their duplicate identifiers. |
| Identifiers repeated across documents, such as a context defined in two of them | One set of identifiers for the whole document set: a repeated one is an error, found in time linear in the identifiers. |
| Continuation chains that cross documents, with cycles or shared continuations | Continuations are resolved once for the whole set by the same iterative resolver, which rejects a continuation reached twice or nested in its own chain, whatever document it is in. |
| Positions that point into the wrong document, so that an error or a finding names a line of another file | Positions are kept in one space where each document starts after the previous one, mapped back to their document and offset in one pass over the sorted positions, and then translated into byte offsets in that document alone. Every fact and finding names its document; an error names the document it is in. |
| A partial report when one document is malformed | The whole set fails, with an error naming the document: no report is returned from the documents read before it. |
| Results that depend on an order the input does not fix | Documents are read in the order the caller gives, or in the order of their names in a report package; schema references are resolved against the URL of the document that holds them. Nothing depends on the iteration order of a hash map. |

### Fact values and transformations

| Threat | Control today |
|---|---|
| Numbers beyond `rust_decimal` | The value is built from its significant digits with checked arithmetic, leading and trailing zeros dropped; one that cannot be held exactly is an error, never rounded. No `f64` anywhere (lint `float_arithmetic`). |
| Extreme `scale` | The decimal point is moved on the digits before converting, without writing out zeros; values that cannot be exact are errors. |
| Out-of-range `decimals` | Parsed into a bounded integer; out-of-range values are errors. |
| Doubled signs, exponents, other digits | The lexical patterns of `xs:decimal` and of each transformation reject them. |
| Transformations of a regulator that was not chosen | The profile decides the registry; the error names the regulator and its option. |

### Taxonomy: schemas and linkbases

| Threat | Control today |
|---|---|
| Network access through `schemaRef`, `linkbaseRef`, `xlink:href`, `schemaLocation` | The core never downloads: URLs are passed to the `DocumentSource`, and those it does not supply are listed as missing. |
| Circular imports and linkbase references | Discovery keeps the set of URLs seen and reads each once. |
| Cycles in dimensional and calculation arcs | Traversals are iterative with visited sets. |
| Many documents, concepts, relationships | `Limits::max_taxonomy_documents`, `max_concepts`, `max_relationships`. |
| Arcs that relate many nodes of one `xlink:label` to many others, or one long label shared by many concepts: a small linkbase asks for gigabytes of relationships | Locators of one name that point to the same element are collapsed into one. The relationships of each arc and the bytes they take are computed from the number and size of its nodes, and checked against `Limits::max_relationships` and `max_multiplied_bytes` before any is made; the copies of a label count too. Arcs to resources the taxonomy keeps nothing of, such as references, do not go through them. |
| A long text many concepts, arcs, labels or locators repeat: a link role, a namespace, the name of a concept, an `xml:lang`, the fragment of a locator | Each is held once and shared, and each locator is resolved once. |
| Short relative references in a document with a long URL, which a package can map | URLs are shared, and the bytes each distinct one adds to its reference count against `Limits::max_multiplied_bytes`. A document may refer to at most `max_taxonomy_documents`. |
| Findings that repeat a long name or URL | The message of a finding is cut at 4 KiB. |
| Dimensional relationship sets that are costly to check | Each domain is walked once for all the primary items and hypercubes that lead to it, and primary items that share relationships share one walk, without caches that grow beyond the taxonomy. The hypercubes a concept inherits from the primary items above it are found once per concept, not once per context its facts are in. Work that still grows faster than the taxonomy or the report, such as many dimensions over one large domain or facts of concepts that inherit many hypercubes, is bounded by `Limits::max_dimensional_steps`, counted over one validation. |
| Calculations with many contributing concepts or many contexts | Only the values of concepts a fact reports are kept, and each total in a context and unit looks through its contributing concepts or the concepts of that context and unit, whichever are fewer. A finding names a few of the contributing concepts not reported and counts the rest. Work that still grows faster than the report, such as many totals reported where many concepts of other totals are, is bounded by `Limits::max_calculation_steps`. |
| Many large documents, or one document under many URLs | `Limits::max_taxonomy_bytes` bounds the bytes of all the documents read for one taxonomy, whatever the source and however many URLs name one document, counting each document by the larger of its bytes and its decoded text. Dropping the query from URLs saves reading some of them again, but is not the control: other spellings of one file, such as percent-encoded characters, remain distinct URLs. |
| Facts of concepts no schema declares, such as a name with an invisible character that prints like a real concept, hidden behind a reference to a document that does not exist | Every fact must name a concept a schema of the taxonomy declares (`ix11.12.1.2:missingReferences`). Without the whole taxonomy this cannot be proven: when the packages are not supplied, the facts of namespaces that missing imported schemas may declare are left unchecked, with a `ConceptsNotChecked` warning naming them, so the output is never a bare "valid". A verdict needs the packages: with `--taxonomy-package`, or `TaxonomyLoader::complete` in the library, each document not supplied is an error and so is every undeclared concept. Only a closed list of XBRL International specification schemas, compared by exact URL, may be missing then; the list is provisional, until ixtick includes those base schemas. |

### Taxonomy and report packages (ZIP)

| Threat | Control today |
|---|---|
| Zip bombs | Each entry is decompressed with a bound of `max_document_bytes` plus one byte, whatever size it declares; all those read for one taxonomy, with a bound of `max_taxonomy_bytes`. |
| `../` entries, absolute paths, symlinks | Entries are looked up by name inside the archive; nothing is ever written to disk. Catalog rewrites leading out of the package are rejected. |
| Many entries | `Limits::max_package_entries`. |
| Large catalogs | Duplicate start strings are found with a set, in time linear in the catalog. The start strings are kept in a compressed trie whose edges are ranges of them: building it is linear in their bytes, finding the folder of a URL is linear in the URL, and its nodes live in one vector, so no traversal recurses however deep it is. |
| Overlapping entries (several names for one compressed stream) | Rejected with `tpe:invalidArchiveFormat` or `rpe:invalidArchiveFormat` before any entry is decompressed. Each entry spans from its local header to the end of its data at the compressed size of its central directory record, the size the zip crate bounds the reading with. |
| Corrupt central directory | The zip crate returns an error. |

### Report packages (`reportPackage.json`, `.xbri`, `.xbr`, `.zip`)

| Threat | Control today |
|---|---|
| `../`, absolute, backslash and duplicate entry names; a file named as a folder | Rejected while reading the package. |
| Long and deep entry names | Names are checked once sorted, without copying their folders: memory stays linear in the names. |
| Encrypted entries | Rejected. |
| References from the report out of the package | Resolved against the package URL; the CLI asks only the package, never the folder holding it. |
| Strict JSON: duplicate keys, trailing commas, malformed escapes | A strict RFC 8259 reader: `\u` escapes take exactly four hexadecimal digits; duplicate keys are found with a set, in linear time. |
| Deep nesting in `reportPackage.json` | Bounded at 32 levels, below `Limits::max_depth`, so the recursive reader needs little stack on any thread. |

### URLs and paths (CLI `Folder` source)

| Threat | Control today |
|---|---|
| `file:///etc/passwd`, paths outside the filing folder, `..` | Only `file:` URLs below the folder of the document are read, checked before and after canonicalization. |
| Symlinks leading out of the folder | Canonicalization resolves them; a target outside the folder is not read. |
| `http:`, `https:`, `jar:`, `data:` and other schemes | Not supplied. |
| Several documents named on the command line, in different folders | Each document supplies only the files below its own folder; a URL below none of them is not read. The documents are read in command-line order, and a document named twice, through another path or a symlink, is one canonical path, so it is rejected as repeated. |
| Pipes, devices and folders in the filing folder; huge or sparse files | Only regular files are read, checked by path before opening and on the opened file after, and at most `max_document_bytes` plus one byte of each, so a larger file stops with the limit error. Left out: a file swapped for a pipe between the check and the opening, which needs write access to the folder at that moment; ruling it out would need non-blocking opens. |

### Output (CLI)

| Threat | Control today |
|---|---|
| Characters breaking JSON or NDJSON | serde_json escapes every control character; NDJSON lines are single JSON values. |
| ANSI escape sequences and line breaks in `--format table` | Control characters, including C1 and line separators, are replaced before printing. |
| Bidirectional overrides and invisible characters in `--format table`, which reorder a line or make two names print the same | Unicode format characters (category Cf, such as U+200B and U+202E, and tags) and Hangul fillers are replaced like control characters. JSON and NDJSON keep values exact. |
| The same characters in the text output of `validate` and in the `error:` and `warning:` lines, which quote names, values and URLs from the document or its package | Every human-readable line goes through the cleaning of the table: whitespace, line breaks included, collapses to one space so no line can be forged, and control and format characters are replaced. |

### CLI arguments and bindings

The integrator chooses the files and options, so arguments are trusted. Still, each
document named on the command line, which may be a pipe, is read up to
`max_document_bytes` plus one byte, at most `max_set_documents` of them are read, and a report or taxonomy package larger than
`max_taxonomy_bytes` is rejected before it is read. Bindings
do not exist yet; when they do, each entry point they expose inherits the limits of the
core and must be added to the fuzz targets and to the hostile corpus.

## Testing

- `fuzz/`: one cargo-fuzz target per public entry point.
- `fuzz/hostile/`: one minimal synthetic input per attack, explained in its README.
  Inputs too large to commit are generated by the tests themselves.
- `crates/ixtick-core/tests/hostile.rs` and `crates/ixtick-cli/tests/hostile.rs`: check
  the property of each attack, with a time limit that guards against hangs.
- `crates/ixtick-core/tests/timed.rs`: the attacks whose point is how long they take,
  generated large enough for superlinear work to show. Where an attack's size can be
  doubled, it runs at a size and at twice that size, and fails unless the time grows
  about linearly; the attacks that stop at a step budget keep an absolute limit. Their
  time is asserted only in the timed CI job, a release build running them one at a
  time on a runner of its own; elsewhere, such as under coverage, they run without
  asserting time.
- `crates/ixtick-cli/tests/timed.rs`: the same for the attacks on the CLI.
- `crates/ixtick-core/tests/memory.rs`: small inputs that ask for gigabytes, against a
  maximum of 96 MiB for the whole process. A new text of the input that many facts,
  concepts or arcs may repeat adds its case there.
