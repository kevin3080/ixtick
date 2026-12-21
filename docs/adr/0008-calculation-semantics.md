# 0008. Calculations are checked with Calculation 1.1 semantics

- Status: Accepted
- Date: 2026-12-21

## Context

A calculation arc says that a total is the weighted sum of its contributing concepts.
Two specifications define how to check it against the facts of a report:

- **XBRL 2.1** (§5.2.5.2, arcrole `http://www.xbrl.org/2003/arcrole/summation-item`)
  rounds each contributing value to its own `decimals`, adds them, rounds the sum to
  the total's `decimals` and compares. Rounding before adding makes totals that a
  filer computed correctly from unrounded numbers look inconsistent, and a total with
  any duplicate fact is not checked at all.
- **Calculation 1.1** (2023, arcrole `https://xbrl.org/2023/arcrole/summation-item`)
  treats a value with `decimals` d as the interval of values within half a unit of its
  d-th place. A total is consistent when its interval meets the sum of its
  contributors' intervals, each multiplied by its weight. Duplicates that agree are
  merged into the interval they share.

Filings use both arcroles: the 2026 10-Ks of Apple and EBF in `fixtures/edgar` use
the 2023 one, those of JPMorgan and Rivian the 2003 one. Arelle applies Calculation
1.1 to both arcroles in its Calculation 1.1 modes.

## Decision

- **Calculation 1.1 in round-to-nearest mode, for both arcroles,** by default. Its
  rules are the current recommendation of XBRL International and give far fewer false
  inconsistencies.
- The classic XBRL 2.1 algorithm is available as `CalculationMode::Xbrl21`
  (`ixtick validate --calc xbrl21`) for those who need its exact results. It checks
  only the 2003 arcrole, which is all an XBRL 2.1 processor knows: each contributing
  value is rounded half to even to its own `decimals`, the weighted sum is rounded to
  the total's `decimals`, and a total or contributor reported by more than one fact
  in a binding is not checked. An inconsistency is `xbrl.5.2.5.2:calcInconsistency`,
  a warning.
- An inconsistent total is a **warning**, not an error: XBRL 2.1 calls it an
  inconsistency and leaves the report valid, as Arelle and the SEC treat it. Two arcs
  from the same total to the same concept break Calculation 1.1 and are an error.
- A total is checked once per set of equivalent contexts and units, the same keys the
  duplicate facts check uses. A total is not checked when its facts or those of a
  contributor disagree, have no `decimals`, or have digits beyond their `decimals`
  (`calc11e:excessDigits`, a warning).
- The network comes from `Taxonomy::network`, which resolves prohibited and
  overridden arcs (XBRL 2.1 §3.5.3.9.7) once for every check that needs relationships.
- All arithmetic uses exact decimals with checked operations; a bound beyond what a
  decimal holds leaves the interval open on that side, so an overflow can hide an
  inconsistency but never report a false one.

## Consequences

- `ixtick_core::validate(&report, &taxonomy)` returns the findings, `Validator`
  chooses the mode, and `ixtick validate` prints them with the line and column of the
  total.
- The findings match Arelle's results in both modes, Calculation 1.1 round to nearest
  and XBRL 2.1, on every filing in `fixtures/edgar`; a test compares them.
- Each mode is a `Semantics` of `validate/calculations/`: how it reads the facts of a
  concept, adds contributions and compares a total. Another mode, such as the
  truncation mode of Calculation 1.1, is a new one beside them.
- `calc11e:nonDecimalItemNode` needs to know whether a concept's type derives from a
  decimal type, which takes the standard taxonomies; it waits for taxonomy packages.
