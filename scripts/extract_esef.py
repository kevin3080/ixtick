"""Validate each downloaded ESEF report with Arelle into normalized reference JSON.

Arelle runs its ESEF plugin with the rules of the 2025 ESEF Reporting Manual. The
reference holds the facts of the default target document, in the format of
extract_reference.py, and every finding: those of the ESEF rules, of XBRL itself, of
Calculation 1.1 in round-to-nearest mode and of the formulas of the taxonomy.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from concurrent.futures import ProcessPoolExecutor
from importlib.metadata import version
from pathlib import Path

from arelle.api.Session import Session
from arelle.logging.handlers.StructuredMessageLogHandler import StructuredMessageLogHandler
from arelle.ModelXbrl import ModelXbrl
from arelle.RuntimeOptions import RuntimeOptions

from extract_reference import ARELLE_CONFIG_DIR, footnotes_by_fact, normalize, sort_key
from fetch_edgar import REPO_ROOT
from fetch_esef import DEFAULT_USER_AGENT

DISCLOSURE_SYSTEM = "esef-2025"
PLUGINS = "validate/ESEF|inlineXbrlDocumentSet"
# Each Arelle process takes close to 1 GB.
WORKERS = 3
FINDING_LEVELS = {"INCONSISTENCY", "WARNING", "ERROR", "CRITICAL"}
# Arelle reports these and goes on without the ESEF rules, so a report would look valid.
NOT_VALIDATED = {"arelle:pluginLoadingError", "arelle:disclosureSystemName"}


def findings_of(messages: list[dict]) -> list[dict]:
    """The warnings and errors among Arelle's messages, sorted."""
    findings = [
        {
            "code": message["messageCode"],
            "severity": message["levelname"].lower(),
            "message": str(message["msg"]),
        }
        for message in messages
        if message["levelname"] in FINDING_LEVELS
    ]
    return sorted(findings, key=lambda finding: (finding["code"], finding["message"]))


def facts_of(model: ModelXbrl) -> list[dict]:
    footnotes = footnotes_by_fact(model)
    return sorted(
        (
            normalize(fact, footnotes.get(id(fact), []))
            for fact in model.factsInInstance
            if fact.context is not None
        ),
        key=sort_key,
    )


def default_target(models: list[ModelXbrl]) -> ModelXbrl:
    """The model of the default target document: Arelle loads one for each target."""
    found = [model for model in models if getattr(model, "ixdsTarget", None) is None]
    if len(found) != 1:
        raise RuntimeError(f"expected one default target document, found {len(found)}")
    return found[0]


def validate(report: Path, taxonomies: list[Path], user_agent: str) -> dict:
    handler = StructuredMessageLogHandler()
    options = RuntimeOptions(
        calcs="c11r",
        entrypointFile=str(report),
        disclosureSystemName=DISCLOSURE_SYSTEM,
        httpUserAgent=user_agent,
        keepOpen=True,
        packages=[str(path) for path in taxonomies],
        plugins=PLUGINS,
        uiLang="en",
        validate=True,
    )
    with Session() as session:
        session.run(options, logHandler=handler)
        for message in handler.messages:
            if message["messageCode"] in NOT_VALIDATED:
                raise RuntimeError(f"Arelle did not apply the ESEF rules: {message['msg']}")
        facts = facts_of(default_target(session.get_models()))
        return {
            "arelle_version": version("arelle-release"),
            "disclosure_system": DISCLOSURE_SYSTEM,
            "fact_count": len(facts),
            "findings": findings_of(handler.messages),
            "facts": facts,
        }


def write_reference(report: dict, esef: Path, out: Path, user_agent: str) -> str:
    """Writes the reference of one report and returns a line about it."""
    # Arelle takes only packages of the specification, so it reads the IFRS documents
    # from their URLs instead of the mirror of them.
    taxonomies = [esef / "packages" / f"esef-{v}.zip" for v in report["taxonomies"]]
    reference = validate(esef / report["file"], taxonomies, user_agent)
    payload = {"report": report["id"], "sha256": report["sha256"], **reference}
    output = out / f"{report['name']}.json"
    output.write_text(json.dumps(payload, indent=1, ensure_ascii=False) + "\n")
    facts, findings = reference["fact_count"], len(reference["findings"])
    return f"{output.name}: {facts} facts, {findings} findings"


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=(__doc__ or "").partition("\n")[0])
    parser.add_argument("--esef", type=Path, default=REPO_ROOT / "fixtures" / "esef")
    parser.add_argument(
        "--out", type=Path, default=REPO_ROOT / "fixtures" / "expected" / "arelle-esef"
    )
    parser.add_argument("--only", help="process only the report with this name")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    # Arelle keeps its cache and plugins in its config directory; keep it out of $HOME.
    os.environ["XDG_CONFIG_HOME"] = str(ARELLE_CONFIG_DIR)
    # Arelle's uiLang option alone leaves some messages in the language of the system.
    os.environ["LANGUAGE"] = "en"
    user_agent = os.environ.get("ESEF_USER_AGENT", "").strip() or DEFAULT_USER_AGENT
    manifest = json.loads((args.esef / "manifest.json").read_text())
    reports = [r for r in manifest["reports"] if args.only in (None, r["name"])]
    args.out.mkdir(parents=True, exist_ok=True)
    # The first report runs alone, to fill the cache the others share.
    for batch in (reports[:1], reports[1:]):
        # A new process for each report: Arelle keeps state between runs.
        with ProcessPoolExecutor(max_workers=WORKERS, max_tasks_per_child=1) as pool:
            jobs = [pool.submit(write_reference, r, args.esef, args.out, user_agent) for r in batch]
            for job in jobs:
                print(job.result(), file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
