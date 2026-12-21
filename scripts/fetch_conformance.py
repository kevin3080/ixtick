"""Download and unpack the XBRL International Inline XBRL 1.1 conformance suite.

The suite carries no explicit redistribution license, so it is fetched locally and
never committed.
"""

from __future__ import annotations

import argparse
import hashlib
import sys
import urllib.request
import zipfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
SUITE_URL = "https://www.xbrl.org/2020/inlineXBRL-1.1-conformanceSuite-2020-04-08.zip"
SUITE_SHA256 = "7fdea8cc03dd42cecb83d7617cfe139eb0537e3088629964ad70c8aeca016e93"


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=(__doc__ or "").partition("\n")[0])
    parser.add_argument("--out", type=Path, default=REPO_ROOT / "fixtures" / "conformance")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    archive = args.out / SUITE_URL.rsplit("/", 1)[1]
    if not archive.exists():
        with urllib.request.urlopen(SUITE_URL, timeout=120) as response:
            archive.write_bytes(response.read())

    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    if digest != SUITE_SHA256:
        print(f"checksum mismatch for {archive.name}: {digest}", file=sys.stderr)
        return 1

    with zipfile.ZipFile(archive) as bundle:
        bundle.extractall(args.out / "inline-1.1")
    print(f"conformance suite unpacked into {args.out / 'inline-1.1'}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
