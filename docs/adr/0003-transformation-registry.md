# 0003. Extensible transformation registry

- Status: Accepted
- Date: 2026-12-19

## Context

Inline XBRL facts carry a `format` attribute naming a transformation that turns the
displayed text into the XBRL value, for example `ixt:num-dot-decimal` for `1,234.56`
or `ixt-sec:durwordsen` for `four years`. Transformations are identified by expanded
name (namespace and local name). XBRL International has published several registry
versions with different namespaces and some renamed functions, and regulators such as
the SEC publish their own registries. New transformations will keep appearing.

## Decision

Each transformation implements a `Transform` trait and is looked up by expanded name
in a `TransformRegistry`. The base registry contains the XBRL International
transformations, with aliases for every registry version. Each regulator module
registers its own transformations, such as the SEC's `ixt-sec` set (see
[ADR 0004](0004-multi-regulator-architecture.md)). Callers can register additional
transformations without modifying existing ones.

An unknown transformation is an error that names the format, never a silent
pass-through.

## Consequences

- Adding a transformation, or a whole regulator registry, is a new type plus one
  registration, which keeps the design open for extension and closed for modification.
- Each transformation is small and testable in isolation, including with property
  tests.
- Lookup by expanded name makes documents independent of the prefixes they declare.

## Alternatives considered

- A single `match` on the format name: simple, but every new transformation edits the
  same function and it cannot be extended by users.
