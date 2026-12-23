# ixtick

[![CI](https://github.com/kevin3080/ixtick/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/kevin3080/ixtick/actions/workflows/ci.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/kevin3080/ixtick/badge)](https://scorecard.dev/viewer/?uri=github.com/kevin3080/ixtick)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](https://github.com/kevin3080/ixtick/blob/main/LICENSE)

Exact, validated Inline XBRL processing, written in Rust.

<!-- tagline:begin -->

Extracts every fact of a 10-K 20 to 60 times faster than Arelle, with 6 to 15 times less memory and the same facts (see [Performance](#performance)).

<!-- tagline:end -->

**ixtick** is pronounced *"icks-tick"*. The name joins *iX*, the Inline XBRL prefix, with
the auditor's *tick mark*: the check placed next to every figure verified against its
source.

ixtick reads the facts of Inline XBRL reports, returns them as a typed model and
validates them against the XBRL specifications and the report's taxonomy. It is
regulator-agnostic by design: the model, the readers and the validation know no
regulator, and each regulator's rules live in a module of their own. Today the
supported and tested profile is the SEC's (EDGAR), so the examples below use 10-K
filings. Numeric values are exact decimals, never floating point, and every change
is checked against Arelle, the SEC's own XBRL extraction and the official Inline XBRL
conformance suite.

## Performance

How fast ixtick extracts every fact of real 10-K filings, compared with
[Arelle](https://arelle.org). The sample, the methodology, every number and how to
reproduce them are in [`docs/benchmarks.md`](https://github.com/kevin3080/ixtick/blob/main/docs/benchmarks.md).

<!-- results:begin -->

Across 14 real 10-K filings, from 0.8 MiB to 15.4 MiB, ixtick extracts every fact 21 to 64 times faster than Arelle end to end (median 39x), and 22 to 81 times faster in process, with start-up excluded for both tools (median 40x). It uses 6 to 15 times less memory. This compares fact extraction only; validation is not compared yet.

Measured on 2026-12-23 with ixtick 0.0.1 and Arelle 2.49.0, on Intel(R) Core(TM) i5-8265U CPU @ 1.60GHz, 8 logical cores, Linux 7.2.9-201.fc44.x86_64, rustc 1.100.0 (0ef1bc386 2026-11-09) and Python 3.12.13.

![How many times faster ixtick extracts the facts than Arelle](https://raw.githubusercontent.com/kevin3080/ixtick/main/docs/img/benchmark-speedup.svg)

![Peak memory extracting every fact](https://raw.githubusercontent.com/kevin3080/ixtick/main/docs/img/benchmark-memory.svg)

<!-- results:end -->

## Try it

Install the `ixtick` command with Cargo, which needs a
[Rust toolchain](https://rustup.rs), or with pip, which installs a prebuilt binary:

```sh
cargo install ixtick
pip install ixtick
```

The Python package ships only the command; it has no Python API yet.
`cargo install --git https://github.com/kevin3080/ixtick ixtick` installs the latest
`main`.

Then run it on any Inline XBRL document; the examples use the primary `.htm` of a 10-K
downloaded from EDGAR:

```sh
ixtick extract aapl-20260926.htm --regulator sec --pretty
```

`--regulator` chooses the regulator whose extensions apply to the document, such as
the `ixt-sec` transformations of SEC filings; without it the document is read as
generic XBRL. A document that uses the transformations of a regulator that was not
chosen fails with an error that names the option to pass. `ixtick extract --help`
lists the regulators of the build.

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
a [JSON Schema](https://github.com/kevin3080/ixtick/blob/main/crates/ixtick-cli/schema/extract-v1.schema.json). With
`--format ndjson` each line is one fact, ready for `jq`, DuckDB or Polars:

```sh
ixtick extract aapl-20260926.htm --regulator sec --format ndjson | jq -c '[.concept, .period, .value]'
```

Filters select facts in every format, and `--format table` shows them for reading at a
terminal. The table fits the terminal by wrapping text, never numbers, and shows the
visible text of XHTML values:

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

`--labels` adds the label of each concept, dimension and member, read from the
taxonomy files next to the document (see `ixtick validate` below); the table gets a
`label` column. `--label-role` chooses `terse`, `verbose`, `total`, `documentation`
or any role URI, and concepts without a label in it get their standard label.
`--language` chooses the language, such as `en-US`. Concepts of the standard
taxonomies the filing does not ship, such as the cybersecurity (`cyd`) ones, have no
label unless their taxonomy package is supplied (see `--taxonomy-package` below), and
one warning says how many. In the library,
`Taxonomy::labeler(language)` looks labels up.

A document can address some facts to other target documents with the `target`
attribute. Each target document is a report of its own: the command reads the default
one, warns about the facts it leaves out, and reads another with `--target NAME`.

The command exits with 1 and an error on standard error when the document is invalid,
and with 2 when the options are, for example a `--concept` prefix the document does not
use.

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
It also loads the filing's taxonomy from the files next to the document, its
extension schema and linkbases, and reports the ones that are missing or broken.
ixtick never downloads anything: the standard taxonomies a filing imports (for an SEC
filing, US GAAP and DEI) are left out, and the concepts the filing's linkbases take from them are
identified by their identifiers, with one warning for each; the facts of their concepts
are not checked against a declaration either, with one warning for each namespace, so
a verdict needs the packages. Supply them as taxonomy
packages instead, with `--taxonomy-package` once for each archive; for an SEC filing,
the US GAAP and SRT packages FASB publishes and the yearly archive of the SEC taxonomies
(`https://xbrl.sec.gov/2025.zip`); `extract --labels` takes them too:

```sh
ixtick validate rivn-20251231.htm --regulator sec --taxonomy-package us-gaap-2025.zip \
  --taxonomy-package srt-2025.zip --taxonomy-package 2025.zip
```

With packages the taxonomy must be whole: a document no package or file supplies is
an error that names it, and so is every fact whose concept no schema declares.

Both commands also read report packages (Report Package 1.0): a `.xbri`, `.xbr` or
`.zip` archive with the report and the taxonomy files it needs. ixtick checks the
package against the specification, reporting the `rpe:` code of what it breaks, and
reads the report and its taxonomy from inside it. For now the package must hold one
Inline XBRL report of a single document:

```sh
ixtick validate acme-2025.xbri
```

Then it checks each fact against the declaration of its concept: the kind of period
it is reported for, and the unit of monetary and shares facts, which must be one ISO
4217 currency or `xbrli:shares`. It checks the calculation arcs too: their weights
against the debit or credit balances of their concepts, and concepts that are not
numbers. It checks the dimensions of each context against XBRL Dimensions 1.0: that
each is a declared dimension of the right kind with a declared member, given once and
never as its default, and that each fact's context meets the hypercubes of its
concept in one of the extended link roles where it has them. It checks the dimensional
taxonomy too: that hypercubes and dimensions are abstract, that typed dimensions point
to an element, that each dimensional arc joins concepts of the right kind, that a
dimension has one default member at most, and that no domain has cycles or includes
the primary items it describes. A concept, dimension or member whose schema was not
supplied is not checked. Last, it checks the filing's calculations with Calculation
1.1 semantics, exact decimals and the rounding interval each value's `decimals` give
it, and warns about every total that does not add up; `--calc xbrl21` checks them as XBRL 2.1 does instead. It exits with 1 when the
document breaks a rule, not for warnings; `--format json` prints the findings as
JSON.

## Status

Pre-alpha. ixtick extracts the numeric and text facts of Inline XBRL documents,
continuations included, with their footnotes, loads the taxonomy a filing ships with,
checks the rules of the Inline XBRL specification and the XBRL 2.1 rules a document
can break on its own, checks facts and calculation arcs against the declarations of
their concepts, checks the dimensions of contexts and facts, checks its calculations,
and reads the labels of its concepts, from the filing and from the taxonomy packages
it is given. It reads report packages that hold one Inline XBRL document. The Rust API and the output format may still change.

## Roadmap

Planned, in this order; none of it is implemented yet:

- ESEF, the European single electronic format, as the second regulator: Inline XBRL
  document sets and the ESEF rules.
- The complete XBRL 2.1 and Dimensions 1.0 (the Core module), aiming at the XBRL
  International software certification.
- Plain XML XBRL instances.
- Supersociedades (Colombia) as a regulator.
- HMRC and Companies House (United Kingdom) as regulators.

## Conformance

ixtick is tested against the official
[Inline XBRL 1.1 conformance suite](https://specifications.xbrl.org/work-product-index-inline-xbrl-inline-xbrl-1.1.html)
of XBRL International. Results by group, what is out of scope and what the failures
mean are in [`docs/conformance.md`](https://github.com/kevin3080/ixtick/blob/main/docs/conformance.md).

<!-- conformance:begin -->

ixtick passes **195 of the 262 cases** in scope (74 %). Another 157 cases test features ixtick does not support yet.

<!-- conformance:end -->

## Design

Significant design decisions are recorded in [`docs/adr`](https://github.com/kevin3080/ixtick/blob/main/docs/adr/README.md).

## License

Licensed under the [Apache License, Version 2.0](https://github.com/kevin3080/ixtick/blob/main/LICENSE).

ixtick is not affiliated with or endorsed by XBRL International, the SEC or any other
regulator.
