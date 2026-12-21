//! Compares the taxonomies loaded from the local EDGAR fixtures with the Arelle
//! references: the concepts each filing declares, and the arcs and labels of its
//! linkbases. Fixtures are never committed; see `fixtures/README.md`.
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
    Balance, Concept, ConceptArc, Label, PeriodType, QName, Taxonomy,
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

#[test]
fn edgar_taxonomies_match_the_arelle_references() {
    let edgar = fixtures().join("edgar");
    let Ok(manifest) = fs::read_to_string(edgar.join("manifest.json")) else {
        eprintln!("skipped: no fixtures in {}", edgar.display());
        return;
    };
    let manifest: Value = serde_json::from_str(&manifest).unwrap();
    for filing in manifest.as_array().unwrap() {
        let directory = filing["directory"].as_str().unwrap();
        let path = edgar
            .join(directory)
            .join(filing["primary_document"].as_str().unwrap())
            .canonicalize()
            .unwrap();
        let report = ixtick_core::read_inline(&fs::read(&path).unwrap()).unwrap();
        let url = Url::from_file_path(&path).unwrap();
        let taxonomy = ixtick_core::load_taxonomy(&report, url.as_str(), &Folder).unwrap();
        let errors: Vec<String> = taxonomy
            .findings
            .iter()
            .filter(|finding| finding.severity() == ixtick_core::Severity::Error)
            .map(ToString::to_string)
            .collect();
        assert_eq!(errors, Vec::<String>::new(), "{directory}");
        let reference = fixtures()
            .join("expected/arelle-taxonomy")
            .join(format!("{directory}.json"));
        let reference: Value =
            serde_json::from_str(&fs::read_to_string(reference).unwrap()).unwrap();
        compare(directory, &taxonomy, &reference);
        eprintln!(
            "{directory}: {} concepts, {} arcs and {} labels match Arelle",
            taxonomy.concepts.len(),
            taxonomy.arcs.len(),
            taxonomy.labels.len()
        );
    }
}
