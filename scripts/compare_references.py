"""Compare the Arelle and SEC references of each filing fact by fact.

Facts are matched by concept, entity, period, dimensions, unit and decimals, so the
comparison does not depend on context ids.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
WHITESPACE = re.compile(r"\s+")
EXAMPLES_PER_CATEGORY = 5


def identity(fact: dict) -> str:
    return json.dumps(
        [
            fact["concept"],
            fact["entity"],
            fact["period"],
            fact["dimensions"],
            fact["unit"],
            fact["decimals"],
        ],
        sort_keys=True,
    )


def comparable_value(fact: dict) -> str | None:
    value = fact["value"]
    if value is None or fact["is_numeric"]:
        return value
    return WHITESPACE.sub(" ", value).strip()


def group(facts: list[dict]) -> dict[str, list[dict]]:
    grouped: dict[str, list[dict]] = defaultdict(list)
    for fact in facts:
        grouped[identity(fact)].append(fact)
    return grouped


def compare_filing(arelle: list[dict], sec: list[dict]) -> dict:
    arelle_groups, sec_groups = group(arelle), group(sec)
    counts: Counter[str] = Counter()
    examples: dict[str, list] = defaultdict(list)

    def record(category: str, amount: int, example: object) -> None:
        counts[category] += amount
        if len(examples[category]) < EXAMPLES_PER_CATEGORY:
            examples[category].append(example)

    for key in sorted(arelle_groups.keys() | sec_groups.keys()):
        left, right = arelle_groups.get(key, []), sec_groups.get(key, [])
        if len(left) != len(right):
            record(
                "count_mismatch",
                abs(len(left) - len(right)),
                {"key": key, "arelle": len(left), "sec": len(right)},
            )
        resolved = Counter(comparable_value(fact) for fact in left)
        expected = Counter(comparable_value(fact) for fact in right)
        matched = sum((resolved & expected).values())
        counts["matched"] += matched
        missing = resolved - expected
        if missing:
            numeric = left[0]["is_numeric"]
            category = "numeric_value_mismatch" if numeric else "text_value_mismatch"
            record(
                category,
                sum(missing.values()),
                {
                    "key": key,
                    "arelle": sorted(v or "" for v in missing.elements())[:3],
                    "sec": sorted(v or "" for v in (expected - resolved).elements())[:3],
                },
            )
    return {"counts": dict(sorted(counts.items())), "examples": dict(examples)}


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=(__doc__ or "").partition("\n")[0])
    parser.add_argument("--expected", type=Path, default=REPO_ROOT / "fixtures" / "expected")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    report = {}
    failed = False
    for arelle_path in sorted((args.expected / "arelle").glob("*.json")):
        sec_path = args.expected / "sec" / arelle_path.name
        arelle = json.loads(arelle_path.read_text())["facts"]
        sec = json.loads(sec_path.read_text())["facts"]
        result = compare_filing(arelle, sec)
        report[arelle_path.stem] = result
        counts = result["counts"]
        failed |= counts.get("matched", 0) != len(sec)
        summary = ", ".join(f"{name}={value}" for name, value in counts.items())
        print(f"{arelle_path.stem}: total={len(sec)} {summary}")

    report_path = args.expected / "comparison.json"
    report_path.write_text(json.dumps(report, indent=1, ensure_ascii=False) + "\n")
    print(f"report written to {report_path}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
