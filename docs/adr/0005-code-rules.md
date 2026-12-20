# 0005. Code rules: few hard limits, written reasons for exceptions

- Status: Accepted
- Date: 2026-12-20

## Context

ixtick reads untrusted documents and promises exact values, so some properties must
never regress: memory safety, no floating point in values, no panics on hostile
input. Code should also stay easy to read. But rules applied mechanically produce
their own mess: tiny functions and files created only to satisfy a counter, and
abstractions with a single implementation. Rules have to protect readability, not
measure size.

## Decision

Rules live in tools (`Cargo.toml`, `clippy.toml` and `tests/architecture.rs`), in
three tiers:

1. **Never allowed.** `unsafe_code`, `float_arithmetic`, `todo`, `unimplemented` and
   `dbg_macro`. `ixtick-core` forbids them, so the compiler rejects any `#[allow]`.
   The CLI cannot forbid Clippy lints, because clap's derive output allows the whole
   restriction group, so the architecture test rejects any `#[allow]` or `#[expect]`
   naming them, or that group, anywhere in the workspace.
2. **Not in library code.** `unwrap`, `expect`, `panic`, `unreachable`, indexing and
   string slicing, a discarded `#[must_use]` value or error cause, and, in
   `ixtick-core`, arithmetic that can overflow. Tests may allow the panicking ones,
   since a failing test should fail loudly. Release builds keep overflow checks, so an
   overflow that slips through panics instead of producing a wrong value.
3. **Readability thresholds.** Nesting up to 4 levels and cognitive complexity up to
   15 per function. These penalize what makes code hard to follow (deep nesting,
   long `else if` chains) rather than length: a long but flat `match` is fine. An
   exception is allowed with a reason, which every `#[allow]` must carry.

The architecture test also checks the layers of ADR 0004: a module uses only its
own layer and lower ones, and regulators never use each other.

When code needs judgement rather than a tool:

- Dispatch on one value with `match`, not a chain of `else if`.
- Return early instead of nesting; `let ... else` keeps the happy path flat.
- Extract a function when its name explains something, not to lower a line count.
- Split a module when it has two reasons to change, not because it is long.
- Add a trait when a second implementation or a test needs it, not in advance.
- Prefer the standard library and the existing dependencies to a new crate.

## Consequences

- Breaking a guarantee fails the build or the tests, locally and in CI.
- No rule limits the number of files, functions or lines per module, so a feature
  does not grow files to satisfy the tools.
- A rule is added when a real problem repeats, with this record updated, never in
  advance. Exceptions are visible in review through their reasons.

## Alternatives considered

- Strict size limits (functions under 60 lines, few arguments): rejected, because they
  split readable linear code and push towards many small files.
- Rules enforced only by SonarQube Cloud: it runs after pushing and outside the local
  workflow; Clippy fails earlier. Sonar stays as a second net through the Clippy
  report it imports.
