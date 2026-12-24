"""Download the standard taxonomy packages the filings in fixtures/edgar import.

Each filing's extension schema imports the US GAAP, SRT and SEC taxonomies of a
year. FASB publishes US GAAP and SRT as taxonomy packages, named after the version
of their schemas (us-gaap-2026.zip, us-gaap-2019-01-31.zip). The SEC publishes one
archive a year with its taxonomies, whose folders mirror their URLs; for the years
it has none, the schemas the filings import and the documents they refer to on
xbrl.sec.gov are downloaded one by one into an archive laid out the same way. The
same SEC_USER_AGENT and throttling as fetch_edgar.py apply.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import re
import sys
import urllib.error
import zipfile
from pathlib import Path
from urllib.parse import urljoin, urlsplit

from fetch_edgar import REPO_ROOT, HttpClient

IMPORT = re.compile(r'schemaLocation="(https?://[^"]+)"')
# One URL alone: an xsi:schemaLocation holds pairs of a namespace and a URL.
REFERENCE = re.compile(r'(?:schemaLocation|xlink:href)="([^"#\s]+)["#]')
VERSION = r"-(\d{4}(?:-\d{2}-\d{2})?)\.xsd$"
PACKAGES = (
    (
        re.compile(r"^https?://xbrl\.fasb\.org/us-gaap/(\d{4})/.*" + VERSION),
        "https://xbrl.fasb.org/us-gaap/{year}/us-gaap-{version}.zip",
    ),
    (
        re.compile(r"^https?://xbrl\.fasb\.org/srt/(\d{4})/.*" + VERSION),
        "https://xbrl.fasb.org/srt/{year}/srt-{version}.zip",
    ),
    (
        re.compile(r"^https?://xbrl\.sec\.gov/[a-z-]+/(\d{4})/.*" + VERSION),
        "https://xbrl.sec.gov/{year}.zip",
    ),
)
SEC_HOST = "xbrl.sec.gov"
# A bound on the documents of one taxonomy version downloaded one by one.
MAX_MIRRORED_DOCUMENTS = 500


def package_urls(edgar: Path) -> dict[str, dict[str, set[str]]]:
    """The URL of each package the filings import, with the filings importing it and
    the schemas they import from it."""
    packages: dict[str, dict[str, set[str]]] = {}
    for folder in sorted(path for path in edgar.iterdir() if path.is_dir()):
        for schema_path in sorted(folder.glob("*.xsd")):
            schema = schema_path.read_text(encoding="utf-8")
            for location in IMPORT.findall(schema):
                for pattern, template in PACKAGES:
                    if match := pattern.match(location):
                        url = template.format(year=match.group(1), version=match.group(2))
                        package = packages.setdefault(url, {"filings": set(), "schemas": set()})
                        package["filings"].add(folder.name)
                        package["schemas"].add(location)
    return dict(sorted(packages.items()))


def mirror(client: HttpClient, hosts: set[str], documents: set[str], folder: str) -> bytes:
    """An archive of `documents` and the documents they refer to on `hosts`, whose folders
    inside `folder` mirror their URLs as the SEC's yearly archives do."""
    # http:// and https:// name the same document, which the archive holds once.
    pending = sorted({urlsplit(url).path: url for url in documents}.values())
    seen = {urlsplit(url).path for url in pending}
    archive = io.BytesIO()
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as out:
        while pending:
            url = pending.pop()
            if len(seen) > MAX_MIRRORED_DOCUMENTS:
                raise RuntimeError(f"more than {MAX_MIRRORED_DOCUMENTS} documents from {url}")
            content = client.get(url)
            parts = urlsplit(url)
            out.writestr(f"{folder}/{parts.hostname}{parts.path}", content)
            for reference in REFERENCE.findall(content.decode("utf-8", "replace")):
                target = urlsplit(urljoin(url, reference))
                if target.hostname in hosts and target.path not in seen:
                    seen.add(target.path)
                    pending.append(target.geturl())
    return archive.getvalue()


def download(client: HttpClient, url: str, schemas: set[str]) -> bytes:
    """The package at `url`, or for a year the SEC publishes no archive of, one built
    from the schemas imported from it."""
    try:
        return client.get(url)
    except urllib.error.HTTPError as error:
        if error.code != 404 or urlsplit(url).hostname != SEC_HOST:
            raise
    year = urlsplit(url).path.strip("/").removesuffix(".zip")
    return mirror(client, {SEC_HOST}, schemas, year)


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
    client = HttpClient(user_agent)
    args.out.mkdir(parents=True, exist_ok=True)
    manifest = []
    for url, package in package_urls(args.edgar).items():
        filings = sorted(package["filings"])
        path = args.out / file_name(url)
        if not path.exists():
            path.write_bytes(download(client, url, package["schemas"]))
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
