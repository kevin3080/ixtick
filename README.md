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

## Status

Pre-alpha. Nothing is usable yet.

## Design

Significant design decisions are recorded in [`docs/adr`](docs/adr/README.md).

## License

Licensed under the [Apache License, Version 2.0](LICENSE).

ixtick is not affiliated with or endorsed by the U.S. Securities and Exchange Commission.
