"""Extract the facts of each downloaded filing into normalized reference JSON.

Each filing is read twice with Arelle: from the Inline XBRL document, and from the
XML instance the SEC extracted from it. Both outputs share one format so they can be
compared with each other and with ixtick. SEC-specific transformations (ixt-sec) come
from the Arelle EDGAR plugin, pinned to a known commit. The taxonomy of the Inline
XBRL document is written too: the concepts the filing declares, and the arcs and
labels of its linkbases; the standard and terse label of every name the facts use;
and the findings of its calculations, checked with Calculation 1.1 in round-to-nearest
mode and with XBRL 2.1.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from decimal import Decimal
from html.parser import HTMLParser
from importlib.metadata import version
from pathlib import Path

from arelle import Cntlr, PluginManager, ValidateXbrlCalcs, ValidateXbrlDimensions, XbrlConst
from arelle.ModelDtsObject import ModelConcept
from arelle.ModelInstanceObject import ModelContext, ModelFact, ModelInlineFootnote, ModelUnit
from arelle.ModelValue import QName
from arelle.ModelXbrl import ModelXbrl

REPO_ROOT = Path(__file__).resolve().parents[1]
SCRIPTS_DIR = Path(__file__).resolve().parent
ARELLE_CONFIG_DIR = SCRIPTS_DIR / ".arelle"
EDGAR_PLUGIN_DIR = SCRIPTS_DIR / ".vendor" / "EDGAR"
EDGAR_PLUGIN_COMMIT = "7a95251ef0e9e420be22736e54b44afad4f2bd27"
CANONICAL_PREFIXES = {
    "http://www.xbrl.org/2003/instance": "xbrli",
    "http://www.xbrl.org/2003/iso4217": "iso4217",
}
SOURCES = {"arelle": "{stem}.htm", "sec": "{stem}_htm.xml"}


def canonical_decimal(value: Decimal) -> str:
    """Render a decimal without exponent or trailing fractional zeros."""
    if value.is_zero():
        return "0"
    return format(value.normalize(), "f")


def qname_text(qname: QName) -> str:
    """Render a QName with a prefix that does not depend on the document's declarations."""
    prefix = CANONICAL_PREFIXES.get(qname.namespaceURI or "") or qname.prefix
    return f"{prefix}:{qname.localName}" if prefix else qname.localName


def period_of(context: ModelContext) -> dict[str, str]:
    period = context.period
    if period is None:
        raise ValueError(f"context {context.id} has no period")
    return {
        child.localName: child.textValue.strip()
        for child in period.iterchildren()
        if isinstance(child.tag, str)
    }


def dimensions_of(context: ModelContext) -> dict[str, str]:
    dimensions = {}
    for dimension_qname, member in context.qnameDims.items():
        explicit, typed = member.memberQname, member.typedMember
        if member.isExplicit and explicit is not None:
            dimensions[qname_text(dimension_qname)] = qname_text(explicit)
        elif not member.isExplicit and typed is not None:
            dimensions[qname_text(dimension_qname)] = typed.stringValue.strip()
        else:
            raise ValueError(f"context {context.id} has no member for {dimension_qname}")
    return dict(sorted(dimensions.items()))


def unit_of(unit: ModelUnit | None) -> str | None:
    if unit is None:
        return None
    numerators, denominators = unit.measures
    text = "*".join(sorted(qname_text(measure) for measure in numerators))
    if denominators:
        text += "/" + "*".join(sorted(qname_text(measure) for measure in denominators))
    return text


def format_of(fact: ModelFact) -> str | None:
    fact_format = getattr(fact, "format", None)
    return qname_text(fact_format) if fact_format is not None else None


def value_of(fact: ModelFact) -> str | None:
    if fact.isNil:
        return None
    if fact.isNumeric:
        value = fact.xValue
        if not isinstance(value, Decimal | int | float | str):
            raise ValueError(f"{fact.qname} has no numeric value")
        return canonical_decimal(Decimal(value))
    return fact.value


class _TextCollector(HTMLParser):
    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.parts: list[str] = []

    def handle_data(self, data: str) -> None:
        self.parts.append(data)


def visible_text(footnote) -> str:
    """The text of a footnote with markup removed and whitespace collapsed, the same
    for an Inline XBRL footnote (whose value is XHTML) and an instance footnote."""
    if isinstance(footnote, ModelInlineFootnote):
        collector = _TextCollector()
        collector.feed(footnote.value)
        collector.close()
        text = "".join(collector.parts)
    else:
        text = "".join(footnote.itertext())
    return " ".join(text.split())


def footnotes_by_fact(model: ModelXbrl) -> dict[int, list[dict]]:
    """The footnotes of each fact, keyed by the fact's object id, sorted by text."""
    footnotes: dict[int, list[dict]] = {}
    for relationship in model.relationshipSet("XBRL-footnotes").modelRelationships:
        footnote = relationship.toModelObject
        if footnote is None or isinstance(footnote, ModelFact):
            continue
        footnotes.setdefault(id(relationship.fromModelObject), []).append(
            {
                "role": footnote.role,
                "language": footnote.xmlLang,
                "text": visible_text(footnote),
            }
        )
    for notes in footnotes.values():
        notes.sort(key=lambda note: note["text"])
    return footnotes


def normalize(fact: ModelFact, footnotes: list[dict]) -> dict:
    context = fact.context
    if context is None:
        raise ValueError(f"{fact.qname} has no context")
    return {
        "concept": qname_text(fact.qname),
        "context_ref": fact.contextID,
        "entity": {"scheme": context.entityIdentifier[0], "id": context.entityIdentifier[1]},
        "period": period_of(context),
        "dimensions": dimensions_of(context),
        "unit": unit_of(fact.unit),
        "decimals": fact.decimals,
        "precision": fact.precision,
        "is_numeric": fact.isNumeric,
        "is_nil": fact.isNil,
        "format": format_of(fact),
        "value": value_of(fact),
        "footnotes": footnotes,
    }


def sort_key(fact: dict) -> tuple:
    return (
        fact["concept"],
        json.dumps(fact["period"], sort_keys=True),
        json.dumps(fact["dimensions"]),
        fact["unit"] or "",
        fact["value"] or "",
        fact["context_ref"],
        # Duplicates share every key above; the whole fact keeps their order stable.
        json.dumps(fact, sort_keys=True, ensure_ascii=False),
    )


def clark(qname: QName | None) -> str | None:
    return None if qname is None else f"{{{qname.namespaceURI}}}{qname.localName}"


def concept_of(concept: ModelConcept) -> dict:
    return {
        "name": clark(concept.qname),
        "id": concept.id,
        "type": clark(concept.typeQname),
        "substitution_group": clark(concept.substitutionGroupQname),
        "period_type": concept.periodType,
        "balance": concept.balance,
        "abstract": concept.isAbstract,
        "nillable": concept.isNillable,
    }


def taxonomy_of(model: ModelXbrl, folder: Path) -> dict:
    """The concepts the filing's own schemas declare, and the arcs between concepts
    and the labels its linkbases hold, each as a sorted list of comparable lines."""
    roots = (folder.resolve().as_uri(), str(folder.resolve()), str(folder))

    def is_local(element) -> bool:
        return element.modelDocument.uri.startswith(roots)

    concepts = sorted(
        (concept_of(concept) for concept in model.qnameConcepts.values() if is_local(concept)),
        key=lambda concept: concept["name"],
    )
    # Arelle also groups arcs under pseudo-arcroles such as XBRL-dimensions; only
    # real arcroles are URIs.
    arcroles = sorted(
        {key[0] for key in model.baseSets if key[0] and key[1] is None and ":" in key[0]}
    )
    arcs, labels = [], []
    for arcrole in arcroles:
        for relationship in model.relationshipSet(arcrole).modelRelationships:
            source, target = relationship.fromModelObject, relationship.toModelObject
            if not isinstance(source, ModelConcept) or not is_local(relationship.arcElement):
                continue
            if isinstance(target, ModelConcept):
                weight = relationship.weightDecimal
                arcs.append(
                    f"{relationship.linkrole} {arcrole} "
                    f"{clark(source.qname)} {clark(target.qname)} "
                    f"order={canonical_decimal(relationship.orderDecimal)} "
                    f"weight={'' if weight is None else canonical_decimal(weight)} "
                    f"preferred={relationship.preferredLabel or ''}"
                )
            elif arcrole == XbrlConst.conceptLabel and target is not None:
                role = target.role or XbrlConst.standardLabel
                labels.append(
                    json.dumps(
                        [clark(source.qname), role, target.xmlLang, target.stringValue],
                        ensure_ascii=False,
                    )
                )
    return {"concepts": concepts, "arcs": sorted(arcs), "labels": sorted(labels)}


CALCULATION_MODES = {
    "arelle-calculations": ValidateXbrlCalcs.ValidateCalcsMode.ROUND_TO_NEAREST,
    "arelle-calculations-xbrl21": ValidateXbrlCalcs.ValidateCalcsMode.XBRL_v2_1,
}


def calculations_of(model: ModelXbrl, mode: int) -> list[list[str | None]]:
    """Calculation findings in `mode` as [code, concept, link role, context, unit] rows."""
    rows = set()
    for finding in ValidateXbrlCalcs.validate(model, mode):
        code = finding.codes if isinstance(finding.codes, str) else finding.codes[0]
        args = finding.args
        if code == "calc11e:excessDigits":
            facts = args["modelObject"]
            rows |= {
                (code, clark(fact.qname), None, fact.contextID, None)
                for fact in facts
                if ValidateXbrlCalcs.insignificantDigits(fact.xValue, decimals=fact.decimals)
            }
        elif code == "calc11e:duplicateCalculationRelationships":
            rows.add((code, clark(args["sumConcept"]), args["linkrole"], None, None))
        elif code in (
            "calc11e:inconsistentCalculationUsingRounding",
            "xbrl.5.2.5.2:calcInconsistency",
        ):
            rows.add(
                (code, clark(args["concept"]), args["linkrole"], args["contextID"], args["unitID"])
            )
        else:
            rows.add((code, None, None, None, None))
    return [list(row) for row in sorted(rows, key=lambda row: [part or "" for part in row])]


LABEL_LANGUAGE = "en-US"


def labels_of(model: ModelXbrl) -> list[list[str | None]]:
    """The standard and terse label in LABEL_LANGUAGE of every concept, dimension and
    member the facts use, as [concept, standard, terse] rows; null where there is none."""
    names = set()
    for fact in model.factsInInstance:
        if fact.context is None:
            continue
        names.add(fact.qname)
        for dimension in fact.context.qnameDims.values():
            names.add(dimension.dimensionQname)
            if dimension.isExplicit:
                names.add(dimension.memberQname)
    rows = []
    for name in names:
        concept = model.qnameConcepts.get(name)
        if concept is None:
            continue

        def label(role: str, concept=concept) -> str | None:
            return concept.label(role, fallbackToQname=False, lang=LABEL_LANGUAGE)

        rows.append([clark(name), label(XbrlConst.standardLabel), label(XbrlConst.terseLabel)])
    return sorted(rows, key=lambda row: row[0] or "")


def concepts_of(model: ModelXbrl) -> list[list[object]]:
    """What Arelle knows of the type of every concept the facts use or a calculation arc
    joins, as [concept, type, xbrli base, xsd base, numeric, decimal, monetary, shares]
    rows."""
    concepts = {fact.concept for fact in model.factsInInstance if fact.concept is not None}
    for arcrole in (XbrlConst.summationItem, XbrlConst.summationItem11):
        for relationship in model.relationshipSet(arcrole).modelRelationships:
            for end in (relationship.fromModelObject, relationship.toModelObject):
                if isinstance(end, ModelConcept):
                    concepts.add(end)
    rows = [
        [
            clark(concept.qname),
            clark(concept.typeQname),
            concept.baseXbrliType,
            concept.baseXsdType,
            concept.isNumeric,
            concept.isDecimal,
            concept.isMonetary,
            concept.isShares,
        ]
        for concept in concepts
    ]
    return sorted(rows, key=lambda row: str(row[0]))


def dimensional_validity_of(model: ModelXbrl) -> list[list[object]]:
    """For every concept and context the facts use, each extended link role where the
    concept has hypercubes and whether the context meets them, as [concept, context,
    role, valid] rows."""
    ValidateXbrlDimensions.loadDimensionDefaults(model)
    rows, seen = [], set()
    for fact in model.factsInInstance:
        if fact.concept is None or fact.context is None:
            continue
        key = (fact.concept, fact.context)
        if key in seen:
            continue
        seen.add(key)
        roles = ValidateXbrlDimensions.priItemElrHcRels(model, fact.concept)
        for role, relationships in roles.items():
            valid = ValidateXbrlDimensions.checkFactElrHcs(model, fact, role, relationships)
            rows.append([clark(fact.qname), fact.contextID, role, bool(valid)])
    return sorted(rows, key=lambda row: (str(row[0]), str(row[1]), str(row[2])))


def extract(cntlr: Cntlr.Cntlr, document: Path) -> tuple[list[dict], list[str], dict[str, object]]:
    model = cntlr.modelManager.load(str(document))
    if model is None:
        raise RuntimeError(f"Arelle could not load {document}")
    try:
        footnotes = footnotes_by_fact(model)
        facts = sorted(
            (
                normalize(fact, footnotes.get(id(fact), []))
                for fact in model.factsInInstance
                if fact.context is not None
            ),
            key=sort_key,
        )
        errors = sorted({str(error) for error in model.errors if error})
        references: dict[str, object] = {
            "arelle-taxonomy": taxonomy_of(model, document.parent),
            "arelle-labels": labels_of(model),
            "arelle-concepts": concepts_of(model),
            "arelle-dimensions": dimensional_validity_of(model),
        }
        for folder, mode in CALCULATION_MODES.items():
            references[folder] = calculations_of(model, mode)
        return facts, errors, references
    finally:
        cntlr.modelManager.close(model)


def edgar_plugin_commit() -> str | None:
    result = subprocess.run(
        ["git", "-C", str(EDGAR_PLUGIN_DIR), "rev-parse", "HEAD"],
        capture_output=True,
        text=True,
        check=False,
    )
    return result.stdout.strip() if result.returncode == 0 else None


def create_controller(user_agent: str) -> Cntlr.Cntlr:
    # Arelle persists plugin registrations in its config directory; keep it out of $HOME.
    os.environ["XDG_CONFIG_HOME"] = str(ARELLE_CONFIG_DIR)
    cntlr = Cntlr.Cntlr(logFileName="logToBuffer")
    cntlr.webCache.httpUserAgent = user_agent
    if PluginManager.addPluginModule(str(EDGAR_PLUGIN_DIR / "transform")) is None:
        raise RuntimeError("Arelle could not load the EDGAR transform plugin")
    cntlr.modelManager.customTransforms = None
    cntlr.modelManager.loadCustomTransforms()
    return cntlr


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=(__doc__ or "").partition("\n")[0])
    parser.add_argument("--edgar", type=Path, default=REPO_ROOT / "fixtures" / "edgar")
    parser.add_argument("--out", type=Path, default=REPO_ROOT / "fixtures" / "expected")
    parser.add_argument("--only", help="process only this ticker")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    user_agent = os.environ.get("SEC_USER_AGENT", "").strip()
    if "@" not in user_agent or " " not in user_agent:
        print("SEC_USER_AGENT must be set to 'Name email@example.com'", file=sys.stderr)
        return 2

    if edgar_plugin_commit() != EDGAR_PLUGIN_COMMIT:
        print(
            f"the Arelle EDGAR plugin must be checked out at {EDGAR_PLUGIN_COMMIT} "
            f"in {EDGAR_PLUGIN_DIR}; see scripts/README.md",
            file=sys.stderr,
        )
        return 2

    cntlr = create_controller(user_agent)
    arelle_version = version("arelle-release")

    manifest = json.loads((args.edgar / "manifest.json").read_text())
    for filing in manifest:
        if args.only and filing["ticker"] != args.only:
            continue
        stem = Path(filing["primary_document"]).stem
        for source, pattern in SOURCES.items():
            document = args.edgar / filing["directory"] / pattern.format(stem=stem)
            facts, errors, references = extract(cntlr, document)
            if source == "arelle":
                for folder, content in references.items():
                    path = args.out / folder / f"{filing['directory']}.json"
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_text(json.dumps(content, indent=1, ensure_ascii=False) + "\n")
            output = args.out / source / f"{filing['directory']}.json"
            output.parent.mkdir(parents=True, exist_ok=True)
            payload = {
                "source": source,
                "arelle_version": arelle_version,
                "edgar_plugin_commit": EDGAR_PLUGIN_COMMIT,
                "accession": filing["accession"],
                "document": document.name,
                "fact_count": len(facts),
                "arelle_errors": errors,
                "facts": facts,
            }
            output.write_text(json.dumps(payload, indent=1, ensure_ascii=False) + "\n")
            print(
                f"{source}/{output.name}: {len(facts)} facts, {len(errors)} errors", file=sys.stderr
            )
    return 0


if __name__ == "__main__":
    sys.exit(main())
