# ixtick

[![CI](https://github.com/kevin3080/ixtick/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/kevin3080/ixtick/actions/workflows/ci.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/kevin3080/ixtick/badge)](https://scorecard.dev/viewer/?uri=github.com/kevin3080/ixtick)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Exact, validated Inline XBRL extraction for SEC filings, written in Rust.

**ixtick** is pronounced *"icks-tick"*. The name joins *iX*, the Inline XBRL prefix, with
the auditor's *tick mark*: the check placed next to every figure verified against its
source.

ixtick reads the Inline XBRL facts tagged in 10-K and other EDGAR filings and returns
them as a typed model. Numeric values are exact decimals, never floating point, and
every release is checked against Arelle and the SEC's own XBRL extraction.

## Try it

With a [Rust toolchain](https://rustup.rs) and any Inline XBRL document, such as the
primary `.htm` of a 10-K downloaded from EDGAR:

```sh
cargo install --git https://github.com/kevin3080/ixtick ixtick-cli
ixtick extract aapl-20260926.htm --pretty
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
a [JSON Schema](crates/ixtick-cli/schema/extract-v1.schema.json). With
`--format ndjson` each line is one fact, ready for `jq`, DuckDB or Polars:

```sh
ixtick extract aapl-20260926.htm --format ndjson | jq -c 'select(.concept == "us-gaap:Assets") | [.period.instant, .value]'
```

The command exits with 1 and an error on standard error when the document is invalid.

## Status

Pre-alpha. ixtick extracts the numeric and text facts of Inline XBRL documents,
continuations included; validation, footnotes and taxonomies come next. The Rust API
and the output format may still change.

## Performance

ixtick extracts every fact of a 10-K in milliseconds, well over an order of magnitude
faster than [Arelle](https://arelle.org) while producing the same facts. In each pair,
the left bar is Arelle and the right bar is ixtick. Methodology, memory use and how to
reproduce the numbers are in [`docs/benchmarks.md`](docs/benchmarks.md).

<!-- results:begin -->

```mermaid
xychart-beta
    title "Seconds to extract every fact: Arelle (left) vs ixtick (right)"
    x-axis ["AAPL", "JPM", "EBF", "RIVN"]
    y-axis "seconds" 0 --> 10.16
    bar [2.64, 9.23, 3.09, 3.70]
    bar [0.04, 0.29, 0.07, 0.06]
```

<!-- results:end -->

## Design

Significant design decisions are recorded in [`docs/adr`](docs/adr/README.md).

## License

Licensed under the [Apache License, Version 2.0](LICENSE).

ixtick is not affiliated with or endorsed by the U.S. Securities and Exchange Commission.
