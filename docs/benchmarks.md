# Benchmarks

How long ixtick takes to extract every fact of a real 10-K, compared with
[Arelle](https://arelle.org), the open source reference processor for XBRL. Both tools
produce the same facts: the integration tests check that the 12,153 facts of these four
filings match Arelle's output exactly.

## What is measured

Each tool runs as its own process and does the same job: read one Inline XBRL document
and write every fact as JSON. The clock covers the whole process, start-up included,
because that is what a user waits for.

```mermaid
flowchart LR
    doc[/"10-K Inline XBRL document (.htm)"/]

    subgraph ixtick ["ixtick extract --format json"]
        direction LR
        i1["Parse XHTML<br/>and ix:header"] --> i2["Resolve contexts<br/>and units"] --> i3["Apply ixt and<br/>ixt-sec formats"] --> i4["Write JSON"]
    end

    subgraph arelle ["Arelle (Python)"]
        direction LR
        a0["Start Python<br/>and load Arelle"] --> a1["Parse document"] --> a2["Discover the DTS:<br/>load taxonomy schemas<br/>and linkbases"] --> a3["Build the fact model<br/>with ixt and ixt-sec"] --> a4["Write JSON"]
    end

    doc --> i1
    doc --> a0
    i4 --> out[/"Facts as JSON"/]
    a4 --> out
```

Two numbers are reported for ixtick:

- **ixtick read**: `ixtick-core` reading the document into its typed model, measured
  in-process with [criterion](https://crates.io/crates/criterion)
  (`crates/ixtick-core/benches/read_inline.rs`).
- **ixtick extract**: the `ixtick` command line, end to end, including writing the
  JSON. This is the number compared with Arelle.

## Results

<!-- results:begin -->

Measured on 2026-12-20 with Intel(R) Core(TM) i5-8265U CPU @ 1.60GHz, 8 logical cores, Linux 7.2.9-201.fc44.x86_64, rustc 1.100.0 (0ef1bc386 2026-11-09), Python 3.12.13 and Arelle 2.49.0. Median of 10 alternating runs per tool after one warm-up run.

| Filing | Document | Size | Facts | ixtick read | ixtick extract | Arelle | Faster | ixtick memory | Arelle memory |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| AAPL | `aapl-20260926.htm` | 1.6 MiB | 1,242 | 20 ms | 43 ms | 2.64 s | **61x** | 12 MiB | 186 MiB |
| JPM | `jpm-20251231.htm` | 12.3 MiB | 8,442 | 263 ms | 288 ms | 9.23 s | **32x** | 53 MiB | 428 MiB |
| EBF | `ebf-20260228.htm` | 3.5 MiB | 1,226 | 38 ms | 66 ms | 3.09 s | **47x** | 18 MiB | 207 MiB |
| RIVN | `rivn-20251231.htm` | 2.1 MiB | 1,243 | 24 ms | 58 ms | 3.70 s | **63x** | 13 MiB | 197 MiB |

### Time

In each pair, the left bar is Arelle and the right bar is ixtick. Lower is better.

```mermaid
xychart-beta
    title "Seconds to extract every fact: Arelle (left) vs ixtick (right)"
    x-axis ["AAPL", "JPM", "EBF", "RIVN"]
    y-axis "seconds" 0 --> 10.16
    bar [2.64, 9.23, 3.09, 3.70]
    bar [0.04, 0.29, 0.07, 0.06]
```

### Memory

In each pair, the left bar is Arelle and the right bar is ixtick. Lower is better.

```mermaid
xychart-beta
    title "Peak memory in MiB: Arelle (left) vs ixtick (right)"
    x-axis ["AAPL", "JPM", "EBF", "RIVN"]
    y-axis "MiB" 0 --> 470.66
    bar [186.06, 427.87, 206.89, 197.25]
    bar [12.26, 52.62, 17.57, 12.77]
```

### Speedup

```mermaid
xychart-beta
    title "How many times faster ixtick is than Arelle"
    x-axis ["AAPL", "JPM", "EBF", "RIVN"]
    y-axis "times faster" 0 --> 69.78
    bar [61.20, 32.09, 46.79, 63.43]
```

<!-- results:end -->

## Fairness

- **Arelle does work ixtick does not do yet.** To build its fact model, Arelle discovers
  the report's taxonomy (DTS): the US GAAP, SEC and company schemas and linkbases. It
  cannot skip that step: with `--skipDTS` it returns no facts. ixtick reads the facts
  without the taxonomy. Taxonomy loading will come to ixtick together with validation,
  and these benchmarks will then compare both tools doing it.
- **No network.** Arelle reads the taxonomy from its local cache in offline mode, so
  download time is not counted.
- **Warm file cache.** Every tool and filing is run once before measuring, so the
  operating system has the files in memory for both.
- **Alternating runs.** The runs of both tools alternate, so if the CPU slows down
  when it heats up, both are affected alike. Times are medians; memory is the peak
  resident set size reported by GNU time.
- **Start-up counts.** Arelle pays about half a second to start Python and import its
  modules; ixtick starts in a few milliseconds. On the largest filing that difference
  is a small part of the total.
- **One machine.** Absolute times depend on the hardware; the ratio between both tools
  is the meaningful number.

## Reproduce

Download the filings and fill Arelle's taxonomy cache as described in
[`scripts/README.md`](../scripts/README.md), then run from the repository root:

```bash
cargo bench --package ixtick-core --bench read_inline
uv run --project scripts scripts/benchmark.py --write-docs
```

The first command measures the library alone; the second builds the release binary,
times both tools and rewrites the results section of this page.
