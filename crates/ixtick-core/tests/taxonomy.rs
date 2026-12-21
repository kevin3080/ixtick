//! Compares the taxonomies loaded from the local EDGAR fixtures with the Arelle
//! references: the concepts each filing declares, the arcs and labels of its
//! linkbases, and the findings of its calculations. Fixtures are never committed; see
//! `fixtures/README.md`.
#![cfg(feature = "sec")]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly on purpose"
)]

use std::{
    fs,
    path::{Path, PathBuf},
};

use ixtick_core::{
    Balance, CalculationMode, Concept, ConceptArc, Finding, Label, PeriodType, QName, Report, Rule,
    Taxonomy, Validator,
    dts::{DocumentSource, SourceError},
};
use serde_json::{Value, json};
use url::Url;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// The files of one folder, as the CLI supplies them.
struct Folder;

impl DocumentSource for Folder {
    fn document(&self, url: &str) -> Result<Option<Vec<u8>>, SourceError> {
        let Ok(path) = Url::parse(url).unwrap().to_file_path() else {
            return Ok(None);
        };
        fs::read(path)
            .map(Some)
            .map_err(|error| SourceError::new(error.to_string()))
    }
}

fn clark(name: &QName) -> String {
    format!("{{{}}}{}", name.namespace(), name.local_name())
}

fn concept(concept: &Concept) -> Value {
    json!({
        "name": clark(&concept.name),
        "id": concept.id,
        "type": concept.data_type.as_ref().map(clark),
        "substitution_group": concept.substitution_group.as_ref().map(clark),
        "period_type": concept.period_type.map(|period_type| match period_type {
            PeriodType::Instant => "instant",
            PeriodType::Duration => "duration",
        }),
        "balance": concept.balance.map(|balance| match balance {
            Balance::Debit => "debit",
            Balance::Credit => "credit",
        }),
        "abstract": concept.is_abstract,
        "nillable": concept.nillable,
    })
}

fn arc(arc: &ConceptArc) -> String {
    format!(
        "{} {} {} {} order={} weight={} preferred={}",
        arc.link_role,
        arc.arcrole,
        clark(&arc.from),
        clark(&arc.to),
        arc.order.normalize(),
        arc.weight
            .map_or_else(String::new, |weight| weight.normalize().to_string()),
        arc.preferred_label.as_deref().unwrap_or_default()
    )
}

fn label(label: &Label) -> String {
    json!([
        clark(&label.concept),
        label.role,
        label.language,
        label.text
    ])
    .to_string()
}

fn sorted<T: Ord>(mut items: Vec<T>) -> Vec<T> {
    items.sort();
    items
}

fn assert_same(directory: &str, kind: &str, actual: &[String], expected: &[String]) {
    let missing: Vec<&String> = expected
        .iter()
        .filter(|line| !actual.contains(line))
        .take(3)
        .collect();
    let unexpected: Vec<&String> = actual
        .iter()
        .filter(|line| !expected.contains(line))
        .take(3)
        .collect();
    assert!(
        actual == expected,
        "{directory}: {} {kind}, {} expected; missing {missing:#?}; unexpected {unexpected:#?}",
        actual.len(),
        expected.len()
    );
}

fn compare(directory: &str, taxonomy: &Taxonomy, reference: &Value) {
    let concepts = sorted(
        taxonomy
            .concepts
            .iter()
            .map(|c| concept(c).to_string())
            .collect(),
    );
    let expected = |key: &str, line: fn(&Value) -> String| -> Vec<String> {
        sorted(
            reference[key]
                .as_array()
                .unwrap()
                .iter()
                .map(line)
                .collect(),
        )
    };
    assert_same(
        directory,
        "concepts",
        &concepts,
        &expected("concepts", Value::to_string),
    );
    let arcs = sorted(
        taxonomy
            .arcs
            .iter()
            .filter(|arc| !arc.prohibited)
            .map(arc)
            .collect(),
    );
    let text = |line: &Value| line.as_str().unwrap().to_owned();
    assert_same(directory, "arcs", &arcs, &expected("arcs", text));
    let labels = sorted(taxonomy.labels.iter().map(label).collect());
    let labels_expected: Vec<String> = expected("labels", text)
        .iter()
        .map(|line| serde_json::from_str::<Value>(line).unwrap().to_string())
        .collect();
    assert_same(directory, "labels", &labels, &sorted(labels_expected));
}

/// Each filing of the manifest, read with its taxonomy loaded from its folder.
fn filings() -> Vec<(String, Report, Taxonomy)> {
    let edgar = fixtures().join("edgar");
    let Ok(manifest) = fs::read_to_string(edgar.join("manifest.json")) else {
        eprintln!("skipped: no fixtures in {}", edgar.display());
        return Vec::new();
    };
    let manifest: Value = serde_json::from_str(&manifest).unwrap();
    manifest
        .as_array()
        .unwrap()
        .iter()
        .map(|filing| {
            let directory = filing["directory"].as_str().unwrap();
            let path = edgar
                .join(directory)
                .join(filing["primary_document"].as_str().unwrap())
                .canonicalize()
                .unwrap();
            let report = ixtick_core::read_inline(&fs::read(&path).unwrap()).unwrap();
            let url = Url::from_file_path(&path).unwrap();
            let taxonomy = ixtick_core::load_taxonomy(&report, url.as_str(), &Folder).unwrap();
            (directory.to_owned(), report, taxonomy)
        })
        .collect()
}

fn reference(folder: &str, directory: &str) -> Value {
    let path = fixtures()
        .join("expected")
        .join(folder)
        .join(format!("{directory}.json"));
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn edgar_taxonomies_match_the_arelle_references() {
    for (directory, _, taxonomy) in filings() {
        let errors: Vec<String> = taxonomy
            .findings
            .iter()
            .filter(|finding| finding.severity() == ixtick_core::Severity::Error)
            .map(ToString::to_string)
            .collect();
        assert_eq!(errors, Vec::<String>::new(), "{directory}");
        compare(
            &directory,
            &taxonomy,
            &reference("arelle-taxonomy", &directory),
        );
        eprintln!(
            "{directory}: {} concepts, {} arcs and {} labels match Arelle",
            taxonomy.concepts.len(),
            taxonomy.arcs.len(),
            taxonomy.labels.len()
        );
    }
}

#[test]
fn edgar_labels_match_the_arelle_references() {
    for (directory, _, taxonomy) in filings() {
        let labeler = taxonomy.labeler(Some("en-US"));
        let mut found = 0;
        let mut differences = Vec::new();
        for row in reference("arelle-labels", &directory).as_array().unwrap() {
            let (namespace, local) = row[0]
                .as_str()
                .unwrap()
                .strip_prefix('{')
                .unwrap()
                .split_once('}')
                .unwrap();
            let name = QName::new(namespace, local);
            let standard = row[1].as_str();
            let terse = row[2].as_str().or(standard);
            let Some(ours) = labeler.text(&name, None) else {
                // The standard labels of the taxonomies Arelle loads are not in the folder.
                let local = taxonomy.labels_of(&name);
                assert!(
                    local
                        .into_iter()
                        .all(|label| label.role != Label::STANDARD_ROLE),
                    "{directory} {name}"
                );
                continue;
            };
            found += 1;
            let ours_terse = labeler.text(&name, Some(Label::TERSE_ROLE));
            if (Some(ours), ours_terse) != (standard, terse) {
                differences.push(format!(
                    "{name}: {ours:?} {ours_terse:?} != {standard:?} {terse:?}"
                ));
            }
        }
        assert_eq!(differences, Vec::<String>::new(), "{directory}");
        eprintln!("{directory}: the labels of {found} concepts match Arelle");
    }
}

/// A calculation finding as `code concept context unit`: the fact a finding points
/// to identifies it, the link role aside, so a total inconsistent in two link roles
/// counts twice.
fn calculation(report: &Report, finding: &Finding) -> String {
    let fact = report
        .facts
        .iter()
        .find(|fact| fact.inline.as_ref().map(|inline| inline.offset) == finding.position)
        .unwrap();
    let unit = match finding.rule {
        Rule::ExcessDigits => "",
        _ => fact.unit_ref.as_deref().unwrap_or_default(),
    };
    format!(
        "{} {} {} {unit}",
        finding.rule.code(),
        clark(&fact.concept),
        fact.context_ref
    )
}

#[test]
fn edgar_calculations_match_the_arelle_references() {
    let modes = [
        (CalculationMode::Calc11, "arelle-calculations"),
        (CalculationMode::Xbrl21, "arelle-calculations-xbrl21"),
    ];
    for (directory, report, taxonomy) in filings() {
        for (mode, folder) in modes {
            let findings = Validator::new()
                .with_calculations(mode)
                .validate(&report, &taxonomy);
            let actual = sorted(
                findings
                    .iter()
                    .map(|finding| calculation(&report, finding))
                    .collect(),
            );
            let expected = sorted(
                reference(folder, &directory)
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|row| {
                        let part = |index: usize| row[index].as_str().unwrap_or_default();
                        format!("{} {} {} {}", part(0), part(1), part(3), part(4))
                    })
                    .collect(),
            );
            let kind = format!("{mode:?} calculation findings");
            assert_same(&directory, &kind, &actual, &expected);
            eprintln!("{directory}: {} {kind} match Arelle", actual.len());
        }
    }
}
