"""Download the standard taxonomy packages the filings in fixtures/edgar import.

Each filing's extension schema imports the US GAAP, SRT and SEC taxonomies of a
year. FASB publishes US GAAP and SRT as taxonomy packages; the SEC publishes one
archive a year with its taxonomies, whose folders mirror their URLs. The same
SEC_USER_AGENT and throttling as fetch_edgar.py apply.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import sys
from pathlib import Path

from fetch_edgar import REPO_ROOT, SecClient

IMPORT = re.compile(r'schemaLocation="(https?://[^"]+)"')
PACKAGES = (
    (
        re.compile(r"^https?://xbrl\.fasb\.org/us-gaap/(\d{4})/"),
        "https://xbrl.fasb.org/us-gaap/{year}/us-gaap-{year}.zip",
    ),
    (
        re.compile(r"^https?://xbrl\.fasb\.org/srt/(\d{4})/"),
        "https://xbrl.fasb.org/srt/{year}/srt-{year}.zip",
    ),
    (re.compile(r"^https?://xbrl\.sec\.gov/[a-z]+/(\d{4})/"), "https://xbrl.sec.gov/{year}.zip"),
)


def package_urls(edgar: Path) -> dict[str, list[str]]:
    """The URL of each package the filings import, with the filings importing it."""
    manifest = json.loads((edgar / "manifest.json").read_text())
    packages: dict[str, set[str]] = {}
    for filing in manifest:
        for file in filing["files"]:
            if not file["name"].endswith(".xsd"):
                continue
            schema = (edgar / filing["directory"] / file["name"]).read_text(encoding="utf-8")
            for location in IMPORT.findall(schema):
                for pattern, template in PACKAGES:
                    if match := pattern.match(location):
                        url = template.format(year=match.group(1))
                        packages.setdefault(url, set()).add(filing["directory"])
    return {url: sorted(filings) for url, filings in sorted(packages.items())}


def file_name(url: str) -> str:
    host, _, path = url.partition("://")[2].partition("/")
    name = path.rsplit("/", 1)[-1]
    return name if host == "xbrl.fasb.org" else f"sec-{name}"


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=(__doc__ or "").partition("\n")[0])
    parser.add_argument("--edgar", type=Path, default=REPO_ROOT / "fixtures" / "edgar")
    parser.add_argument("--out", type=Path, default=REPO_ROOT / "fixtures" / "packages")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    user_agent = os.environ.get("SEC_USER_AGENT", "").strip()
    if not user_agent:
        print("SEC_USER_AGENT must hold a name and a contact email", file=sys.stderr)
        return 2
    client = SecClient(user_agent)
    args.out.mkdir(parents=True, exist_ok=True)
    manifest = []
    for url, filings in package_urls(args.edgar).items():
        path = args.out / file_name(url)
        if not path.exists():
            path.write_bytes(client.get(url))
        content = path.read_bytes()
        manifest.append(
            {
                "url": url,
                "file": path.name,
                "size": len(content),
                "sha256": hashlib.sha256(content).hexdigest(),
                "filings": filings,
            }
        )
        print(f"{path.name}: {len(content)} bytes, for {', '.join(filings)}")
    (args.out / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
