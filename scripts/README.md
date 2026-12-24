# Reference data scripts

Tooling that builds the local reference fixtures used to verify ixtick. Python is
needed only here; the library never depends on it.

## Setup

Install [uv](https://docs.astral.sh/uv/), then:

```bash
uv sync --project scripts
```

This creates `scripts/.venv` with Python 3.12 and a pinned
[Arelle](https://arelle.org) release.

SEC-specific transformations (`ixt-sec:`) come from Arelle's
[EDGAR plugin](https://github.com/Arelle/EDGAR) (CC0-1.0), which is not on PyPI.
Check it out at the pinned commit:

```bash
git clone --depth 1 --branch 26.4 https://github.com/Arelle/EDGAR scripts/.vendor/EDGAR
```

`extract_reference.py` refuses to run unless the plugin is at commit
`7a95251ef0e9e420be22736e54b44afad4f2bd27`. Arelle's configuration and cache are kept
in `scripts/.arelle/`, not in your home directory.

The plugin also ships the SEC's transformation test cases. When it is checked out,
`cargo test` runs them against ixtick's `ixt-sec` transformations.

## SEC User-Agent

The SEC fair access policy requires every automated request to identify a name and
a contact email, and limits clients to 10 requests per second. The scripts read the
User-Agent from an environment variable and throttle themselves to 5 requests per
second:

```bash
export SEC_USER_AGENT="Your Name you@example.com"
```

Use your own contact details. Never commit them.

## Steps

Run from the repository root:

```bash
uv run --project scripts scripts/fetch_edgar.py          # 10-K filings into fixtures/edgar/
uv run --project scripts scripts/fetch_packages.py       # taxonomy packages into fixtures/packages/
uv run --project scripts scripts/extract_reference.py    # reference facts into fixtures/expected/
uv run --project scripts scripts/compare_references.py   # Arelle vs SEC agreement report
uv run --project scripts scripts/fetch_conformance.py    # conformance suite into fixtures/conformance/
uv run --project scripts scripts/fetch_esef.py           # ESEF reports and taxonomies into fixtures/esef/
uv run --project scripts scripts/extract_esef.py         # ESEF reference into fixtures/expected/arelle-esef/
```

The benchmark measures a wider sample of filings, listed in `benchmark_filings.json`,
in `fixtures/benchmark/`:

```bash
uv run --project scripts scripts/fetch_edgar.py --config scripts/benchmark_filings.json --out fixtures/benchmark
uv run --project scripts scripts/benchmark.py --warm-cache   # Arelle's taxonomy cache, needs the network
uv run --project scripts scripts/benchmark.py --write-docs   # ixtick vs Arelle timings
```

`benchmark.py` needs GNU time at `/usr/bin/time`. It runs offline from the taxonomy cache
that `--warm-cache` fills. With `--write-docs` it rewrites the results in
[`docs/benchmarks.md`](../docs/benchmarks.md) and the README, and the charts in
`docs/img/`.

`filings.json` lists the companies. `fetch_edgar.py` downloads the latest Inline XBRL
10-K of each one, with its extension schema, linkbases and the XML instance the SEC
extracts from it, and records the source URLs and sha256 checksums in
`fixtures/edgar/manifest.json`.

`fetch_packages.py` downloads the standard taxonomies the filings in every folder of
`fixtures/edgar/` import: the US GAAP and SRT taxonomy packages FASB publishes,
named after the version of their schemas (`us-gaap-2026.zip`,
`us-gaap-2019-01-31.zip`), and the yearly archive of the SEC taxonomies, whose
folders mirror their URLs. For the years the SEC publishes no archive, such as 2019
and 2020, it downloads the SEC schemas the filings import, and the documents they
refer to on `xbrl.sec.gov`, one by one into an archive laid out the same way. It
records them in `fixtures/packages/manifest.json` with the filings that import each
one, and skips the packages already downloaded. Like `fetch_edgar.py`, it reads the
User-Agent from `SEC_USER_AGENT` and makes at most 5 requests per second.

`fetch_esef.py` downloads the ESEF reports listed in `esef_reports.json` from
[filings.xbrl.org](https://filings.xbrl.org), checked against the sha256 checksums of
its yearly index, and the taxonomies they import: the ESEF taxonomy package ESMA
publishes, at a pinned checksum, and the documents referred to on `xbrl.ifrs.org` and
`xbrl.org`, one by one into two archives whose folders mirror their URLs. It makes at
most one request every two seconds, the crawl delay of filings.xbrl.org, and needs no
SEC User-Agent. The site asks those who use it routinely to identify themselves: set
`ESEF_USER_AGENT` to do so. filings.xbrl.org sometimes drops connections; the script
retries, and running it again keeps what was already downloaded.

## Reference format

`extract_reference.py` reads every filing twice with Arelle: from the Inline XBRL
document (`fixtures/expected/arelle/`) and from the SEC-extracted instance
(`fixtures/expected/sec/`). Both produce the same normalized JSON, one object per fact:

```json
{
  "concept": "us-gaap:RevenueFromContractWithCustomerExcludingAssessedTax",
  "context_ref": "c-18",
  "entity": {"scheme": "http://www.sec.gov/CIK", "id": "0000320193"},
  "period": {"startDate": "2023-10-01", "endDate": "2024-09-28"},
  "dimensions": {},
  "unit": "iso4217:USD",
  "decimals": "-6",
  "precision": null,
  "is_numeric": true,
  "is_nil": false,
  "format": "ixt:num-dot-decimal",
  "value": "391035000000",
  "footnotes": []
}
```

`footnotes` lists the footnotes attached to the fact, sorted by text: each with its
role, language and visible text, markup removed and whitespace collapsed, so both
sources write them alike.

The taxonomy of each filing goes to `fixtures/expected/arelle-taxonomy/`: the concepts
its own schemas declare, and the arcs between concepts and the labels its own
linkbases hold, each a sorted list of lines. Arelle also reads the standard
taxonomies the filing imports; their concepts and linkbases are left out, as ixtick
does not download them.

The calculation findings of each filing go to `fixtures/expected/arelle-calculations/`
(Arelle's Calculation 1.1 round-to-nearest mode) and
`fixtures/expected/arelle-calculations-xbrl21/` (its XBRL 2.1 mode), one `[code,
concept, link role, context, unit]` row each, sorted.

The labels of each filing go to `fixtures/expected/arelle-labels/`: the standard and
terse label in `en-US` Arelle gives every concept, dimension and member the facts use,
one `[concept, standard, terse]` row each, with null where it finds none.

The types of each filing's concepts go to `fixtures/expected/arelle-concepts/`: for
every concept the facts use or a calculation arc joins, one `[concept, type, xbrli
base, xsd base, numeric, decimal, monetary, shares]` row, as Arelle derives them.

The dimensional validity of each filing's facts goes to
`fixtures/expected/arelle-dimensions/`: for every concept and context the facts use,
one `[concept, context, role, valid]` row for each extended link role where the
concept has hypercubes, with whether the context meets them.

`extract_esef.py` validates every ESEF report with Arelle's ESEF plugin and the rules of
2025 (`esef-2025`), and writes `fixtures/expected/arelle-esef/`: the facts of the default
target document in the format above, and every warning and error as a `code`, `severity`
and `message`. They include Calculation 1.1 in round-to-nearest mode, and the formulas
of the taxonomy (`message:*`), which ixtick does not run. The script fails if Arelle did not load the plugin, because Arelle itself goes
on without its rules and the report would look valid. It needs the network: Arelle reads
the IFRS and XBRL International schemas from their URLs and keeps them in
`scripts/.arelle/`.

Numeric values are exact decimal strings with no exponent and no trailing fractional
zeros. QName prefixes for the XBRL instance and ISO 4217 namespaces are canonical, so
output does not depend on each document's namespace declarations.

`compare_references.py` fails unless every fact of the SEC reference has an identical
counterpart in the Arelle reference.
