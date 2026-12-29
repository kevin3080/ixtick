# Fuzzing

ixtick reads documents from third parties, so every public entry point is fuzzed with
[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) (libFuzzer). No input may cause
a panic, an infinite loop or unbounded memory use.

| Target | Input |
|---|---|
| `inline_document` | Any bytes, read as an Inline XBRL document |
| `header` | Text placed inside `ix:resources`, to reach contexts and units directly |
| `numeric_fact` | The content of an `ix:nonFraction`, with a format and scale picked by the first two bytes; values must stay in canonical form |
| `nested_facts` | A nesting of facts, footnotes, `ix:exclude` and markup, one byte per element, read on a small stack; the outermost fact must have the text of what it holds |
| `transforms` | Text given to every registered transformation |
| `taxonomy` | A schema and, after the first zero byte, a linkbase it can refer to as `ex_lab.xml`, loaded as a taxonomy |
| `package` | Any bytes, read as a taxonomy package (ZIP) and loaded as a taxonomy from its entry points |
| `decode_document` | Any bytes, decoded as the text of an XML document; text decoded from UTF-16 must be valid UTF-8 |
| `line_columns` | Any bytes, with the line and column of every offset in them; lines and columns start at one and never go back as the offset grows |

## Running

cargo-fuzz needs a nightly toolchain:

```bash
rustup toolchain install nightly --profile minimal
cargo install cargo-fuzz --locked
cd fuzz
cargo +nightly fuzz run inline_document corpus/inline_document seeds/inline_document -- -max_total_time=300
```

`seeds/` holds small hand-written inputs; `corpus/` (not committed) grows as libFuzzer
finds new paths. The [Fuzz workflow](../.github/workflows/fuzz.yml) runs every target
for one minute on pull requests that change the library and for fifteen minutes daily,
keeping its corpus between runs.

## When a target finds a crash

libFuzzer saves the input under `artifacts/<target>/`; on CI it is uploaded as a
workflow artifact. Reproduce it with `cargo +nightly fuzz run <target> <file>`, fix the
cause, and add the input as a regression test in `ixtick-core`.

This crate is its own workspace and is never published. libFuzzer is licensed under
NCSA, which applies only to the fuzzing binaries, never to ixtick.
