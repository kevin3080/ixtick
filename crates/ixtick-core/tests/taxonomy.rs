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
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use ixtick_core::{
    Balance, CalculationMode, Concept, ConceptArc, Finding, Label, Limits, PeriodType, QName,
    Report, Rule, Taxonomy, Validator,
    dts::{DocumentSource, SourceError, TaxonomyLoader, TaxonomyPackage},
};
use serde_json::{Value, json};
use url::Url;

/// The reader of SEC filings, which use the `ixt-sec` transformations.
fn sec_reader() -> ixtick_core::Reader {
    ixtick_core::Profile::named("sec").unwrap().reader()
}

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
            let path = primary_document(directory);
            let report = sec_reader().read(&fs::read(&path).unwrap()).unwrap();
            let url = Url::from_file_path(&path).unwrap();
            let taxonomy = ixtick_core::load_taxonomy(&report, url.as_str(), &Folder).unwrap();
            (directory.to_owned(), report, taxonomy)
        })
        .collect()
}

/// The path of the primary document of the filing in `directory`.
fn primary_document(directory: &str) -> PathBuf {
    let edgar = fixtures().join("edgar");
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(edgar.join("manifest.json")).unwrap()).unwrap();
    let filing = manifest
        .as_array()
        .unwrap()
        .iter()
        .find(|filing| filing["directory"] == directory)
        .unwrap();
    edgar
        .join(directory)
        .join(filing["primary_document"].as_str().unwrap())
        .canonicalize()
        .unwrap()
}

/// The filings whose packages are in `fixtures/packages`, with their taxonomy loaded
/// from their folder and those packages.
fn packaged_filings() -> Vec<(String, Report, Taxonomy)> {
    let folder = fixtures().join("packages");
    let Ok(manifest) = fs::read_to_string(folder.join("manifest.json")) else {
        eprintln!("skipped: no packages in {}", folder.display());
        return Vec::new();
    };
    let manifest: Value = serde_json::from_str(&manifest).unwrap();
    filings()
        .into_iter()
        .map(|(directory, report, _)| {
            let packages: Vec<TaxonomyPackage> = manifest
                .as_array()
                .unwrap()
                .iter()
                .filter(|package| {
                    package["filings"]
                        .as_array()
                        .unwrap()
                        .contains(&json!(directory))
                })
                .map(|package| {
                    let path = folder.join(package["file"].as_str().unwrap());
                    TaxonomyPackage::read(fs::read(path).unwrap()).unwrap()
                })
                .collect();
            let mut sources: Vec<&dyn DocumentSource> = vec![&Folder];
            sources.extend(
                packages
                    .iter()
                    .map(|package| package as &dyn DocumentSource),
            );
            let path = primary_document(&directory);
            let url = Url::from_file_path(&path).unwrap();
            let taxonomy =
                ixtick_core::load_taxonomy(&report, url.as_str(), sources.as_slice()).unwrap();
            (directory, report, taxonomy)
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
        let found = compare_labels(&directory, &taxonomy, false);
        eprintln!("{directory}: the labels of {found} concepts match Arelle");
    }
}

#[test]
fn edgar_packages_resolve_every_name_and_label() {
    for (directory, report, taxonomy) in packaged_filings() {
        let convention: Vec<String> = taxonomy.findings.iter().map(ToString::to_string).collect();
        assert_eq!(convention, Vec::<String>::new(), "{directory}");
        // XBRL International publishes no package of its own schemas.
        let missing: Vec<&String> = taxonomy
            .missing
            .iter()
            .filter(|url| !url.contains("://www.xbrl.org/"))
            .collect();
        assert_eq!(missing, Vec::<&String>::new(), "{directory}");
        let known: HashSet<&QName> = taxonomy
            .concepts
            .iter()
            .map(|concept| &concept.name)
            .collect();
        let unknown: Vec<String> = report
            .facts
            .iter()
            .map(|fact| &fact.concept)
            .filter(|concept| !known.contains(concept))
            .map(ToString::to_string)
            .collect();
        assert_eq!(unknown, Vec::<String>::new(), "{directory}");
        let found = compare_labels(&directory, &taxonomy, true);
        let traced = compare_types(&directory, &taxonomy);
        let roles = compare_dimensions(&directory, &report, &taxonomy);
        for mode in [CalculationMode::Calc11, CalculationMode::Xbrl21] {
            let findings: Vec<String> = Validator::new()
                .with_calculations(mode)
                .validate(&report, &taxonomy)
                .unwrap()
                .iter()
                .filter(|finding| {
                    !matches!(
                        finding.rule,
                        Rule::InconsistentCalculation | Rule::CalculationInconsistency
                    )
                })
                .map(ToString::to_string)
                .collect();
            assert_eq!(findings, Vec::<String>::new(), "{directory} {mode:?}");
        }
        eprintln!(
            "{directory}: {} concepts in {} documents; the labels of {found} names, the types \
             of {traced} concepts and the dimensional validity in {roles} roles match Arelle",
            taxonomy.concepts.len(),
            taxonomy.documents.len()
        );
    }
}

fn from_clark(name: &Value) -> QName {
    let (namespace, local) = name
        .as_str()
        .unwrap()
        .strip_prefix('{')
        .unwrap()
        .split_once('}')
        .unwrap();
    QName::new(namespace, local)
}

/// Compares what the taxonomy tells of the type of every concept the facts use or a
/// calculation arc joins with Arelle, and returns how many types it traces. Only
/// types of XBRL International, which publishes no package, may stay unknown.
fn compare_types(directory: &str, taxonomy: &Taxonomy) -> usize {
    let derivations = taxonomy.derivations();
    let mut traced = 0;
    for row in reference("arelle-concepts", directory).as_array().unwrap() {
        let name = from_clark(&row[0]);
        let data_type = taxonomy.concept(&name).unwrap().data_type.as_ref().unwrap();
        assert_eq!(from_clark(&row[1]), *data_type, "{directory} {name}");
        let Some(derivation) = derivations.of(data_type) else {
            assert!(
                ["http://www.xbrl.org/", "http://xbrl.org/"]
                    .iter()
                    .any(|host| data_type.namespace().starts_with(host)),
                "{directory} {name}: {data_type} is not traced"
            );
            continue;
        };
        let ours = json!([
            derivation.item_type,
            derivation.xsd_type,
            derivation.is_numeric(),
            derivation.is_decimal(),
            derivation.is_monetary(),
            derivation.is_shares(),
        ]);
        assert_eq!(
            ours,
            json!(row.as_array().unwrap().get(2..).unwrap()),
            "{directory} {name}"
        );
        traced += 1;
    }
    traced
}

/// Compares, for every concept and context the facts use, each role where the
/// concept has hypercubes and whether the context meets them with Arelle, and returns
/// how many there are.
fn compare_dimensions(directory: &str, report: &Report, taxonomy: &Taxonomy) -> usize {
    let hypercubes = taxonomy.hypercubes(&Limits::default()).unwrap();
    let mut seen = HashSet::new();
    let mut ours = Vec::new();
    for fact in &report.facts {
        let context = report.context(&fact.context_ref).unwrap();
        if !seen.insert((&fact.concept, &context.id)) {
            continue;
        }
        for (role, valid) in hypercubes.roles(&fact.concept, context).unwrap() {
            let row = json!([clark(&fact.concept), context.id, role, valid]);
            ours.push(row.to_string());
        }
    }
    let expected: Vec<String> = reference("arelle-dimensions", directory)
        .as_array()
        .unwrap()
        .iter()
        .map(ToString::to_string)
        .collect();
    let ours = sorted(ours);
    assert_same(directory, "dimensional roles", &ours, &sorted(expected));
    ours.len()
}

/// Compares the labels of every name the facts use with Arelle's, and returns how
/// many match. Unless `complete`, a name may lack a label when the filing's own
/// linkbases give it no standard one.
fn compare_labels(directory: &str, taxonomy: &Taxonomy, complete: bool) -> usize {
    let labeler = taxonomy.labeler(Some("en-US"));
    let mut found = 0;
    let mut differences = Vec::new();
    for row in reference("arelle-labels", directory).as_array().unwrap() {
        let name = from_clark(&row[0]);
        let standard = row[1].as_str();
        let terse = row[2].as_str().or(standard);
        let Some(ours) = labeler.text(&name, None) else {
            // The standard labels of the taxonomies Arelle loads are not in the folder.
            let local = taxonomy.labels_of(&name);
            assert!(
                !complete
                    && local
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
    found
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
                .validate(&report, &taxonomy)
                .unwrap();
            // Without the standard packages, the facts of their namespaces are left
            // unchecked, which is no calculation finding.
            let actual = sorted(
                findings
                    .iter()
                    .filter(|finding| finding.rule != Rule::ConceptsNotChecked)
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

/// The findings about facts whose concept no schema declares, about namespaces left
/// unchecked, and about documents a complete taxonomy lacks.
fn undeclared<'f>(findings: impl IntoIterator<Item = &'f Finding>) -> Vec<String> {
    findings
        .into_iter()
        .filter(|finding| {
            matches!(
                finding.rule,
                Rule::UndeclaredConcept
                    | Rule::ConceptsNotChecked
                    | Rule::TaxonomyDocumentUnreadable
            )
        })
        .map(ToString::to_string)
        .collect()
}

/// Every filing folder in `fixtures/edgar`, with the path of its one Inline XBRL
/// document, and the packages `fixtures/packages/manifest.json` gives it.
fn filings_with_packages() -> Vec<(String, PathBuf, Vec<TaxonomyPackage>)> {
    let packages = fixtures().join("packages");
    let Ok(manifest) = fs::read_to_string(packages.join("manifest.json")) else {
        eprintln!("skipped: no packages in {}", packages.display());
        return Vec::new();
    };
    let manifest: Value = serde_json::from_str(&manifest).unwrap();
    let mut folders: Vec<PathBuf> = fs::read_dir(fixtures().join("edgar"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();
    folders
        .into_iter()
        .map(|folder| {
            let directory = folder.file_name().unwrap().to_str().unwrap().to_owned();
            let document = fs::read_dir(&folder)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .find(|path| path.extension().is_some_and(|extension| extension == "htm"))
                .unwrap()
                .canonicalize()
                .unwrap();
            let own: Vec<TaxonomyPackage> = manifest
                .as_array()
                .unwrap()
                .iter()
                .filter(|package| {
                    package["filings"]
                        .as_array()
                        .unwrap()
                        .contains(&json!(directory))
                })
                .map(|package| {
                    let path = packages.join(package["file"].as_str().unwrap());
                    TaxonomyPackage::read(fs::read(path).unwrap()).unwrap()
                })
                .collect();
            assert!(
                !own.is_empty(),
                "{directory} has no packages: run scripts/fetch_packages.py"
            );
            (directory, document, own)
        })
        .collect()
}

#[test]
fn edgar_facts_have_schema_definitions() {
    for (directory, path, packages) in filings_with_packages() {
        let report = sec_reader().read(&fs::read(&path).unwrap()).unwrap();
        let url = Url::from_file_path(&path).unwrap();
        // With its packages the taxonomy is whole, but for the base schemas of XBRL
        // International, and every concept is declared, as Arelle finds.
        let mut sources: Vec<&dyn DocumentSource> = vec![&Folder];
        sources.extend(
            packages
                .iter()
                .map(|package| package as &dyn DocumentSource),
        );
        let taxonomy = TaxonomyLoader::new(sources.as_slice())
            .complete()
            .load(&report.schema_refs, url.as_str())
            .unwrap();
        let findings = ixtick_core::validate(&report, &taxonomy).unwrap();
        let found = undeclared(taxonomy.findings.iter().chain(&findings));
        assert_eq!(found, Vec::<String>::new(), "{directory} with packages");
        // Without them, the facts of the standard taxonomies are left unchecked, never
        // reported as undeclared.
        let taxonomy = ixtick_core::load_taxonomy(&report, url.as_str(), &Folder).unwrap();
        let findings = ixtick_core::validate(&report, &taxonomy).unwrap();
        let found = undeclared(&findings);
        assert!(
            found
                .iter()
                .all(|finding| finding.starts_with("ConceptsNotChecked")),
            "{directory}: {found:?}"
        );
        for namespace in ["http://fasb.org/us-gaap/", "http://xbrl.sec.gov/dei/"] {
            assert!(
                found.iter().any(|finding| finding.contains(namespace)),
                "{directory}: {namespace} {found:?}"
            );
        }
    }
}
