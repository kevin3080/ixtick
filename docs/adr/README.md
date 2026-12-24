# Architecture decision records

Each record captures one significant decision, the context that drove it and its
consequences. Records are immutable once accepted; a later record supersedes an earlier
one instead of editing it.

| ADR | Title | Status |
| --- | --- | --- |
| [0001](0001-streaming-xml-parser.md) | Streaming XML parser | Accepted |
| [0002](0002-exact-decimal-values.md) | Exact decimal values | Accepted |
| [0003](0003-transformation-registry.md) | Extensible transformation registry | Accepted |
| [0004](0004-multi-regulator-architecture.md) | Multi-regulator layered architecture | Accepted |
| [0005](0005-code-rules.md) | Code rules: few hard limits, written reasons for exceptions | Accepted |
| [0006](0006-validation-findings.md) | Validation reports findings instead of stopping | Accepted |
| [0007](0007-taxonomy-loading.md) | Taxonomies load from supplied documents, without downloads | Accepted |
| [0008](0008-calculation-semantics.md) | Calculations are checked with Calculation 1.1 semantics | Accepted |
| [0009](0009-taxonomy-packages.md) | Standard taxonomies come from taxonomy packages the user supplies | Accepted |
| [0010](0010-regulator-registry.md) | Regulators are chosen at run time from a registry | Accepted |
| [0011](0011-public-api-evolution.md) | The public API can grow without breaking callers | Accepted |
| [0012](0012-inline-document-sets.md) | A document set is read as one report in one position space | Accepted |
