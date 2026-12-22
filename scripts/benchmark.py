"""Time ixtick and Arelle extracting the facts of each downloaded filing.

Both tools run as separate processes doing the same job: read the Inline XBRL document
and write every fact as JSON. Each one is run once to warm the file cache and then
several times, alternating between both. The report keeps the median wall time and the
peak resident memory, which GNU time measures. Arelle works offline from the taxonomy
cache that extract_reference.py filled.

With --write-docs the results replace the generated sections of docs/benchmarks.md and
README.md.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import statistics
import subprocess
import sys
import time
from collections.abc import Callable
from dataclasses import dataclass
from importlib.metadata import version
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
IXTICK = REPO_ROOT / "target" / "release" / "ixtick"
GNU_TIME = "/usr/bin/time"
CRITERION_DIR = REPO_ROOT / "target" / "criterion" / "read_inline"
DOCS = REPO_ROOT / "docs" / "benchmarks.md"
README = REPO_ROOT / "README.md"
BEGIN_MARKER = "<!-- results:begin -->"
END_MARKER = "<!-- results:end -->"


@dataclass
class Measurement:
    seconds: float
    peak_mib: float


@dataclass
class Result:
    ticker: str
    document: str
    size_mib: float
    facts: int
    ixtick: Measurement
    arelle: Measurement
    read_seconds: float | None

    @property
    def speedup(self) -> float:
        return self.arelle.seconds / self.ixtick.seconds

    @property
    def memory_ratio(self) -> float:
        return self.arelle.peak_mib / self.ixtick.peak_mib


def arelle_worker(document: Path) -> int:
    """Extract the facts of one document with Arelle, as extract_reference.py does."""
    from arelle import Cntlr, PluginManager

    import extract_reference

    os.environ["XDG_CONFIG_HOME"] = str(extract_reference.ARELLE_CONFIG_DIR)
    cntlr = Cntlr.Cntlr(logFileName="logToBuffer")
    cntlr.webCache.workOffline = True
    if PluginManager.addPluginModule(str(extract_reference.EDGAR_PLUGIN_DIR / "transform")) is None:
        raise RuntimeError("Arelle could not load the EDGAR transform plugin")
    cntlr.modelManager.customTransforms = None
    cntlr.modelManager.loadCustomTransforms()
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


def measure(command: list[str]) -> Measurement:
    # Linux carries the parent's peak memory into a child across exec, so a child of
    # this Python process would report at least this process's size. GNU time forks the
    # command from its own small process and reports the command's real peak in KiB.
    started = time.perf_counter()
    process = subprocess.run(
        [GNU_TIME, "--format", "%M", *command],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
        check=False,
    )
    seconds = time.perf_counter() - started
    if process.returncode != 0:
        raise RuntimeError(f"{' '.join(command)} failed:\n{process.stderr}")
    peak_kib = int(process.stderr.strip().splitlines()[-1])
    return Measurement(seconds=seconds, peak_mib=peak_kib / 1024)


def summarize(samples: list[Measurement]) -> Measurement:
    return Measurement(
        seconds=statistics.median(sample.seconds for sample in samples),
        peak_mib=max(sample.peak_mib for sample in samples),
    )


def compare(first: list[str], second: list[str], runs: int) -> tuple[Measurement, Measurement]:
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


def criterion_seconds(ticker: str) -> float | None:
    estimates = CRITERION_DIR / ticker / "new" / "estimates.json"
    if not estimates.exists():
        return None
    return json.loads(estimates.read_text())["median"]["point_estimate"] / 1e9


def benchmark(filing: dict, edgar: Path, runs: int) -> Result:
    document = edgar / filing["directory"] / filing["primary_document"]
    worker = [sys.executable, "-I", str(Path(__file__).resolve()), "--arelle-worker"]
    print(f"{filing['ticker']}: measuring", file=sys.stderr)
    ixtick, arelle = compare(
        [str(IXTICK), "extract", str(document), "--regulator", "sec", "--format", "json"],
        [*worker, str(document)],
        runs,
    )
    result = Result(
        ticker=filing["ticker"],
        document=document.name,
        size_mib=document.stat().st_size / 2**20,
        facts=fact_count(document),
        ixtick=ixtick,
        arelle=arelle,
        read_seconds=criterion_seconds(filing["ticker"]),
    )
    print(
        f"{result.ticker}: ixtick {result.ixtick.seconds:.3f} s, "
        f"Arelle {result.arelle.seconds:.3f} s ({result.speedup:.1f}x)",
        file=sys.stderr,
    )
    return result


def cpu_model() -> str:
    for line in Path("/proc/cpuinfo").read_text().splitlines():
        if line.startswith("model name"):
            return line.split(":", 1)[1].strip()
    return platform.processor() or "unknown CPU"


def rustc_version() -> str:
    return subprocess.run(
        ["rustc", "--version"], capture_output=True, text=True, check=False
    ).stdout.strip()


def seconds_text(seconds: float | None) -> str:
    if seconds is None:
        return "n/a"
    return f"{seconds * 1000:.0f} ms" if seconds < 1 else f"{seconds:.2f} s"


def bar_chart(title: str, axis: str, bars: list[tuple[str, float]]) -> str:
    # One series with a named bar per tool: renderers draw several bar series
    # differently (GitHub overlaps them, others place them side by side) and override
    # custom colors, so neither position nor color can tell the tools apart.
    labels = ", ".join(f'"{label}"' for label, _ in bars)
    values = ", ".join(f"{value:.2f}" for _, value in bars)
    top = max(value for _, value in bars) * 1.1
    return "\n".join(
        [
            "```mermaid",
            "xychart-beta",
            f'    title "{title}"',
            f"    x-axis [{labels}]",
            f'    y-axis "{axis}" 0 --> {top:.2f}',
            f"    bar [{values}]",
            "```",
        ]
    )


def by_tool(
    results: list[Result], value: Callable[[Measurement], float]
) -> list[tuple[str, float]]:
    """Arelle's and ixtick's bars for each filing, side by side."""
    return [
        (f"{result.ticker.upper()} {tool}", value(measurement))
        for result in results
        for tool, measurement in (("Arelle", result.arelle), ("ixtick", result.ixtick))
    ]


def render(results: list[Result], runs: int) -> tuple[str, str]:
    """Return the full results section of the benchmarks page and the README summary."""
    rows = [
        (
            "| Filing | Document | Size | Facts | ixtick read | ixtick extract | Arelle "
            "| Faster | ixtick memory | Arelle memory |"
        ),
        "| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    rows += [
        f"| {r.ticker.upper()} | `{r.document}` | {r.size_mib:.1f} MiB | {r.facts:,} "
        f"| {seconds_text(r.read_seconds)} | {seconds_text(r.ixtick.seconds)} "
        f"| {seconds_text(r.arelle.seconds)} | **{r.speedup:.0f}x** "
        f"| {r.ixtick.peak_mib:.0f} MiB | {r.arelle.peak_mib:.0f} MiB |"
        for r in results
    ]
    time_chart = bar_chart(
        "Seconds to extract every fact",
        "seconds",
        by_tool(results, lambda measurement: measurement.seconds),
    )
    memory_chart = bar_chart(
        "Peak memory in MiB",
        "MiB",
        by_tool(results, lambda measurement: measurement.peak_mib),
    )
    speedup_chart = bar_chart(
        "How many times faster ixtick is than Arelle",
        "times faster",
        [(r.ticker.upper(), r.speedup) for r in results],
    )
    environment = (
        f"Measured on {time.strftime('%Y-%m-%d')} with {cpu_model()}, "
        f"{os.cpu_count()} logical cores, {platform.system()} {platform.release()}, "
        f"{rustc_version()}, Python {platform.python_version()} and Arelle "
        f"{version('arelle-release')}. Median of {runs} alternating runs per tool after one warm-up run."
    )
    sections = [
        environment,
        "\n".join(rows),
        "### Time\n\nLower is better.\n\n" + time_chart,
        "### Memory\n\nLower is better.\n\n" + memory_chart,
        "### Speedup\n\n" + speedup_chart,
    ]
    return "\n\n".join(sections), time_chart


def replace_section(path: Path, section: str) -> None:
    text = path.read_text()
    begin = text.index(BEGIN_MARKER) + len(BEGIN_MARKER)
    end = text.index(END_MARKER)
    path.write_text(f"{text[:begin]}\n\n{section}\n\n{text[end:]}")


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=(__doc__ or "").partition("\n")[0])
    parser.add_argument("--edgar", type=Path, default=REPO_ROOT / "fixtures" / "edgar")
    parser.add_argument("--runs", type=int, default=5, help="measured runs per tool")
    parser.add_argument("--only", help="process only this ticker")
    parser.add_argument(
        "--write-docs", action="store_true", help=f"update {DOCS.name} and {README.name}"
    )
    parser.add_argument("--arelle-worker", type=Path, help=argparse.SUPPRESS)
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    if args.arelle_worker:
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        return arelle_worker(args.arelle_worker)

    if not Path(GNU_TIME).exists():
        print(f"GNU time is required at {GNU_TIME} to measure peak memory", file=sys.stderr)
        return 2
    subprocess.run(
        ["cargo", "build", "--release", "--quiet", "--package", "ixtick-cli"],
        cwd=REPO_ROOT,
        check=True,
    )
    manifest = json.loads((args.edgar / "manifest.json").read_text())
    results = [
        benchmark(filing, args.edgar, args.runs)
        for filing in manifest
        if not args.only or filing["ticker"] == args.only
    ]
    page, summary = render(results, args.runs)
    if args.write_docs:
        replace_section(DOCS, page)
        replace_section(README, summary)
    else:
        print(page)
    return 0


if __name__ == "__main__":
    sys.exit(main())
