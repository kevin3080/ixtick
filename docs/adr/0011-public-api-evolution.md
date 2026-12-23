# 0011. The public API can grow without breaking callers

- Status: Accepted
- Date: 2026-12-23

## Context

ixtick will be released as 0.1 with Python bindings, and later bindings for Node,
WebAssembly, Java and .NET. Each release then promises callers that their code keeps
compiling, and the model is certain to grow: ESEF, Supersociedades and the plain XML
instance reader will add fields to facts, reports and taxonomies, and variants to
values. Until now every public struct could be built with a struct expression and
every enum matched without a wildcard, so adding any field or variant would break
callers. The same item was also reachable under two paths, such as
`ixtick_core::TaxonomyLoader` and `ixtick_core::dts::TaxonomyLoader`, doubling what
the API had to keep stable.

## Decision

- Public structs and enums that may grow are `#[non_exhaustive]`: the report, its
  facts, contexts, units, footnotes and relationships, the taxonomy and its parts,
  `Limits`, `FactValue`, `FactKind` and the errors. Callers read their fields, and
  match their variants with a wildcard arm.
- Enums closed by a specification stay exhaustive, and their rustdoc names the
  specification: `Period`, `PeriodDate`, `Dimension`, `Decimals`, `PeriodType`,
  `Balance`, `ContextElement` and `ConceptName`. A new variant there would mean a new
  version of the specification, which is a breaking change anyway.
- Types callers build get a way to build them that survives new fields: `Default`
  where every field has a natural empty value (`Report`, `Taxonomy`), chainable
  setters for `Limits` (`Limits::default().with_max_facts(100)`), and constructors
  with the required fields where another crate needs one (`Context`, `Entity`,
  `Unit`, `ConceptArc`, `Label`, `TypeDefinition`). Reports and facts are read from
  documents, not built, so `Fact` has no constructor.
- Public functions never gain parameters: new options go through builders (`with_*`
  methods) or option structs.
- Every item has one path. Types live at the crate root; the only public modules are
  the extension points, `transform` (custom transformations and the namespaces of the
  XBRL International registries) and `regulator` (the registry and the `Regulator`
  trait). Regulators themselves are reached through `regulator::find`, never by
  module.
- CI runs `cargo-semver-checks` on every pull request against its base. While the
  version is 0.0.0 every change may break the API; from 0.1.0 on, a pull request
  that breaks it fails until it raises the version.

## Consequences

- Adding a field or a variant to a type that may grow is a minor change.
- Code outside the crate cannot use struct update syntax on these types. Tests that
  need a report read one from a small Inline XBRL document, as callers do.
- Matching `FactValue` needs a wildcard arm. The command line fails with an error,
  rather than printing something wrong, if a new kind of value reaches it before its
  output knows the kind.
- Moving a type between internal modules no longer touches the API.

## Alternatives considered

- Builders for every type: more code to keep, for types callers only read.
- Keeping the modules public as namespaces (`dts`, `query`, `model`): a structure that
  mirrors the implementation, which would then be frozen by the API.
