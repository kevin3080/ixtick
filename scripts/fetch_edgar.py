"""Download the latest 10-K Inline XBRL filing of each company in filings.json.

The SEC fair access policy requires a User-Agent with a name and a contact email,
read from the SEC_USER_AGENT environment variable, and at most 10 requests per second.
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import os
import re
import sys
import time
import urllib.error
import urllib.request
from dataclasses import dataclass
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
SUBMISSIONS_URL = "https://data.sec.gov/submissions/CIK{cik:010d}.json"
ARCHIVE_URL = "https://www.sec.gov/Archives/edgar/data/{cik}/{accession}"
MIN_INTERVAL_SECONDS = 0.2
MAX_ATTEMPTS = 5
RETRYABLE_STATUS = {429, 500, 502, 503, 504}
TAXONOMY_FILE = re.compile(r"\.xsd$|_(cal|def|lab|pre)\.xml$|_htm\.xml$")


class HttpClient:
    """HTTP client that identifies itself, throttles its requests and retries the ones
    that fail for a moment."""

    def __init__(self, user_agent: str, min_interval: float = MIN_INTERVAL_SECONDS) -> None:
        self._user_agent = user_agent
        self._min_interval = min_interval
        self._last_request = 0.0

    def get(self, url: str) -> bytes:
        for attempt in range(1, MAX_ATTEMPTS + 1):
            self._throttle()
            request = urllib.request.Request(
                url,
                headers={"User-Agent": self._user_agent, "Accept-Encoding": "gzip"},
            )
            try:
                with urllib.request.urlopen(request, timeout=60) as response:
                    body = response.read()
                    if response.headers.get("Content-Encoding") == "gzip":
                        body = gzip.decompress(body)
                    return body
            except urllib.error.HTTPError as error:
                if error.code not in RETRYABLE_STATUS or attempt == MAX_ATTEMPTS:
                    raise
            except OSError:
                if attempt == MAX_ATTEMPTS:
                    raise
            time.sleep(2**attempt)
        raise RuntimeError(f"unreachable: {url}")

    def get_json(self, url: str) -> dict:
        return json.loads(self.get(url))

    def _throttle(self) -> None:
        wait = self._last_request + self._min_interval - time.monotonic()
        if wait > 0:
            time.sleep(wait)
        self._last_request = time.monotonic()


@dataclass(frozen=True)
class Filing:
    ticker: str
    cik: int
    accession: str
    filing_date: str
    report_date: str
    primary_document: str

    @property
    def archive_url(self) -> str:
        return ARCHIVE_URL.format(cik=self.cik, accession=self.accession.replace("-", ""))

    @property
    def directory_name(self) -> str:
        return f"{self.ticker}-{self.report_date}"


def latest_inline_10k(client: HttpClient, ticker: str, cik: int) -> Filing:
    recent = client.get_json(SUBMISSIONS_URL.format(cik=cik))["filings"]["recent"]
    for index, form in enumerate(recent["form"]):
        if form == "10-K" and recent["isInlineXBRL"][index] == 1:
            return Filing(
                ticker=ticker,
                cik=cik,
                accession=recent["accessionNumber"][index],
                filing_date=recent["filingDate"][index],
                report_date=recent["reportDate"][index],
                primary_document=recent["primaryDocument"][index],
            )
    raise LookupError(f"no Inline XBRL 10-K found for CIK {cik}")


def filing_file_names(client: HttpClient, filing: Filing) -> list[str]:
    items = client.get_json(f"{filing.archive_url}/index.json")["directory"]["item"]
    names = {item["name"] for item in items if TAXONOMY_FILE.search(item["name"])}
    names.add(filing.primary_document)
    return sorted(names)


def download_filing(client: HttpClient, filing: Filing, out_dir: Path) -> dict:
    target = out_dir / filing.directory_name
    target.mkdir(parents=True, exist_ok=True)
    files = []
    for name in filing_file_names(client, filing):
        url = f"{filing.archive_url}/{name}"
        path = target / name
        if not path.exists():
            path.write_bytes(client.get(url))
        content = path.read_bytes()
        files.append(
            {
                "name": name,
                "url": url,
                "size": len(content),
                "sha256": hashlib.sha256(content).hexdigest(),
            }
        )
    return {
        "ticker": filing.ticker,
        "cik": filing.cik,
        "form": "10-K",
        "accession": filing.accession,
        "filing_date": filing.filing_date,
        "report_date": filing.report_date,
        "directory": filing.directory_name,
        "primary_document": filing.primary_document,
        "files": files,
    }


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=(__doc__ or "").partition("\n")[0])
    parser.add_argument("--config", type=Path, default=Path(__file__).with_name("filings.json"))
    parser.add_argument("--out", type=Path, default=REPO_ROOT / "fixtures" / "edgar")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    user_agent = os.environ.get("SEC_USER_AGENT", "").strip()
    if "@" not in user_agent or " " not in user_agent:
        print("SEC_USER_AGENT must be set to 'Name email@example.com'", file=sys.stderr)
        return 2

    client = HttpClient(user_agent)
    companies = json.loads(args.config.read_text())
    manifest = []
    for company in companies:
        filing = latest_inline_10k(client, company["ticker"], company["cik"])
        print(f"{filing.ticker}: {filing.accession} ({filing.report_date})", file=sys.stderr)
        manifest.append(download_filing(client, filing, args.out))

    manifest_path = args.out / "manifest.json"
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"manifest written to {manifest_path}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
