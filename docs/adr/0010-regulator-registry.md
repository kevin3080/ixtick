# 0010. Regulators are chosen at run time from a registry

- Status: Accepted
- Date: 2026-12-22

## Context

ADR 0004 puts each regulator in its own module behind a Cargo feature, but the facade
still registered the SEC by hand: `transforms()` named it under a `cfg` and applied
every regulator compiled in. Adding ESEF that way would mean another edit to the
facade, and a build with both would read every document with the transformations of
both, with no way to tell which rules apply. ixtick is meant to process reports from
any regulator, so the regulator has to be a choice made when a report is read, not a
consequence of how ixtick was built.

## Decision

- `regulator/mod.rs` keeps the list of the regulators a build includes, each entry
  behind its Cargo feature. It is the only place where a regulator or its feature is
  named outside the regulator's own module; `regulator::available()` and
  `regulator::find(id)` read it.
- A `Profile` in the facade is the regulator a report is read with, or none:
  `Profile::generic()` (`none`) or `Profile::named(id)`. Generic XBRL is the default
  everywhere: `read_inline` and the command line without `--regulator`.
- The `Regulator` trait gains only what this needed: `Send + Sync + Debug`, so that a
  profile can hold a `&'static dyn Regulator`, and the namespaces of its
  transformations. Validation rules of its own wait for the regulator that needs them
  (ESEF).
- The transformations of the regulators a build includes but a profile leaves out are
  excluded by namespace in the `TransformRegistry`. A document that uses one fails
  with `TransformError::NotChosen`, which names the regulator, and the command line
  adds the option to pass, `--regulator sec`.
- The command line offers `--regulator` on `extract` and `validate`, with the
  profiles of the build as its values.
- The architecture test rejects any reference to a specific regulator, its module or
  its feature, outside `regulator/`.

## Consequences

- Adding a regulator adds its module, its feature and its entry in the list; it does
  not modify the facade, the model, the readers or another regulator.
- Reading an SEC filing needs `--regulator sec` (`Profile::named("sec")` in the
  library). The error of a document read without it says so.
- Excluding the transformations of other regulators keeps the generic profile strict,
  as the specification requires, without hiding why a document fails.
- The list in `regulator/mod.rs` is written by hand. Registration through linker
  sections (`inventory`, `linkme`) would remove that line per regulator, at the cost
  of a dependency that does not work on every target, WebAssembly included.

## Alternatives considered

- Apply every regulator compiled in, as before: convenient for the SEC alone, but the
  rules in force would depend on the build and not on the report.
- Detect the regulator from the document: no element of an Inline XBRL document says
  which regulator receives it, and guessing from namespaces would fail silently.
