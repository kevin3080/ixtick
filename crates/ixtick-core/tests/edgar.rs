//! Compares reports read from the local EDGAR fixtures with the Arelle and SEC
//! references. Fixtures are never committed; see `fixtures/README.md` to generate them.
#![cfg(feature = "sec")]
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use ixtick_core::{Context, Dimension, Fact, FactValue, Period, QName, Report, Unit};
use serde_json::{Map, Value, json};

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

fn compare_numeric_facts(
    name: &str,
    source: &str,
    report: &Report,
    reference: &Map<String, Value>,
) {
    let actual = numeric_facts(report);
    let expected = reference_numeric_facts(reference);
    let unexpected = missing(&actual, &expected);
    let absent = missing(&expected, &actual);
    assert!(
        unexpected.is_empty() && absent.is_empty(),
        "{name}: numeric facts differ from {source}\n\
         only in ixtick ({}):\n  {}\nonly in {source} ({}):\n  {}",
        unexpected.len(),
        unexpected
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n  "),
        absent.len(),
        absent
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n  "),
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
        let report = ixtick_core::read_inline(&fs::read(document).unwrap())
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let checked = check(&name, &report, &arelle);
        compare_numeric_facts(&name, "Arelle", &report, &arelle);
        compare_numeric_facts(&name, "the SEC", &report, &sec);
        eprintln!(
            "{name}: {} contexts, {} units, {checked} fact contexts checked, {} numeric facts match, {} warnings",
            report.contexts.len(),
            report.units.len(),
            numeric_facts(&report).len(),
            report.warnings.len()
        );
    }
}
