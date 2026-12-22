//! Compares reports read from the local EDGAR fixtures with the Arelle and SEC
//! references. Fixtures are never committed; see `fixtures/README.md` to generate them.
#![cfg(feature = "sec")]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails loudly on purpose"
)]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use ixtick_core::{Context, Dimension, Fact, FactValue, Period, QName, Report, Unit};
use regex::Regex;
use serde_json::{Map, Value, json};

static EMPTY_ELEMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<([A-Za-z][\w:.-]*)([^<>]*?)/>").unwrap());

/// The reader of SEC filings, which use the `ixt-sec` transformations.
fn sec_reader() -> ixtick_core::Reader {
    ixtick_core::Profile::named("sec").unwrap().reader()
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn canonical(name: &QName) -> String {
    let prefix = match name.namespace() {
        "http://www.xbrl.org/2003/instance" => Some("xbrli"),
        "http://www.xbrl.org/2003/iso4217" => Some("iso4217"),
        _ => name.prefix(),
    };
    match prefix {
        Some(prefix) => format!("{prefix}:{}", name.local_name()),
        None => name.local_name().to_owned(),
    }
}

fn period(context: &Context) -> Value {
    match context.period {
        Period::Instant(date) => json!({ "instant": date.to_string() }),
        Period::Duration { start, end } => {
            json!({ "startDate": start.to_string(), "endDate": end.to_string() })
        }
        Period::Forever => json!({ "forever": "" }),
    }
}

fn dimensions(context: &Context) -> Value {
    let dimensions: BTreeMap<String, String> = context
        .entity
        .segment
        .iter()
        .chain(&context.scenario)
        .map(|dimension| match dimension {
            Dimension::Explicit { dimension, member } => (canonical(dimension), canonical(member)),
            Dimension::Typed { dimension, value } => (canonical(dimension), value.clone()),
        })
        .collect();
    serde_json::to_value(dimensions).unwrap()
}

fn unit(unit: &Unit) -> String {
    let join = |measures: &[QName]| {
        measures
            .iter()
            .map(canonical)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join("*")
    };
    let mut text = join(&unit.numerators);
    if !unit.denominators.is_empty() {
        text = format!("{text}/{}", join(&unit.denominators));
    }
    text
}

fn check(name: &str, report: &Report, reference: &Map<String, Value>) -> usize {
    let units: BTreeSet<String> = report.units.iter().map(unit).collect();
    let mut checked = 0;
    for fact in reference["facts"].as_array().unwrap() {
        let context_ref = fact["context_ref"].as_str().unwrap();
        let context = report
            .context(context_ref)
            .unwrap_or_else(|| panic!("{name}: context {context_ref} not found"));
        assert_eq!(
            fact["entity"]["scheme"], context.entity.scheme,
            "{name} {context_ref}"
        );
        assert_eq!(
            fact["entity"]["id"], context.entity.identifier,
            "{name} {context_ref}"
        );
        assert_eq!(fact["period"], period(context), "{name} {context_ref}");
        assert_eq!(
            fact["dimensions"],
            dimensions(context),
            "{name} {context_ref}"
        );
        if let Some(expected) = fact["unit"].as_str() {
            assert!(
                units.contains(expected),
                "{name}: unit {expected} not found"
            );
        }
        checked += 1;
    }
    checked
}

/// The numeric facts of a report as comparable lines, sorted, duplicates kept.
fn numeric_facts(report: &Report) -> Vec<String> {
    let mut lines: Vec<String> = report
        .facts
        .iter()
        .filter(|fact| fact.unit_ref.is_some())
        .map(|fact| numeric_line(report, fact))
        .collect();
    lines.sort();
    lines
}

fn numeric_line(report: &Report, fact: &Fact) -> String {
    let unit_ref = fact.unit_ref.as_deref().unwrap();
    let value = match &fact.value {
        FactValue::Nil => "nil".to_owned(),
        FactValue::Numeric(number) => number.to_string(),
        FactValue::Text(text) => panic!("numeric fact with text value {text}"),
    };
    let decimals = fact
        .decimals
        .map_or_else(|| "-".to_owned(), |decimals| decimals.to_string());
    format!(
        "{} {} {} decimals={decimals} {value}",
        canonical(&fact.concept),
        fact.context_ref,
        unit(report.unit(unit_ref).unwrap())
    )
}

fn reference_numeric_facts(reference: &Map<String, Value>) -> Vec<String> {
    let mut lines: Vec<String> = reference["facts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|fact| fact["is_numeric"] == true)
        .map(|fact| {
            let value = if fact["is_nil"] == true {
                "nil"
            } else {
                fact["value"].as_str().unwrap()
            };
            format!(
                "{} {} {} decimals={} {value}",
                fact["concept"].as_str().unwrap(),
                fact["context_ref"].as_str().unwrap(),
                fact["unit"].as_str().unwrap(),
                fact["decimals"].as_str().unwrap_or("-"),
            )
        })
        .collect();
    lines.sort();
    lines
}

/// Lines in `left` and not in `right`, counting duplicates.
fn missing(left: &[String], right: &[String]) -> Vec<String> {
    let mut remaining: BTreeMap<&String, usize> = BTreeMap::new();
    for line in right {
        *remaining.entry(line).or_default() += 1;
    }
    left.iter()
        .filter(|line| match remaining.get_mut(line) {
            Some(count) if *count > 0 => {
                *count -= 1;
                false
            }
            _ => true,
        })
        .cloned()
        .collect()
}

/// The text facts of a report as comparable lines, sorted, duplicates kept. With
/// `like_sec`, values are written as the SEC's instances can differ without changing
/// their meaning: trimmed, since the SEC normalizes whitespace by each concept's type,
/// which needs the taxonomy, and with empty elements written as `<td></td>`, since
/// older SEC instances write them `<td/>`.
fn text_facts(report: &Report, like_sec: bool) -> Vec<String> {
    let mut lines: Vec<String> = report
        .facts
        .iter()
        .filter(|fact| fact.unit_ref.is_none())
        .map(|fact| {
            let value = match &fact.value {
                FactValue::Nil => "nil",
                FactValue::Text(text) => text.as_str(),
                FactValue::Numeric(number) => panic!("text fact with numeric value {number}"),
            };
            text_line(
                &canonical(&fact.concept),
                &fact.context_ref,
                value,
                like_sec,
            )
        })
        .collect();
    lines.sort();
    lines
}

fn reference_text_facts(reference: &Map<String, Value>, like_sec: bool) -> Vec<String> {
    let mut lines: Vec<String> = reference["facts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|fact| fact["is_numeric"] == false)
        .map(|fact| {
            let value = if fact["is_nil"] == true {
                "nil"
            } else {
                fact["value"].as_str().unwrap()
            };
            text_line(
                fact["concept"].as_str().unwrap(),
                fact["context_ref"].as_str().unwrap(),
                value,
                like_sec,
            )
        })
        .collect();
    lines.sort();
    lines
}

fn text_line(concept: &str, context_ref: &str, value: &str, like_sec: bool) -> String {
    let value = if like_sec {
        EMPTY_ELEMENT.replace_all(value.trim(), "<$1$2></$1>")
    } else {
        value.into()
    };
    format!("{concept} {context_ref} {value}")
}

fn compare(name: &str, source: &str, kind: &str, actual: &[String], expected: &[String]) {
    let shorten = |lines: Vec<String>| {
        lines
            .iter()
            .take(20)
            .map(|line| line.chars().take(300).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n  ")
    };
    let unexpected = missing(actual, expected);
    let absent = missing(expected, actual);
    assert!(
        unexpected.is_empty() && absent.is_empty(),
        "{name}: {kind} facts differ from {source}\n\
         only in ixtick ({}):\n  {}\nonly in {source} ({}):\n  {}",
        unexpected.len(),
        shorten(unexpected.clone()),
        absent.len(),
        shorten(absent.clone()),
    );
}

fn load(path: &Path) -> Map<String, Value> {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn reports_match_the_arelle_and_sec_references() {
    let edgar = fixtures().join("edgar");
    let Ok(filings) = fs::read_dir(&edgar) else {
        eprintln!("skipped: no fixtures in {}", edgar.display());
        return;
    };
    for filing in filings
        .map(Result::unwrap)
        .filter(|entry| entry.path().is_dir())
    {
        let name = filing.file_name().into_string().unwrap();
        let arelle = load(&fixtures().join(format!("expected/arelle/{name}.json")));
        let sec = load(&fixtures().join(format!("expected/sec/{name}.json")));
        let document = filing.path().join(arelle["document"].as_str().unwrap());
        let report = sec_reader()
            .read(&fs::read(document).unwrap())
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(
            report.findings.is_empty(),
            "{name}: findings on a filing the SEC accepted: {:?}",
            report.findings
        );
        let checked = check(&name, &report, &arelle);
        let numeric = numeric_facts(&report);
        compare(
            &name,
            "Arelle",
            "numeric",
            &numeric,
            &reference_numeric_facts(&arelle),
        );
        compare(
            &name,
            "the SEC",
            "numeric",
            &numeric,
            &reference_numeric_facts(&sec),
        );
        let text = text_facts(&report, false);
        compare(
            &name,
            "Arelle",
            "text",
            &text,
            &reference_text_facts(&arelle, false),
        );
        compare(
            &name,
            "the SEC",
            "text",
            &text_facts(&report, true),
            &reference_text_facts(&sec, true),
        );
        eprintln!(
            "{name}: {} contexts, {} units, {checked} fact contexts checked, {} numeric and {} text facts match, {} warnings",
            report.contexts.len(),
            report.units.len(),
            numeric.len(),
            text.len(),
            report.warnings.len()
        );
    }
}
