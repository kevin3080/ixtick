# Fixtures

Everything in this directory except this file is generated locally and never
committed. See [`scripts/README.md`](../scripts/README.md) to regenerate it.

| Directory | Content |
| --- | --- |
| `edgar/` | 10-K filings downloaded from EDGAR, with `manifest.json` |
| `benchmark/` | The wider sample of 10-K filings the benchmark measures, with `manifest.json` recording each document's size and fact count |
| `packages/` | Standard taxonomy packages those filings import, with `manifest.json` |
| `esef/` | ESEF report packages downloaded from filings.xbrl.org, the ESEF and IFRS taxonomies they import in `packages/`, and `manifest.json` |
| `expected/arelle/` | Facts extracted by Arelle from each Inline XBRL document |
| `expected/sec/` | Facts extracted by Arelle from each SEC-extracted XML instance |
| `expected/arelle-taxonomy/` | Concepts, arcs and labels of each filing's own taxonomy, read by Arelle |
| `expected/arelle-calculations/` | Calculation 1.1 findings of each filing, checked by Arelle |
| `expected/arelle-calculations-xbrl21/` | XBRL 2.1 calculation findings of each filing, checked by Arelle |
| `expected/arelle-labels/` | Standard and terse labels of the names each filing's facts use, as Arelle reads them |
| `expected/arelle-concepts/` | Types of the concepts each filing's facts and calculation arcs use, as Arelle derives them |
| `expected/arelle-dimensions/` | Whether each filing's facts meet the hypercubes of each role where their concept has them, as Arelle decides |
| `expected/arelle-esef/` | Facts and findings of each ESEF report, validated by Arelle with its ESEF rules |
| `expected/comparison.json` | Fact-by-fact agreement between both references |
| `conformance/` | XBRL International Inline XBRL 1.1 conformance suite |

## Reference of each regulator

| Regulator | Real filings | Reference | Regenerate |
| --- | --- | --- | --- |
| SEC | `edgar/` | Arelle 2.49.0 with its EDGAR plugin 26.4, and the XML instances the SEC extracts | `fetch_edgar.py`, then `extract_reference.py` |
| ESEF | `esef/` | Arelle 2.49.0 with its ESEF plugin 1.2025.00 and the `esef-2025` rules | `fetch_esef.py`, then `extract_esef.py` |

The ESEF rules of 2025 accept reports on the 2024 and 2025 taxonomies. The rules of
national authorities and UKSEF are out of scope.
