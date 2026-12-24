//! Compares ESEF reports, read from the local fixtures, with the Arelle references.
//! Fixtures are never committed; see `fixtures/README.md` to generate them.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails loudly on purpose"
)]

use std::{fs, path::Path, thread};

use ixtick_core::{
    DocumentSet, DocumentSource, Profile, Report, ReportPackage, Rule, Taxonomy, TaxonomyLoader,
    TaxonomyPackage,
};
use serde_json::{Map, Value};

#[allow(dead_code, reason = "each test binary uses part of the shared helpers")]
mod reference;

use reference::{
    TextLike, check, compare, fixtures, load, numeric_facts, reference_numeric_facts,
    reference_text_facts, text_facts,
};

/// Reads the only report of a package.
fn read(package: &ReportPackage) -> (Report, String) {
    let [report] = package.reports() else {
        panic!("{} reports", package.reports().len());
    };
    let documents: Vec<(&String, Vec<u8>)> = report
        .inline_documents()
        .unwrap()
        .iter()
        .map(|url| (url, package.document(url).unwrap().unwrap()))
        .collect();
    let set = documents
        .iter()
        .fold(DocumentSet::new(), |set, (url, bytes)| {
            set.with_document(url.as_str(), bytes)
        });
    let read = Profile::generic().reader().read_document_set(&set).unwrap();
    (read, documents[0].0.clone())
}

/// The whole taxonomy of a report, from its package and the standard ones.
fn taxonomy(
    package: &ReportPackage,
    standard: &[TaxonomyPackage],
    report: &Report,
    url: &str,
) -> Taxonomy {
    let mut sources: Vec<&dyn DocumentSource> = vec![package];
    sources.extend(
        standard
            .iter()
            .map(|package| package as &dyn DocumentSource),
    );
    TaxonomyLoader::new(sources.as_slice())
        .complete()
        .load(&report.schema_refs, url)
        .unwrap()
}

fn compare_report(entry: &Value, folder: &Path, standard: &[TaxonomyPackage]) {
    let name = entry["name"].as_str().unwrap();
    let file = entry["file"].as_str().unwrap();
    let arelle = load(&fixtures().join(format!("expected/arelle-esef/{name}.json")));
    let archive = fs::read(folder.join(file)).unwrap();
    let package = ReportPackage::read(&format!("file:///{file}"), archive)
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    let (report, url) = read(&package);
    let checked = check(name, &report, &arelle);
    let numeric = numeric_facts(&report);
    let expected = reference_numeric_facts(&arelle);
    compare(name, "Arelle", "numeric", &numeric, &expected);
    let text = text_facts(&report, TextLike::Exact);
    let expected = reference_text_facts(&arelle, TextLike::Exact);
    compare(name, "Arelle", "text", &text, &expected);
    let taxonomy = taxonomy(&package, standard, &report, &url);
    let unresolved: Vec<_> = taxonomy
        .findings
        .iter()
        .filter(|finding| finding.rule == Rule::LocatorOutsideTaxonomy)
        .collect();
    assert!(unresolved.is_empty(), "{name}: {unresolved:?}");
    eprintln!(
        "{name}: {checked} fact contexts checked, {} numeric and {} text facts match",
        numeric.len(),
        text.len()
    );
}

#[test]
fn reports_match_the_arelle_references() {
    let folder = fixtures().join("esef");
    if !folder.exists() {
        eprintln!("skipped: no fixtures in {}", folder.display());
        return;
    }
    let manifest: Map<String, Value> = load(&folder.join("manifest.json"));
    let standard: Vec<TaxonomyPackage> = manifest["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|package| {
            let path = folder.join(package["file"].as_str().unwrap());
            TaxonomyPackage::read(fs::read(path).unwrap()).unwrap()
        })
        .collect();
    thread::scope(|scope| {
        for entry in manifest["reports"].as_array().unwrap() {
            scope.spawn(|| compare_report(entry, &folder, &standard));
        }
    });
}
