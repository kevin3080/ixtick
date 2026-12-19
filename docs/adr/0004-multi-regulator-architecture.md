# 0004. Multi-regulator layered architecture

- Status: Accepted
- Date: 2026-12-19

## Context

ixtick starts with SEC filings, but XBRL is an international standard used by many
regulators, including securities and corporate supervisors across Latin America. They
share the XBRL 2.1 and Dimensions model, yet differ in input format (Inline XBRL or
plain XML instances), extra transformations, taxonomies, entity identifiers and
validation rules. Mixing regulator-specific behaviour into the shared code would make
every new regulator a change to code that all others depend on.

ixtick is limited to the XBRL family of standards. Non-XBRL formats, such as UBL
electronic invoicing, are out of scope.

## Decision

Organize the library in layers whose dependencies point in one direction only:

1. **Model**: the universal XBRL model (`Report`, `Fact`, `Context`, `Unit`, `Period`,
   `Entity`, `QName`), errors and parse limits. It knows nothing about any regulator
   or input format.
2. **Transformations**: the `Transform` trait, the registry and the XBRL International
   transformations.
3. **Format readers**: each input format produces the same model. Inline XBRL comes
   first; plain XML instances come later. Data that only exists in one format, such
   as the Inline XBRL `format`, `scale` and hidden flag, lives in optional
   format-specific metadata rather than in the core fact.
4. **Regulators**: one module per regulator implements a `Regulator` trait and
   contributes its own transformations and, later, validation rules. The SEC is the
   first, with its `ixt-sec` transformations.
5. **Facade, CLI and bindings**: assemble readers and regulators for the caller.

Lower layers never depend on higher ones, and regulators never depend on each other.
Each regulator sits behind a Cargo feature (`sec` enabled by default). Downloading
documents from a regulator's systems never happens in the library core.

Everything lives in `ixtick-core` while there is a single regulator. Module boundaries
follow the future crate boundaries, so a regulator moves into its own crate when a
second one arrives.

## Consequences

- Adding a regulator adds a module and a feature; it does not modify the model, the
  readers or other regulators.
- The model stays usable for any XBRL report, whatever its source.
- Splitting into crates later is mechanical because dependencies already flow one way.
- Defining the `Regulator` trait before a second regulator exists risks shaping it
  around the SEC; it stays minimal until a second implementation proves its shape.

## Alternatives considered

- Regulator logic spread through the parser behind conditionals: fastest to start,
  but every regulator touches shared code.
- One crate per layer from day one: clean, but premature with a single regulator.
