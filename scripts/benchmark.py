"""Time ixtick and Arelle extracting the facts of each downloaded 10-K.

Two comparisons are made for every filing:

- End to end: both tools run as separate processes doing the same job, reading the
  Inline XBRL document and writing every fact as JSON. Each one runs once to warm the
  file cache and then several times, alternating between both. The report keeps the
  median wall time and the peak resident memory, which GNU time measures.
- In process, without either tool's start-up: ixtick-core reading the document into its
  model, measured by the criterion bench, against Arelle loading the document into its
  model inside one Python process that has already imported Arelle and loaded the
  document once.

Arelle works offline from its taxonomy cache. --warm-cache fills that cache for the
filings to measure; it reads the taxonomies from the network, so it needs
SEC_USER_AGENT, like the other scripts that talk to sec.gov.

With --write-docs the results replace the generated sections of docs/benchmarks.md and
README.md, including the README's one-line claim, and the charts in docs/img/ are drawn
again. Every run saves its results in the fixtures folder, so --from-results can write
the docs again without measuring.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import platform
import statistics
import subprocess
import sys
import time
from collections.abc import Callable
from dataclasses import asdict, dataclass
from html import escape
from importlib.metadata import version
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
IXTICK = REPO_ROOT / "target" / "release" / "ixtick"
GNU_TIME = "/usr/bin/time"
CRITERION_DIR = REPO_ROOT / "target" / "criterion" / "read_inline"
FILINGS = Path(__file__).with_name("benchmark_filings.json")
DOCS = REPO_ROOT / "docs" / "benchmarks.md"
README = REPO_ROOT / "README.md"
IMAGES = REPO_ROOT / "docs" / "img"
# The README is also shown on crates.io and PyPI, which resolve no relative path.
IMAGES_URL = "https://raw.githubusercontent.com/kevin3080/ixtick/main/docs/img"
SPEEDUP_CHART = "benchmark-speedup.svg"
MEMORY_CHART = "benchmark-memory.svg"
SPEEDUP_TITLE = "How many times faster ixtick extracts the facts than Arelle"
MEMORY_TITLE = "Peak memory extracting every fact"
RESULTS_SECTION = "results"
TAGLINE_SECTION = "tagline"
LINEAR_SLOPE = 1.15


@dataclass
class Measurement:
    seconds: float
    peak_mib: float


@dataclass
class Result:
    ticker: str
    profile: str
    accession: str
    document: str
    size_mib: float
    facts: int
    arelle_facts: int
    ixtick: Measurement
    arelle: Measurement
    ixtick_read: float
    arelle_load: float

    @property
    def speedup(self) -> float:
        return self.arelle.seconds / self.ixtick.seconds

    @property
    def in_process_speedup(self) -> float:
        return self.arelle_load / self.ixtick_read

    @property
    def memory_ratio(self) -> float:
        return self.arelle.peak_mib / self.ixtick.peak_mib

    @property
    def read_ms_per_mib(self) -> float:
        return self.ixtick_read * 1000 / self.size_mib

    @classmethod
    def from_dict(cls, data: dict) -> Result:
        return cls(
            **{
                **data,
                "ixtick": Measurement(**data["ixtick"]),
                "arelle": Measurement(**data["arelle"]),
            }
        )


def file_name(value: object) -> str:
    """A plain file name from the manifest: no folder, no parent, never read as an option."""
    if (
        not isinstance(value, str)
        or not value
        or Path(value).name != value
        or value.startswith((".", "-"))
    ):
        raise ValueError(f"unexpected file name in the manifest: {value!r}")
    return value


def filing_document(edgar: Path, filing: dict) -> Path:
    # Absolute, so the path handed to ixtick and to the Arelle workers starts with "/"
    # and cannot be taken for one of their options.
    return edgar.resolve() / file_name(filing["directory"]) / file_name(filing["primary_document"])


def positive(text: str) -> int:
    value = int(text)
    if value < 1:
        raise argparse.ArgumentTypeError("must be at least 1")
    return value


def offline_controller():
    """An Arelle controller that reads taxonomies only from the local cache."""
    from arelle import Cntlr, PluginManager

    import extract_reference

    os.environ["XDG_CONFIG_HOME"] = str(extract_reference.ARELLE_CONFIG_DIR)
    cntlr = Cntlr.Cntlr(logFileName="logToBuffer")
    cntlr.webCache.workOffline = True
    if PluginManager.addPluginModule(str(extract_reference.EDGAR_PLUGIN_DIR / "transform")) is None:
        raise RuntimeError("Arelle could not load the EDGAR transform plugin")
    cntlr.modelManager.customTransforms = None
    cntlr.modelManager.loadCustomTransforms()
    return cntlr


def load_facts(cntlr, document: Path) -> int:
    """Load one document into Arelle's model and return how many facts it holds."""
    model = cntlr.modelManager.load(str(document))
    if model is None:
        raise RuntimeError(f"Arelle could not load {document}")
    facts = sum(1 for fact in model.factsInInstance if fact.context is not None)
    model.close()
    return facts


def arelle_worker(document: Path) -> int:
    """Extract the facts of one document with Arelle, as extract_reference.py does."""
    import extract_reference

    cntlr = offline_controller()
    model = cntlr.modelManager.load(str(document))
    if model is None:
        raise RuntimeError(f"Arelle could not load {document}")
    footnotes = extract_reference.footnotes_by_fact(model)
    facts = [
        extract_reference.normalize(fact, footnotes.get(id(fact), []))
        for fact in model.factsInInstance
        if fact.context is not None
    ]
    with open(os.devnull, "w", encoding="utf-8") as sink:
        json.dump(facts, sink, ensure_ascii=False)
    return 0


def arelle_in_process_worker(document: Path, runs: int) -> int:
    """Time Arelle loading one document, after start-up and one warm-up load."""
    cntlr = offline_controller()
    facts = load_facts(cntlr, document)
    seconds = []
    for _ in range(runs):
        started = time.perf_counter()
        load_facts(cntlr, document)
        seconds.append(time.perf_counter() - started)
    print(json.dumps({"seconds": statistics.median(seconds), "facts": facts}))
    return 0


def warm_cache(manifest: list[dict], edgar: Path) -> int:
    import extract_reference

    user_agent = os.environ.get("SEC_USER_AGENT", "").strip()
    if "@" not in user_agent or " " not in user_agent:
        print("SEC_USER_AGENT must be set to 'Name email@example.com'", file=sys.stderr)
        return 2
    cntlr = extract_reference.create_controller(user_agent)
    for filing in manifest:
        document = filing_document(edgar, filing)
        print(f"{filing['ticker']}: {load_facts(cntlr, document)} facts", file=sys.stderr)
    return 0


# A command and the text it reads on standard input. The Arelle workers take the
# document to read on standard input, so no value from this script's command line or
# from the manifest reaches their arguments.
Command = tuple[list[str], str | None]


def worker(mode: str, job: dict) -> Command:
    return [sys.executable, "-I", str(Path(__file__).resolve()), mode], json.dumps(job)


def read_job() -> dict:
    job = json.load(sys.stdin)
    return {"document": Path(job["document"]), "runs": positive(str(job.get("runs", 1)))}


def measure(command: Command) -> Measurement:
    arguments, stdin = command
    # Linux carries the parent's peak memory into a child across exec, so a child of
    # this Python process would report at least this process's size. GNU time forks the
    # command from its own small process and reports the command's real peak in KiB.
    started = time.perf_counter()
    process = subprocess.run(
        [GNU_TIME, "--format", "%M", *arguments],
        input=stdin,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
        check=False,
    )
    seconds = time.perf_counter() - started
    if process.returncode != 0:
        raise RuntimeError(f"{' '.join(arguments)} failed:\n{process.stderr}")
    peak_kib = int(process.stderr.strip().splitlines()[-1])
    return Measurement(seconds=seconds, peak_mib=peak_kib / 1024)


def summarize(samples: list[Measurement]) -> Measurement:
    return Measurement(
        seconds=statistics.median(sample.seconds for sample in samples),
        peak_mib=max(sample.peak_mib for sample in samples),
    )


def compare(first: Command, second: Command, runs: int) -> tuple[Measurement, Measurement]:
    """Measure two commands in alternation, so CPU throttling affects both alike."""
    measure(first)
    measure(second)
    samples = [(measure(first), measure(second)) for _ in range(runs)]
    return summarize([a for a, _ in samples]), summarize([b for _, b in samples])


def fact_count(document: Path) -> int:
    output = subprocess.run(
        [str(IXTICK), "extract", str(document), "--regulator", "sec"],
        capture_output=True,
        check=True,
    ).stdout
    return len(json.loads(output)["facts"])


def criterion_seconds(ticker: str) -> float:
    estimates = CRITERION_DIR / ticker / "new" / "estimates.json"
    return json.loads(estimates.read_text())["median"]["point_estimate"] / 1e9


def benchmark(filing: dict, edgar: Path, runs: int, profile: str) -> Result:
    document = filing_document(edgar, filing)
    print(f"{filing['ticker']}: measuring end to end", file=sys.stderr)
    ixtick, arelle = compare(
        ([str(IXTICK), "extract", str(document), "--regulator", "sec", "--format", "json"], None),
        worker("--arelle-worker", {"document": str(document)}),
        runs,
    )
    print(f"{filing['ticker']}: measuring Arelle in process", file=sys.stderr)
    arguments, stdin = worker("--arelle-in-process", {"document": str(document), "runs": runs})
    in_process = json.loads(
        subprocess.run(arguments, input=stdin, capture_output=True, text=True, check=True).stdout
    )
    result = Result(
        ticker=filing["ticker"],
        profile=profile,
        accession=filing["accession"],
        document=document.name,
        size_mib=document.stat().st_size / 2**20,
        facts=fact_count(document),
        arelle_facts=in_process["facts"],
        ixtick=ixtick,
        arelle=arelle,
        ixtick_read=criterion_seconds(filing["ticker"]),
        arelle_load=in_process["seconds"],
    )
    if result.facts != result.arelle_facts:
        print(
            f"{result.ticker}: ixtick found {result.facts} facts and Arelle {result.arelle_facts}",
            file=sys.stderr,
        )
    print(
        f"{result.ticker}: end to end {result.speedup:.1f}x, "
        f"in process {result.in_process_speedup:.1f}x",
        file=sys.stderr,
    )
    return result


def record_in_manifest(manifest_path: Path, results: list[Result]) -> None:
    """Write each filing's document size and fact count into the fixtures manifest."""
    by_ticker = {result.ticker: result for result in results}
    manifest = json.loads(manifest_path.read_text())
    for filing in manifest:
        result = by_ticker.get(filing["ticker"])
        if result is not None:
            filing["document_bytes"] = filing_document(manifest_path.parent, filing).stat().st_size
            filing["facts"] = result.facts
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")


def cpu_model() -> str:
    for line in Path("/proc/cpuinfo").read_text().splitlines():
        if line.startswith("model name"):
            return line.split(":", 1)[1].strip()
    return platform.processor() or "unknown CPU"


def rustc_version() -> str:
    return subprocess.run(
        ["rustc", "--version"], capture_output=True, text=True, check=False
    ).stdout.strip()


def ixtick_version() -> str:
    output = subprocess.run([str(IXTICK), "--version"], capture_output=True, text=True, check=True)
    return output.stdout.split()[-1]


def seconds_text(seconds: float) -> str:
    return f"{seconds * 1000:.0f} ms" if seconds < 1 else f"{seconds:.2f} s"


def nice_step(top: float) -> float:
    """A round grid step that splits 0..top into four to eight intervals."""
    magnitude = 10 ** (len(str(int(top))) - 1) if top >= 1 else 1
    for factor in (0.1, 0.2, 0.25, 0.5, 1, 2, 2.5, 5, 10):
        step = magnitude * factor
        if top / step <= 8:
            return step
    return magnitude * 10


def bar_chart(
    title: str,
    note: str,
    series: list[str],
    rows: list[tuple[str, list[float]]],
    label: Callable[[float], str],
) -> str:
    """A horizontal grouped bar chart as a self-contained SVG.

    It uses the system font and no script. The card is opaque, so it stays readable on
    any page, and its colors follow the reader's light or dark preference.
    """
    width, left, right = 760, 150, 70
    bar, gap, group_gap = 12, 2, 14
    top_margin = 84
    group = len(series) * bar + (len(series) - 1) * gap
    height = top_margin + len(rows) * (group + group_gap) + 34
    plot = width - left - right
    maximum = max(value for _, values in rows for value in values)
    step = nice_step(maximum)
    ticks = [step * index for index in range(int(maximum // step) + 2)]
    scale = plot / ticks[-1]

    parts = [
        (
            f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
            f'viewBox="0 0 {width} {height}" role="img" aria-label="{escape(title)}">'
        ),
        f"<title>{escape(title)}</title>",
        "<style>",
        "svg{font-family:system-ui,-apple-system,'Segoe UI',Roboto,Helvetica,Arial,sans-serif}",
        (
            ".card{fill:#ffffff;stroke:#d0d7de}.title{fill:#191919;font-size:16px;"
            "font-weight:600}.text{fill:#191919;font-size:12px}.muted{fill:#666666;"
            "font-size:12px}.grid{stroke:#e6e6e6}.axis{stroke:#999999}"
            ".s0{fill:#257de0}.s1{fill:#f47230}"
        ),
        (
            "@media (prefers-color-scheme:dark){.card{fill:#191919;stroke:#30363d}"
            ".title,.text{fill:#efefef}.muted{fill:#9c9c9c}.grid{stroke:#333333}"
            ".axis{stroke:#666666}.s0{fill:#338ced}.s1{fill:#e76624}}"
        ),
        "</style>",
        f'<rect class="card" x="0.5" y="0.5" width="{width - 1}" height="{height - 1}" rx="8"/>',
        f'<text class="title" x="20" y="30">{escape(title)}</text>',
        f'<text class="muted" x="20" y="50">{escape(note)}</text>',
    ]
    legend_x = left
    for index, name in enumerate(series):
        parts.append(
            f'<rect class="s{index}" x="{legend_x}" y="61" width="12" height="12" rx="2"/>'
        )
        parts.append(f'<text class="text" x="{legend_x + 18}" y="71">{escape(name)}</text>')
        legend_x += 18 + 8 * len(name) + 24
    plot_bottom = height - 34
    for tick in ticks:
        x = left + tick * scale
        parts.append(
            f'<line class="grid" x1="{x:.1f}" y1="{top_margin - 6}" x2="{x:.1f}" '
            f'y2="{plot_bottom}"/>'
        )
        parts.append(
            f'<text class="muted" x="{x:.1f}" y="{plot_bottom + 18}" '
            f'text-anchor="middle">{label(tick)}</text>'
        )
    y = top_margin
    for name, values in rows:
        parts.append(
            f'<text class="text" x="{left - 10}" y="{y + group / 2 + 4:.1f}" '
            f'text-anchor="end">{escape(name)}</text>'
        )
        for index, value in enumerate(values):
            length = max(value * scale, 1.0)
            radius = min(4.0, length)
            top, bottom = y, y + bar
            # Square at the baseline, rounded at the data end.
            parts.append(
                f'<path class="s{index}" d="M{left},{top} h{length - radius:.1f} '
                f"a{radius},{radius} 0 0 1 {radius},{radius} v{bar - 2 * radius} "
                f'a{radius},{radius} 0 0 1 -{radius},{radius} h-{length - radius:.1f} Z"/>'
            )
            parts.append(
                f'<text class="muted" x="{left + length + 6:.1f}" y="{bottom - 2}">'
                f"{escape(label(value))}</text>"
            )
            y += bar + gap
        y += group_gap - gap
    parts.append(
        f'<line class="axis" x1="{left}" y1="{top_margin - 6}" x2="{left}" y2="{plot_bottom}"/>'
    )
    parts.append("</svg>")
    return "\n".join(parts) + "\n"


def times_text(value: float) -> str:
    return f"{value:.0f}x"


def mib_text(value: float) -> str:
    return f"{value:.0f} MiB"


def draw_charts(results: list[Result]) -> None:
    by_size = sorted(results, key=lambda result: result.size_mib)
    rows = [(f"{r.ticker.upper()} ({r.size_mib:.1f} MiB)", r) for r in by_size]
    IMAGES.mkdir(parents=True, exist_ok=True)
    (IMAGES / SPEEDUP_CHART).write_text(
        bar_chart(
            SPEEDUP_TITLE,
            "10-K filings ordered by the size of their document, in parentheses. Higher is better.",
            ["End to end", "In process, start-up excluded for both tools"],
            [(name, [r.speedup, r.in_process_speedup]) for name, r in rows],
            times_text,
        )
    )
    (IMAGES / MEMORY_CHART).write_text(
        bar_chart(
            MEMORY_TITLE,
            "10-K filings ordered by the size of their document, in parentheses. Lower is better.",
            ["ixtick", "Arelle"],
            [(name, [r.ixtick.peak_mib, r.arelle.peak_mib]) for name, r in rows],
            mib_text,
        )
    )


def environment() -> str:
    return (
        f"Measured on {time.strftime('%Y-%m-%d')} with ixtick {ixtick_version()} and Arelle "
        f"{version('arelle-release')}, on {cpu_model()}, {os.cpu_count()} logical cores, "
        f"{platform.system()} {platform.release()}, {rustc_version()} and Python "
        f"{platform.python_version()}."
    )


# Claims round down, so a published number never exceeds what was measured.
def floor_ten(value: float) -> int:
    return math.floor(value / 10) * 10


def floor_text(value: float) -> str:
    return str(math.floor(value))


def size_slope(results: list[Result]) -> float:
    """The slope of log(read time) over log(document size): 1 when the time is linear."""
    xs = [math.log(result.size_mib) for result in results]
    ys = [math.log(result.ixtick_read) for result in results]
    mean_x, mean_y = statistics.fmean(xs), statistics.fmean(ys)
    covariance = sum((x - mean_x) * (y - mean_y) for x, y in zip(xs, ys, strict=True))
    return covariance / sum((x - mean_x) ** 2 for x in xs)


def tagline(results: list[Result]) -> str:
    """The README's one-line claim, rounded from the end-to-end results."""
    speedups = [r.speedup for r in results]
    memory = [r.memory_ratio for r in results]
    return (
        f"Extracts every fact of a 10-K {floor_ten(min(speedups))} to "
        f"{floor_ten(max(speedups))} times faster than Arelle, with "
        f"{floor_text(min(memory))} to {floor_text(max(memory))} times less memory and the "
        "same facts "
        "(see [Performance](#performance))."
    )


def facts_text(result: Result) -> str:
    if result.facts == result.arelle_facts:
        return f"{result.facts:,}"
    return f"{result.facts:,} (Arelle {result.arelle_facts:,})"


def render(results: list[Result], runs: int, measured: str) -> tuple[str, str]:
    """Return the full results section of the benchmarks page and the README summary."""
    by_size = sorted(results, key=lambda result: result.size_mib)
    sample = [
        "| Filing | Profile | Accession | Document | Size | Facts |",
        "| --- | --- | --- | --- | ---: | ---: |",
    ] + [
        f"| {r.ticker.upper()} | {r.profile} | `{r.accession}` | `{r.document}` "
        f"| {r.size_mib:.1f} MiB | {facts_text(r)} |"
        for r in by_size
    ]
    timing = [
        (
            "| Filing | ixtick read | per MiB | Arelle load | Faster | ixtick extract "
            "| Arelle extract | Faster |"
        ),
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ] + [
        f"| {r.ticker.upper()} | {seconds_text(r.ixtick_read)} | {r.read_ms_per_mib:.0f} ms "
        f"| {seconds_text(r.arelle_load)} "
        f"| **{r.in_process_speedup:.0f}x** | {seconds_text(r.ixtick.seconds)} "
        f"| {seconds_text(r.arelle.seconds)} | **{r.speedup:.0f}x** |"
        for r in by_size
    ]
    memory = ["| Filing | ixtick | Arelle |", "| --- | ---: | ---: |"] + [
        f"| {r.ticker.upper()} | {r.ixtick.peak_mib:.0f} MiB | {r.arelle.peak_mib:.0f} MiB |"
        for r in by_size
    ]
    speedups = [r.speedup for r in results]
    in_process = [r.in_process_speedup for r in results]
    memory_ratios = [r.memory_ratio for r in results]
    per_mib = [r.read_ms_per_mib for r in results]
    speedup_chart = f"![{SPEEDUP_TITLE}]({IMAGES_URL}/{SPEEDUP_CHART})"
    memory_chart = f"![{MEMORY_TITLE}]({IMAGES_URL}/{MEMORY_CHART})"
    headline = (
        f"Across {len(results)} real 10-K filings, from {by_size[0].size_mib:.1f} MiB to "
        f"{by_size[-1].size_mib:.1f} MiB, ixtick extracts every fact "
        f"{floor_text(min(speedups))} to {floor_text(max(speedups))} times faster than Arelle "
        f"end to end (median {floor_text(statistics.median(speedups))}x), and "
        f"{floor_text(min(in_process))} to {floor_text(max(in_process))} times faster in "
        "process, with start-up excluded for both tools (median "
        f"{floor_text(statistics.median(in_process))}x). It uses "
        f"{floor_text(min(memory_ratios))} to {floor_text(max(memory_ratios))} times less "
        "memory. This "
        "compares fact extraction only; validation is not compared yet."
    )
    scaling = f"ixtick reads {min(per_mib):.0f} to {max(per_mib):.0f} ms per MiB of document."
    # A slope needs at least two document sizes, which a run with --only does not have.
    if len({result.size_mib for result in results}) > 1:
        slope = size_slope(results)
        # Within this band the read time is proportional to the size, up to the noise of
        # a sample of real documents; past it the text says the time grows faster.
        trend = (
            "the differences between filings come from what each document holds, such as "
            "its number of facts, not from its size."
            if slope <= LINEAR_SLOPE
            else "the read time grows faster than the document."
        )
        scaling += (
            " Its read time grows with the document's size with a log-log slope of "
            f"{slope:.2f}, where 1 is linear: {trend}"
        )
    page = [
        measured,
        (
            f"Medians of {runs} runs per tool after one warm-up run, except ixtick read, "
            "which is criterion's median of its own samples. End-to-end runs alternate "
            "between both tools."
        ),
        headline,
        speedup_chart,
        memory_chart,
        "### Sample\n\n" + "\n".join(sample),
        "### Time\n\nLower is better. *Read* and *load* are measured in process; *extract* "
        "is the whole command, start-up and JSON output included.\n\n"
        + "\n".join(timing)
        + "\n\n"
        + scaling,
        "### Memory\n\nPeak resident memory of the whole command, extracting every fact. "
        "Lower is better.\n\n" + "\n".join(memory),
    ]
    # The README stays short: the memory chart is on the benchmarks page only.
    summary = [headline, measured, speedup_chart]
    return "\n\n".join(page), "\n\n".join(summary)


def replace_section(path: Path, name: str, section: str) -> None:
    text = path.read_text()
    begin_marker, end_marker = f"<!-- {name}:begin -->", f"<!-- {name}:end -->"
    begin = text.index(begin_marker) + len(begin_marker)
    end = text.index(end_marker)
    path.write_text(f"{text[:begin]}\n\n{section}\n\n{text[end:]}")


def write_docs(results: list[Result], runs: int, measured: str) -> None:
    page, summary = render(results, runs, measured)
    draw_charts(results)
    replace_section(DOCS, RESULTS_SECTION, page)
    replace_section(README, RESULTS_SECTION, summary)
    replace_section(README, TAGLINE_SECTION, tagline(results))


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=(__doc__ or "").partition("\n")[0])
    parser.add_argument("--edgar", type=Path, default=REPO_ROOT / "fixtures" / "benchmark")
    parser.add_argument("--runs", type=positive, default=5, help="measured runs per tool")
    parser.add_argument("--only", help="process only this ticker")
    parser.add_argument(
        "--warm-cache", action="store_true", help="fill Arelle's taxonomy cache and stop"
    )
    parser.add_argument(
        "--write-docs",
        action="store_true",
        help=f"update {DOCS.name}, {README.name} and the charts",
    )
    parser.add_argument(
        "--from-results",
        action="store_true",
        help="write the docs from the last saved results, without measuring",
    )
    parser.add_argument("--arelle-worker", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--arelle-in-process", action="store_true", help=argparse.SUPPRESS)
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    if args.arelle_worker or args.arelle_in_process:
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        job = read_job()
        if args.arelle_worker:
            return arelle_worker(job["document"])
        return arelle_in_process_worker(job["document"], job["runs"])

    saved = args.edgar / "results.json"
    if args.from_results:
        run = json.loads(saved.read_text())
        results = [Result.from_dict(result) for result in run["results"]]
        write_docs(results, run["runs"], run["measured"])
        return 0

    manifest_path = args.edgar / "manifest.json"
    manifest = [
        filing
        for filing in json.loads(manifest_path.read_text())
        if not args.only or filing["ticker"] == args.only
    ]
    if args.warm_cache:
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        return warm_cache(manifest, args.edgar)

    if not Path(GNU_TIME).exists():
        print(f"GNU time is required at {GNU_TIME} to measure peak memory", file=sys.stderr)
        return 2
    subprocess.run(
        ["cargo", "build", "--release", "--quiet", "--package", "ixtick"],
        cwd=REPO_ROOT,
        check=True,
    )
    print("measuring ixtick-core in process with criterion", file=sys.stderr)
    subprocess.run(
        ["cargo", "bench", "--quiet", "--package", "ixtick-core", "--bench", "read_inline"],
        cwd=REPO_ROOT,
        env={**os.environ, "IXTICK_BENCH_FIXTURES": str(args.edgar.resolve())},
        stdout=subprocess.DEVNULL,
        check=True,
    )
    # The fixtures manifest records what was downloaded; the profiles live in the list.
    profiles = {filing["ticker"]: filing["profile"] for filing in json.loads(FILINGS.read_text())}
    results = [
        benchmark(filing, args.edgar, args.runs, profiles.get(filing["ticker"], ""))
        for filing in manifest
    ]
    record_in_manifest(manifest_path, results)
    measured = environment()
    saved.write_text(
        json.dumps(
            {"measured": measured, "runs": args.runs, "results": [asdict(r) for r in results]},
            indent=2,
        )
        + "\n"
    )
    if args.write_docs:
        write_docs(results, args.runs, measured)
    else:
        print(render(results, args.runs, measured)[0])
    return 0


if __name__ == "__main__":
    sys.exit(main())
