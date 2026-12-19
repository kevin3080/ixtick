# 0002. Exact decimal values

- Status: Accepted
- Date: 2026-12-19

## Context

XBRL numeric facts are `xs:decimal` values written as exact decimal text. Converting
them to binary floating point loses exactness: `0.1 + 0.2` is not `0.3`, `1234567.89`
is stored as `1234567.8899999999`, and integers above 2^53 lose precision. Users such
as banks, auditors and validation rules need the number the filer reported, and
calculation checks must add and compare values without spurious differences.

Across the 11,095 numeric facts of the four reference 10-K filings, the largest
magnitude has 14 significant digits and the longest fraction has 7 digits.

## Decision

Represent numeric values with [`rust_decimal`](https://crates.io/crates/rust_decimal),
which holds up to 28 significant digits exactly. Format transformation, `scale` and
`sign` are applied with decimal arithmetic only; `f64` is never used for financial
values, and Clippy's `float_arithmetic` lint is denied workspace-wide.

A value that does not fit is reported as an error. It is never rounded silently.

## Consequences

- Values round-trip exactly and can be compared and summed safely.
- The 28-digit range covers real filings with a wide margin.
- Bindings expose values as exact decimal types (`decimal.Decimal` in Python, a
  decimal string or decimal type in Node) rather than floats.

## Alternatives considered

- `f64`: convenient and fast, but inexact for financial data.
- `bigdecimal`: arbitrary precision, at the cost of heap allocation per value and
  slower arithmetic. It remains the fallback if a filing ever exceeds 28 digits.
