"""Download the ESEF reports of esef_reports.json and the taxonomies they import.

The reports come from filings.xbrl.org, whose yearly index gives the URL and the
sha256 checksum of each report package. ESMA publishes the ESEF taxonomy as a taxonomy
package. The IFRS taxonomy it extends has no package at a fixed URL, and neither have the
schemas of XBRL International both use, so the documents referred to on their sites are
downloaded one by one into archives whose folders mirror their URLs.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import sys
import zipfile
from collections.abc import Iterator
from pathlib import Path
from urllib.parse import urljoin, urlsplit

from fetch_edgar import REPO_ROOT, HttpClient
from fetch_packages import REFERENCE, mirror

FILINGS_URL = "https://filings.xbrl.org"
INDEX_URL = FILINGS_URL + "/indexes/filings-{year}.json"
# The Crawl-delay of filings.xbrl.org.
MIN_INTERVAL_SECONDS = 2.0
DEFAULT_USER_AGENT = "esef-fixtures/1.0"
ESEF_SCHEMA = re.compile(r"https?://www\.esma\.europa\.eu/taxonomy/(\d{4}-\d{2}-\d{2})/")
# The sites mirrored document by document, by the name of their archive. The documents
# of the second refer to none of the first.
MIRRORS = {"ifrs": {"xbrl.ifrs.org"}, "xbrl": {"www.xbrl.org", "xbrl.org"}}
ESMA_FILES = "https://www.esma.europa.eu/sites/default/files"
ESEF_TAXONOMIES = {
    "2024-03-27": (
        f"{ESMA_FILES}/2025-01/esef_taxonomy_2024.zip",
        "17aa09df058632a44d1b56289938120a7da993a08e6f07c0af1516b1d8f4e96d",
    ),
    "2025-03-27": (
        f"{ESMA_FILES}/2026-04/esef_taxonomy-2025_12_31.zip",
        "217380eac441f52bae9966d1ddafd94e1f9886520f8a193bb0e0ac339e850c76",
    ),
}


def sha256(content: bytes) -> str:
    return hashlib.sha256(content).hexdigest()


def fetch(client: HttpClient, url: str, digest: str, path: Path) -> bytes:
    """The file at `url`, kept in `path`, once its checksum is the one expected."""
    content = path.read_bytes() if path.exists() else client.get(url)
    if sha256(content) != digest:
        raise RuntimeError(f"checksum mismatch for {path if path.exists() else url}")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(content)
    return content


def index_of(client: HttpClient, year: str) -> dict[str, dict]:
    """The filings with a period ending in `year`, by identifier."""
    index = client.get_json(INDEX_URL.format(year=year))
    return {filing["attributes"]["fxo_id"]: filing["attributes"] for filing in index["data"]}


def documents_of(package: Path) -> Iterator[str]:
    """The text of the schemas and linkbases of a package."""
    with zipfile.ZipFile(package) as archive:
        for name in archive.namelist():
            if name.endswith((".xsd", ".xml")):
                yield archive.read(name).decode("utf-8", "replace")


def esef_versions(package: Path) -> set[str]:
    """The versions of the ESEF taxonomy the schemas of a report package refer to."""
    return {version for text in documents_of(package) for version in ESEF_SCHEMA.findall(text)}


def references(packages: list[Path], hosts: set[str]) -> set[str]:
    """The URLs on `hosts` the documents of `packages` refer to."""
    found = {
        ref for path in packages for text in documents_of(path) for ref in REFERENCE.findall(text)
    }
    return {url for url in found if urlsplit(url).hostname in hosts}


def fetch_reports(client: HttpClient, reports: list[dict], out: Path) -> list[dict]:
    indexes: dict[str, dict[str, dict]] = {}
    manifest = []
    for report in reports:
        # An identifier is the entity's LEI, the end of the period and the source.
        year = report["id"].split("-")[1]
        if year not in indexes:
            indexes[year] = index_of(client, year)
        filing = indexes[year][report["id"]]
        url = urljoin(FILINGS_URL, filing["package_url"])
        # The file name is kept, because some ESEF rules are about it.
        path = out / report["name"] / url.rsplit("/", 1)[-1]
        content = fetch(client, url, filing["sha256"], path)
        manifest.append(
            {
                **report,
                "url": url,
                "file": str(path.relative_to(out)),
                "size": len(content),
                "sha256": filing["sha256"],
                "taxonomies": sorted(esef_versions(path)),
            }
        )
        print(f"{report['name']}: {len(content)} bytes", file=sys.stderr)
    return manifest


def fetch_taxonomies(client: HttpClient, reports: list[dict], out: Path) -> list[dict]:
    """The packages of each version of the ESEF taxonomy the reports import."""
    manifest = []
    packages = out / "packages"
    for version in sorted({version for report in reports for version in report["taxonomies"]}):
        url, digest = ESEF_TAXONOMIES[version]
        esef = packages / f"esef-{version}.zip"
        fetch(client, url, digest, esef)
        sources = [esef, *(out / r["file"] for r in reports if version in r["taxonomies"])]
        for name, hosts in MIRRORS.items():
            path = packages / f"{name}-{version}.zip"
            if not path.exists():
                path.write_bytes(mirror(client, hosts, references(sources, hosts), version))
            sources.append(path)
        for path in (esef, *(packages / f"{name}-{version}.zip" for name in MIRRORS)):
            content = path.read_bytes()
            manifest.append(
                {
                    "version": version,
                    "file": str(path.relative_to(out)),
                    "size": len(content),
                    "sha256": sha256(content),
                }
            )
            print(f"{path.name}: {len(content)} bytes", file=sys.stderr)
    return manifest


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=(__doc__ or "").partition("\n")[0])
    parser.add_argument(
        "--config", type=Path, default=Path(__file__).with_name("esef_reports.json")
    )
    parser.add_argument("--out", type=Path, default=REPO_ROOT / "fixtures" / "esef")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    user_agent = os.environ.get("ESEF_USER_AGENT", "").strip() or DEFAULT_USER_AGENT
    client = HttpClient(user_agent, MIN_INTERVAL_SECONDS)
    reports = fetch_reports(client, json.loads(args.config.read_text()), args.out)
    packages = fetch_taxonomies(client, reports, args.out)
    manifest = {"reports": reports, "packages": packages}
    (args.out / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
