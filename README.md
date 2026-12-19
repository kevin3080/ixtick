# ixtick

Exact, validated Inline XBRL extraction for SEC filings, written in Rust.

ixtick reads the Inline XBRL facts tagged in 10-K and other EDGAR filings and returns
them as a typed model. Numeric values are exact decimals, never floating point, and
every release is checked against Arelle and the SEC's own XBRL extraction.

## Status

Pre-alpha. Nothing is usable yet.

## License

Licensed under the [Apache License, Version 2.0](LICENSE).

ixtick is not affiliated with or endorsed by the U.S. Securities and Exchange Commission.
