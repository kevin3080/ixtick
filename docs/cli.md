# Command-line interface

The `ixtick` command has two subcommands: `extract` reads the facts of a report, and
`validate` checks it. See the [README](../README.md) to install it. The examples use the
primary `.htm` of a 10-K downloaded from EDGAR; `ixtick <command> --help` lists every
option.

## Regulators

`--regulator` chooses the regulator whose extensions apply to the document, such as
the `ixt-sec` transformations of SEC filings; without it the document is read as
generic XBRL. A document that uses the transformations of a regulator that was not
chosen fails with an error that names the option to pass. `ixtick extract --help`
lists the regulators of the build.

## `ixtick extract`

```sh
ixtick extract aapl-20260926.htm --regulator sec --pretty
```

Every fact comes out self-contained, with its entity, period, dimensions and unit
resolved, and with where it starts in the document and how it was displayed:

```json
{
  "id": "f-181",
  "type": "numeric",
  "concept": "us-gaap:Assets",
  "value": "404548000000",
  "decimals": -6,
  "unit": "iso4217:USD",
  "entity": { "scheme": "http://www.sec.gov/CIK", "identifier": "0000320193" },
  "period": { "instant": "2026-09-26" },
  "dimensions": {},
  "context": "c-19",
  "inline": { "format": "ixt:num-dot-decimal", "scale": 6, "hidden": false },
  "source": { "line": 8, "column": 615604, "offset": 616738, "displayed": "404,548" }
}
```

Values are strings so they stay exact. The output format is versioned and described by
a [JSON Schema](../crates/ixtick-cli/schema/extract-v1.schema.json).

### Formats

| Option | Output |
| --- | --- |
| `--format json` (default) | One JSON document with the facts, namespaces and warnings; `--pretty` indents it |
| `--format ndjson` | One fact per line, ready for `jq`, DuckDB or Polars; warnings go to standard error |
| `--format table` | A table for reading at a terminal; warnings go to standard error |

```sh
ixtick extract aapl-20260926.htm --regulator sec --format ndjson | jq -c '[.concept, .period, .value]'
```

The table fits the terminal by wrapping text, never numbers, and shows the visible text
of XHTML values; long text is shortened.

### Filters

Filters select facts in every format:

```sh
ixtick extract aapl-20260926.htm --regulator sec --format table --period 2026-09-26 \
  --no-dimensions --concept Assets --concept Liabilities --concept StockholdersEquity
```

```text
┌────────────────────────────┬──────────────┬─────────────┬────────────┬───────────┐
│ concept                    │ value        │ unit        │ period     │ displayed │
├────────────────────────────┼──────────────┼─────────────┼────────────┼───────────┤
│ us-gaap:Assets             │ 404548000000 │ iso4217:USD │ 2026-09-26 │   404,548 │
│ us-gaap:Liabilities        │ 292455000000 │ iso4217:USD │ 2026-09-26 │   292,455 │
│ us-gaap:StockholdersEquity │ 112093000000 │ iso4217:USD │ 2026-09-26 │   112,093 │
│ us-gaap:StockholdersEquity │ 112093000000 │ iso4217:USD │ 2026-09-26 │   112,093 │
└────────────────────────────┴──────────────┴─────────────┴────────────┴───────────┘
4 facts
```

| Option | Keeps facts |
| --- | --- |
| `--concept NAME` | of this concept, such as `Assets` or `us-gaap:Assets`; repeat it for several |
| `--contains TEXT` | whose concept name contains the text, ignoring case |
| `--period DATE` | at this date, or for a period that ends on it |
| `--numeric`, `--text` | that are numbers, or text |
| `--no-dimensions` | without dimensions: the statement totals, not their breakdowns |

A fact appears as many times as the document reports it; the balance sheet and the
statement of equity above both report the same equity total.

The same filters are available in the library as `ixtick_core::FactFilter`.

### Labels

`--labels` adds the label of each concept, dimension and member, read from the
taxonomy files next to the document (see [`ixtick validate`](#ixtick-validate)); the
table gets a `label` column. `--label-role` chooses `terse`, `verbose`, `total`,
`documentation` or any role URI, and concepts without a label in it get their standard
label. `--language` chooses the language, such as `en-US`; by default, the first one
each concept has. Concepts of the standard taxonomies the filing does not ship, such as
the cybersecurity (`cyd`) ones, have no label unless their taxonomy package is supplied
with `--taxonomy-package` (see [Taxonomy packages](#taxonomy-packages)), and one warning
says how many. In the library, `Taxonomy::labeler(language)` looks labels up.

### Reports of several documents

A report can be spread over several Inline XBRL documents, a document set: the header
in one, facts and continuations in others. Name every document, and they are read as
one report, **in the order they are named on the command line**, which is the order
facts and findings come out in:

```sh
ixtick extract report-part1.htm report-part2.htm report-part3.htm
```

Identifiers are unique across the documents, continuations may go from one to another,
and the header may be in any of them. Each fact's `source` then has a `document` field
naming the document it is in, and so does each finding of `ixtick validate`; with one
document the field is absent. Each document supplies the taxonomy files below its own
folder. A set holds at most 256 documents and 512 MiB, and a document named twice,
under another path or through a link, is an error.

### Target documents

A document can address some facts to other target documents with the `target`
attribute. Each target document is a report of its own: the command reads the default
one, warns about the facts it leaves out, and reads another with `--target NAME`.
`ixtick validate` takes `--target` too.

### Exit status

The command exits with 1 and an error on standard error when the document is invalid,
and with 2 when the options are, for example a `--concept` prefix the document does not
use.

## `ixtick validate`

`ixtick validate` checks a document against the rules of the Inline XBRL
specification and its schema, and lists every rule it breaks with its line and column:

```sh
ixtick validate aapl-20260926.htm --regulator sec
```

```text
aapl-20260926.htm:8:1122447: warning calc11e:inconsistentCalculationUsingRounding: us-gaap:EffectiveIncomeTaxRateContinuingOperations is 0.17 (decimals 3) but its contributing facts add up to 0.1845 to 0.1895 (...)
...
aapl-20260926.htm: warning ConceptsResolvedByConvention: https://xbrl.fasb.org/us-gaap/2026/elts/us-gaap-2026.xsd was not supplied: its concepts were identified by the prefix_name convention of their identifiers
...
aapl-20260926.htm: valid, 17 warnings
```

It checks the XBRL 2.1 rules a document can break on its own too, such as a period
that ends before it starts, and warns about duplicate facts whose values disagree.

### The filing's taxonomy

It also loads the filing's taxonomy from the files next to the document, its
extension schema and linkbases, and reports the ones that are missing or broken.
ixtick never downloads anything: the standard taxonomies a filing imports (for an SEC
filing, US GAAP and DEI) are left out, and the concepts the filing's linkbases take
from them are identified by their identifiers, with one warning for each; the facts of
their concepts are not checked against a declaration either, with one warning for each
namespace, so a verdict needs the packages.

### Taxonomy packages

Supply the standard taxonomies as taxonomy packages instead, with `--taxonomy-package`
once for each archive; for an SEC filing, the US GAAP and SRT packages FASB publishes
and the yearly archive of the SEC taxonomies (`https://xbrl.sec.gov/2025.zip`);
`extract --labels` takes them too:

```sh
ixtick validate rivn-20251231.htm --regulator sec --taxonomy-package us-gaap-2025.zip \
  --taxonomy-package srt-2025.zip --taxonomy-package 2025.zip
```

The folder of the document, or the report package holding it, goes first. With
packages the taxonomy must be whole: a document no package or file supplies is an error
that names it, and so is every fact whose concept no schema declares.

### Report packages

Both commands also read report packages (Report Package 1.0): a `.xbri`, `.xbr` or
`.zip` archive with the report and the taxonomy files it needs. ixtick checks the
package against the specification, reporting the `rpe:` code of what it breaks, and
reads the report and its taxonomy from inside it. For now the package must hold one
Inline XBRL report, of one document or of several in its own folder under `reports/`,
read as a document set in file name order; a package is the only file named:

```sh
ixtick validate acme-2025.xbri
```

### Concepts, dimensions and calculations

Then it checks each fact against the declaration of its concept: the kind of period
it is reported for, and the unit of monetary and shares facts, which must be one ISO
4217 currency or `xbrli:shares`. It checks the calculation arcs too: their weights
against the debit or credit balances of their concepts, and concepts that are not
numbers.

It checks the dimensions of each context against XBRL Dimensions 1.0: that each is a
declared dimension of the right kind with a declared member, given once and never as
its default, and that each fact's context meets the hypercubes of its concept in one of
the extended link roles where it has them. It checks the dimensional taxonomy too: that
hypercubes and dimensions are abstract, that typed dimensions point to an element, that
each dimensional arc joins concepts of the right kind, that a dimension has one default
member at most, and that no domain has cycles or includes the primary items it
describes. A concept, dimension or member whose schema was not supplied is not checked.

Last, it checks the filing's calculations with Calculation 1.1 semantics, exact
decimals and the rounding interval each value's `decimals` give it, and warns about
every total that does not add up; `--calc xbrl21` checks them as XBRL 2.1 does instead,
for its own arcs only.

### Output and exit status

| Option | Output |
| --- | --- |
| `--format text` (default) | One line per finding, with its document, line and column, then a summary |
| `--format json` | One JSON document with the findings |

It exits with 1 when the document breaks a rule, not for warnings.
