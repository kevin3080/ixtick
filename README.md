# ixtick

[![CI](https://github.com/kevin3080/ixtick/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/kevin3080/ixtick/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/ixtick-core.svg)](https://crates.io/crates/ixtick-core)
[![PyPI](https://img.shields.io/pypi/v/ixtick.svg)](https://pypi.org/project/ixtick/)
[![docs.rs](https://img.shields.io/docsrs/ixtick-core)](https://docs.rs/ixtick-core)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](https://github.com/kevin3080/ixtick/blob/main/LICENSE)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/kevin3080/ixtick/badge)](https://scorecard.dev/viewer/?uri=github.com/kevin3080/ixtick)

Exact, validated Inline XBRL processing, written in Rust.

<!-- tagline:begin -->

Extracts every fact of a 10-K 20 to 60 times faster than Arelle, with 6 to 15 times less memory and the same facts (see [Performance](#performance)).

<!-- tagline:end -->

## Why ixtick

- **Fast**: the speed and memory figures above are measured against
  [Arelle](https://arelle.org) on real 10-K filings, in a benchmark anyone can
  reproduce (see [Performance](#performance)).
- **Exact values**: numbers are decimals, never floating point, and come out as strings
  that round-trip exactly.
- **Validation, not only extraction**: checks the rules of Inline XBRL 1.1, XBRL 2.1,
  Dimensions 1.0 and Calculation 1.1 against the report and its taxonomy.
- **Verifiable trust**: the facts of real filings are checked against Arelle and the
  SEC's own XBRL extraction, and every change runs the official Inline XBRL
  conformance suite.
- **Safe for untrusted input**: limits on every input, no network access while reading,
  fuzzing and a corpus of hostile documents.
- **Regulator-agnostic**: the model, the readers and the validation know no regulator;
  each regulator's rules live in a module of their own. The SEC (EDGAR) is the one
  supported today.

## Install

```sh
cargo install ixtick
pip install ixtick
```

Both install the `ixtick` command; pip installs a prebuilt binary and needs no
[Rust toolchain](https://rustup.rs). The Python package ships only the command; it has
no Python API yet. For the library, add `ixtick-core` to a Rust project with
`cargo add ixtick-core`.

## Quick start

The first two examples read the primary `.htm` of Apple's 10-K, downloaded from EDGAR.

A few facts as a table, selected by concept, period and dimensions:

```sh
ixtick extract aapl-20260926.htm --regulator sec --format table --period 2026-09-26 \
  --no-dimensions --concept Assets --concept Liabilities
```

```text
┌─────────────────────┬──────────────┬─────────────┬────────────┬───────────┐
│ concept             │ value        │ unit        │ period     │ displayed │
├─────────────────────┼──────────────┼─────────────┼────────────┼───────────┤
│ us-gaap:Assets      │ 404548000000 │ iso4217:USD │ 2026-09-26 │   404,548 │
│ us-gaap:Liabilities │ 292455000000 │ iso4217:USD │ 2026-09-26 │   292,455 │
└─────────────────────┴──────────────┴─────────────┴────────────┴───────────┘
2 facts
```

Every fact as one JSON line, here piped to `jq` for the net income of each year:

```sh
ixtick extract aapl-20260926.htm --regulator sec --format ndjson \
  | jq -r 'select(.concept == "us-gaap:NetIncomeLoss" and .dimensions == {}) | "\(.period.end) \(.value)"' \
  | sort -u
```

```text
2024-09-28 93736000000
2025-09-27 112010000000
2026-09-26 132175000000
```

Validation of Rivian's 10-K, with the standard taxonomies it imports supplied as
taxonomy packages:

```sh
ixtick validate rivn-20251231.htm --regulator sec --taxonomy-package us-gaap-2025.zip \
  --taxonomy-package srt-2025.zip --taxonomy-package 2025.zip
```

```text
rivn-20251231.htm:8:1283399: warning calc11e:inconsistentCalculationUsingRounding: us-gaap:NetCashProvidedByUsedInFinancingActivities is 1136000000 (decimals -6) but its contributing facts add up to 1053500000 to 1060500000 (us-gaap:ProceedsFromMinorityShareholders not reported): context c-14, unit usd, link role 9952157 - Statement - CONSOLIDATED STATEMENTS OF CASH FLOWS
rivn-20251231.htm:8:1284044: warning calc11e:inconsistentCalculationUsingRounding: us-gaap:NetCashProvidedByUsedInFinancingActivities is 886000000 (decimals -6) but its contributing facts add up to 770500000 to 777500000 (us-gaap:ProceedsFromMinorityShareholders not reported): context c-1, unit usd, link role 9952157 - Statement - CONSOLIDATED STATEMENTS OF CASH FLOWS
rivn-20251231.htm: valid, 2 warnings
```

Every option, the output format and each rule `validate` checks are described in
[`docs/cli.md`](https://github.com/kevin3080/ixtick/blob/main/docs/cli.md).

## Use it from Rust

Read a document and select facts with `FactFilter`:

```rust,no_run
use ixtick_core::{ConceptName, FactFilter, Profile};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let html = std::fs::read("aapl-20260926.htm")?;
    let report = Profile::named("sec")?.reader().read(&html)?;
    let assets = FactFilter::new()
        .concept(ConceptName::parse("us-gaap:Assets", &report)?)
        .without_dimensions();
    for fact in assets.select(&report) {
        println!("{} {:?}", fact.context_ref, fact.value.as_numeric());
    }
    Ok(())
}
```

Loading the taxonomy and validating are shown in the
[API documentation](https://docs.rs/ixtick-core).

## Performance

How fast ixtick extracts every fact of real 10-K filings, compared with
[Arelle](https://arelle.org). The sample, the methodology, every number and how to
reproduce them are in [`docs/benchmarks.md`](https://github.com/kevin3080/ixtick/blob/main/docs/benchmarks.md).

<!-- results:begin -->

Across 14 real 10-K filings, from 0.8 MiB to 15.4 MiB, ixtick extracts every fact 21 to 64 times faster than Arelle end to end (median 39x), and 22 to 81 times faster in process, with start-up excluded for both tools (median 40x). It uses 6 to 15 times less memory. This compares fact extraction only; validation is not compared yet.

Measured on 2026-12-23 with ixtick 0.0.1 and Arelle 2.49.0, on Intel(R) Core(TM) i5-8265U CPU @ 1.60GHz, 8 logical cores, Linux 7.2.9-201.fc44.x86_64, rustc 1.100.0 (0ef1bc386 2026-11-09) and Python 3.12.13.

![How many times faster ixtick extracts the facts than Arelle](https://raw.githubusercontent.com/kevin3080/ixtick/main/docs/img/benchmark-speedup.svg)

<!-- results:end -->

## What it checks today

- **Inline XBRL 1.1**: facts, continuations, footnotes, transformations, reports spread over several documents, and the rules of the specification.
- **XBRL 2.1**: the rules a report can break on its own, and its facts against the filing's taxonomy.
- **Dimensions 1.0**: the dimensions of contexts and facts, and the dimensional taxonomy.
- **Calculation 1.1**: every total with exact decimals; XBRL 2.1 calculations on request.
- **Report Packages 1.0 and Taxonomy Packages 1.0**: reads and checks them.

The details are in [`docs/cli.md`](https://github.com/kevin3080/ixtick/blob/main/docs/cli.md#ixtick-validate).

Results against the official
[Inline XBRL 1.1 conformance suite](https://specifications.xbrl.org/work-product-index-inline-xbrl-inline-xbrl-1.1.html)
of XBRL International, by group, with what is out of scope and what the failures mean,
are in [`docs/conformance.md`](https://github.com/kevin3080/ixtick/blob/main/docs/conformance.md).

<!-- conformance:begin -->

ixtick passes **207 of the 276 cases** in scope (75 %). Another 143 cases test features ixtick does not support yet.

<!-- conformance:end -->

## Security

ixtick treats every document as untrusted. Reading never resolves external entities or
DTDs and never touches the network, and configurable limits bound the size, nesting,
counts and work of every input, failing with an error when one is reached. The parsers
are fuzzed every day and tested against a corpus of hostile documents. The threats
and their controls are in [`docs/threat-model.md`](https://github.com/kevin3080/ixtick/blob/main/docs/threat-model.md); report
vulnerabilities as described in [`SECURITY.md`](https://github.com/kevin3080/ixtick/blob/main/SECURITY.md).

## Status

Pre-alpha. Version 0.0.1 is published on crates.io (`ixtick-core`, the library, and
`ixtick`, the command) and on PyPI (`ixtick`, the command). The Rust API and the output
format may still change. Significant design decisions are recorded in
[`docs/adr`](https://github.com/kevin3080/ixtick/blob/main/docs/adr/README.md).

## Roadmap

Planned, in this order; none of it is implemented yet:

- ESEF, the European single electronic format, as the second regulator: Inline XBRL
  document sets and the ESEF rules.
- Binding readiness: the presentation linkbase, cancellation and progress reporting, one
  output format shared by every binding, a taxonomy loaded once for many reports, and
  telling the caller which taxonomy packages a report needs.
- The Python API, released as 0.1.
- The complete XBRL 2.1 and Dimensions 1.0 (the Core module), starting with plain XML
  instances, aiming at the XBRL International software certification.
- Supersociedades (Colombia) as a regulator.
- HMRC and Companies House (United Kingdom) as regulators.
- Node bindings.

## About

**ixtick** is pronounced *"icks-tick"*. The name joins *iX*, the Inline XBRL prefix, with
the auditor's *tick mark*: the check placed next to every figure verified against its
source.

Licensed under the [Apache License, Version 2.0](https://github.com/kevin3080/ixtick/blob/main/LICENSE).

ixtick is not affiliated with or endorsed by XBRL International, the SEC or any other
regulator.
