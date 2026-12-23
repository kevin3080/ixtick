# Benchmarks

How long ixtick takes to extract every fact of a real 10-K, compared with
[Arelle](https://arelle.org), the open source reference processor for XBRL. Only fact
extraction is compared. Validation is not, until both tools check the same rules.

## Sample

The filings are the latest Inline XBRL 10-K of each company in
[`scripts/benchmark_filings.json`](../scripts/benchmark_filings.json), chosen to cover
small, medium and the largest documents and different kinds of filers: small caps,
large companies with fiscal years ending in different months, and the largest banks.
The table under *Results* lists each filing with its accession number, document size and
fact count. The filings are downloaded locally and never committed.

Both tools find the same facts. The integration tests check that the facts of the
filings in `fixtures/edgar/` match Arelle's output one by one. For every filing measured
here, the benchmark also compares the number of facts each tool finds, and the table
shows both counts when they differ.

## What is measured

Two comparisons are made, because start-up alone could explain a difference in
end-to-end times:

- **End to end.** Each tool runs as its own process and does the same job: read one
  Inline XBRL document and write every fact as JSON. The clock covers the whole
  process, start-up included, because that is what a user waits for.
- **In process.** Neither tool's start-up is counted:
  - **ixtick read** is `ixtick-core` reading the document into its typed model, measured
    with [criterion](https://crates.io/crates/criterion)
    (`crates/ixtick-core/benches/read_inline.rs`).
  - **Arelle load** is Arelle loading the document into its model inside a Python process
    that has already imported Arelle and loaded the same document once.

```mermaid
flowchart LR
    doc[/"10-K Inline XBRL document (.htm)"/]

    subgraph ixtick ["ixtick extract --regulator sec --format json"]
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

Neither in-process number includes writing JSON.

## Results

<!-- results:begin -->

Measured on 2026-12-23 with ixtick 0.0.1 and Arelle 2.49.0, on Intel(R) Core(TM) i5-8265U CPU @ 1.60GHz, 8 logical cores, Linux 7.2.9-201.fc44.x86_64, rustc 1.100.0 (0ef1bc386 2026-11-09) and Python 3.12.13.

Medians of 10 runs per tool after one warm-up run, except ixtick read, which is criterion's median of its own samples. End-to-end runs alternate between both tools.

Across 14 real 10-K filings, from 0.8 MiB to 15.4 MiB, ixtick extracts every fact 21 to 64 times faster than Arelle end to end (median 39x), and 22 to 81 times faster in process, with start-up excluded for both tools (median 40x). It uses 6 to 15 times less memory. This compares fact extraction only; validation is not compared yet.

![How many times faster ixtick extracts the facts than Arelle](https://raw.githubusercontent.com/kevin3080/ixtick/main/docs/img/benchmark-speedup.svg)

![Peak memory extracting every fact](https://raw.githubusercontent.com/kevin3080/ixtick/main/docs/img/benchmark-memory.svg)

### Sample

| Filing | Profile | Accession | Document | Size | Facts |
| --- | --- | --- | --- | ---: | ---: |
| ESP | small cap, electronics | `0001174947-26-000891` | `esp-20260630.htm` | 0.8 MiB | 770 |
| KEQU | small cap, laboratory furniture | `0000055529-26-000020` | `kequ-20260430.htm` | 1.4 MiB | 1,057 |
| AAPL | large, standard filer | `0000320193-26-000026` | `aapl-20260926.htm` | 1.6 MiB | 1,242 |
| RIVN | net loss in every period | `0001874178-26-000008` | `rivn-20251231.htm` | 2.1 MiB | 1,243 |
| WMT | large, fiscal year ending in January | `0000104169-26-000055` | `wmt-20260131.htm` | 2.2 MiB | 1,395 |
| TSLA | large, manufacturing | `0001628280-26-003952` | `tsla-20251231.htm` | 2.3 MiB | 1,733 |
| GE | large, industrial conglomerate | `0000040545-26-000008` | `ge-20251231.htm` | 3.1 MiB | 3,112 |
| EBF | small cap, fiscal year ending in February | `0001193125-26-213764` | `ebf-20260228.htm` | 3.5 MiB | 1,226 |
| KO | large, consumer goods | `0001628280-26-010047` | `ko-20251231.htm` | 3.6 MiB | 2,804 |
| MSFT | large, fiscal year ending in June | `0001193125-26-323660` | `msft-20260630.htm` | 8.2 MiB | 1,869 |
| GS | large bank | `0000886982-26-000091` | `gs-20251231.htm` | 9.2 MiB | 6,003 |
| BAC | large bank | `0000070858-26-000157` | `bac-20251231.htm` | 12.2 MiB | 8,262 |
| JPM | large bank | `0001628280-26-008131` | `jpm-20251231.htm` | 12.3 MiB | 8,442 |
| C | large bank, largest filing of the sample | `0000831001-26-000011` | `c-20251231.htm` | 15.4 MiB | 10,071 |

### Time

Lower is better. *Read* and *load* are measured in process; *extract* is the whole command, start-up and JSON output included.

| Filing | ixtick read | per MiB | Arelle load | Faster | ixtick extract | Arelle extract | Faster |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ESP | 16 ms | 20 ms | 1.27 s | **82x** | 38 ms | 2.48 s | **65x** |
| KEQU | 23 ms | 17 ms | 1.64 s | **72x** | 45 ms | 2.74 s | **61x** |
| AAPL | 25 ms | 16 ms | 1.88 s | **74x** | 47 ms | 2.74 s | **59x** |
| RIVN | 41 ms | 19 ms | 2.17 s | **53x** | 58 ms | 2.92 s | **50x** |
| WMT | 41 ms | 18 ms | 1.66 s | **41x** | 54 ms | 3.03 s | **56x** |
| TSLA | 36 ms | 16 ms | 2.34 s | **65x** | 64 ms | 3.31 s | **52x** |
| GE | 61 ms | 20 ms | 2.69 s | **44x** | 120 ms | 4.30 s | **36x** |
| EBF | 63 ms | 18 ms | 2.34 s | **37x** | 81 ms | 3.46 s | **43x** |
| KO | 64 ms | 18 ms | 2.51 s | **39x** | 142 ms | 4.24 s | **30x** |
| MSFT | 158 ms | 19 ms | 3.54 s | **22x** | 164 ms | 4.92 s | **30x** |
| GS | 151 ms | 16 ms | 5.39 s | **36x** | 267 ms | 7.88 s | **30x** |
| BAC | 308 ms | 25 ms | 7.31 s | **24x** | 439 ms | 9.42 s | **21x** |
| JPM | 312 ms | 25 ms | 7.21 s | **23x** | 348 ms | 9.94 s | **29x** |
| C | 263 ms | 17 ms | 8.58 s | **33x** | 461 ms | 10.05 s | **22x** |

ixtick reads 16 to 25 ms per MiB of document. Its read time grows with the document's size with a log-log slope of 1.06, where 1 is linear: the differences between filings come from what each document holds, such as its number of facts, not from its size.

### Memory

Peak resident memory of the whole command, extracting every fact. Lower is better.

| Filing | ixtick | Arelle |
| --- | ---: | ---: |
| ESP | 11 MiB | 172 MiB |
| KEQU | 13 MiB | 187 MiB |
| AAPL | 14 MiB | 187 MiB |
| RIVN | 14 MiB | 199 MiB |
| WMT | 15 MiB | 199 MiB |
| TSLA | 17 MiB | 208 MiB |
| GE | 22 MiB | 239 MiB |
| EBF | 19 MiB | 208 MiB |
| KO | 23 MiB | 236 MiB |
| MSFT | 37 MiB | 274 MiB |
| GS | 43 MiB | 359 MiB |
| BAC | 58 MiB | 439 MiB |
| JPM | 57 MiB | 430 MiB |
| C | 68 MiB | 470 MiB |

<!-- results:end -->

## Fairness

- **Arelle does work ixtick's extraction does not.** To build its fact model, Arelle
  discovers the report's taxonomy (DTS): the US GAAP, SEC and company schemas and
  linkbases. It cannot skip that step: with `--skipDTS` it returns no facts. `ixtick
  extract` reads the facts without the taxonomy. ixtick loads taxonomies to validate,
  and a validation benchmark will compare both tools doing that, once both check the
  same rules.
- **No network.** Arelle reads the taxonomy from its local cache in offline mode, so
  download time is not counted.
- **Warm file cache.** Every tool and filing is run once before measuring, so the
  operating system has the files in memory for both.
- **Alternating runs.** The end-to-end runs of both tools alternate, so if the CPU slows
  down when it heats up, both are affected alike. The in-process runs cannot alternate:
  criterion times ixtick, and one Python process times Arelle. Times are medians.
- **Memory.** It is the peak resident set size of the whole command, reported by GNU
  time, for both tools.
- **Start-up counts end to end.** Arelle pays about half a second to start Python and
  import its modules; ixtick starts in a few milliseconds. The in-process comparison
  leaves start-up out for both.
- **One machine.** Absolute times depend on the hardware; the ratio between both tools
  is the meaningful number.

## Reproduce

With `SEC_USER_AGENT` set as described in [`scripts/README.md`](../scripts/README.md),
download the filings and fill Arelle's taxonomy cache for them, then run the benchmark
from the repository root:

```bash
uv run --project scripts scripts/fetch_edgar.py --config scripts/benchmark_filings.json --out fixtures/benchmark
uv run --project scripts scripts/benchmark.py --warm-cache
uv run --project scripts scripts/benchmark.py --write-docs
```

The last command needs no network. It builds the release binary and runs the criterion
bench on these filings. It times both tools, records each filing's document size and
fact count in `fixtures/benchmark/manifest.json`, and rewrites the results section of
this page, the summary in the README and the charts in `docs/img/`.
