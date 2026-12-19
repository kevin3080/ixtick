//! Compares contexts and units read from the local EDGAR fixtures with the Arelle
//! reference. Fixtures are never committed; see `fixtures/README.md` to generate them.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use ixtick_core::{Context, Dimension, Period, QName, Report, Unit};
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

#[test]
fn contexts_and_units_match_the_arelle_reference() {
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
        let reference_path = fixtures().join(format!("expected/arelle/{name}.json"));
        let reference: Map<String, Value> =
            serde_json::from_slice(&fs::read(reference_path).unwrap()).unwrap();
        let document = filing.path().join(reference["document"].as_str().unwrap());
        let report = ixtick_core::inline::read(&fs::read(document).unwrap())
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let checked = check(&name, &report, &reference);
        eprintln!(
            "{name}: {} contexts, {} units, {checked} facts checked, {} warnings",
            report.contexts.len(),
            report.units.len(),
            report.warnings.len()
        );
    }
}
