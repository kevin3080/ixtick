# 0006. Validation reports findings instead of stopping

- Status: Accepted
- Date: 2026-12-20

## Context

Until now ixtick checked a document only as far as it needed to read its facts: it
returned an error when a fact could not be built, for example when it named a context
that does not exist. The Inline XBRL specification and its schema also have rules that
leave the facts readable, such as `ix:hidden` coming after `ix:resources` or a
document without `ix:references`. A reader that stopped at the first such problem would
hide every other one, and would refuse filings whose facts are fine.

## Decision

The reader keeps two kinds of problem apart:

- **Errors** (`ixtick_core::Error`) stop reading, because no correct report can be
  built: malformed XML, a limit exceeded, a fact without its context or unit, or an
  `id` used twice.
- **Findings** (`ixtick_core::Finding`) record a broken rule and reading goes on. They
  are collected in `Report::findings`, each with its rule, a message and the byte
  offset where it was found. A rule has a severity; the rules of the specification are
  all errors, so a document with any finding is invalid even though its facts can be
  read.

A finding names its rule with the code the XBRL International conformance suite uses,
where it has one (`HeaderAbsent`, `MisplacedIXElement`), so results can be compared
with other processors. `Rule` is `#[non_exhaustive]`: later rules, such as those of
XBRL 2.1 and calculations, are added without breaking users.

`ixtick validate` prints the findings and exits with status 1 when any is an error.
`ixtick extract` still returns the facts of a document with findings.

## Consequences

- One run reports every problem of a document, with its line and column.
- The conformance runner counts an invalid case as rejected when reading fails or a
  finding is an error, and fails a valid case that produces any.
- Rules that need more than the document, such as calculation checks against the
  filing's taxonomy, will add findings to the same list from their own module.
