//! Runs the XBRL International Inline XBRL 1.1 conformance suite and checks the
//! outcome of every case against `expected.txt`, so a case that starts failing, or
//! starts passing, is noticed. The suite is never committed; see `fixtures/README.md`
//! to download it. Without it the test is skipped.
//!
//! `IXTICK_UPDATE_CONFORMANCE=1` rewrites `expected.txt` and the results in
//! `docs/conformance.md` instead of checking them.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "a test fails loudly on purpose"
)]

mod instance;
mod suite;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

use ixtick_core::{
    Context, Dimension, DocumentSet, FactValue, Period, QName, Reader, Report, Severity,
    TransformError,
};
use quick_xml::{
    NsReader,
    events::Event,
    name::{Namespace, ResolveResult},
};
use suite::{Case, Expected};

/// Groups that test features ixtick does not support yet, with the reason.
const OUT_OF_SCOPE: [(&str, &str); 2] = [("tuple", "tuples"), ("fraction", "ix:fraction")];
const INLINE: &str = "http://www.xbrl.org/2013/inlineXBRL";
const RESULTS: (&str, &str) = ("<!-- results:begin -->", "<!-- results:end -->");
const SUMMARY: (&str, &str) = ("<!-- conformance:begin -->", "<!-- conformance:end -->");

enum Outcome {
    Pass,
    /// A short reason shared by similar failures, and the details of this one.
    Fail {
        reason: String,
        detail: String,
    },
    OutOfScope(&'static str),
}

impl Outcome {
    fn status(&self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail { .. } => "fail",
            Self::OutOfScope(_) => "out-of-scope",
        }
    }
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn suite() -> PathBuf {
    repository().join("fixtures/conformance/inline-1.1/inlineXBRL-1.1-conformanceSuite-2020-04-08")
}

fn expected_file() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/conformance/expected.txt")
}

fn run(case: &Case) -> Outcome {
    if let Some((_, reason)) = OUT_OF_SCOPE.iter().find(|(group, _)| *group == case.group) {
        return Outcome::OutOfScope(reason);
    }
    let inputs: Vec<Vec<u8>> = case
        .inputs
        .iter()
        .map(|path| fs::read(path).unwrap())
        .collect();
    if let Some(reason) = inputs.iter().find_map(|input| unsupported_feature(input)) {
        return Outcome::OutOfScope(reason);
    }
    let read = |target: Option<&str>| {
        let reader = Reader::new(ixtick_core::Profile::generic().transforms());
        let reader = match target {
            Some(target) => reader.with_target(target),
            None => reader,
        };
        match inputs.as_slice() {
            [input] => reader.read(input),
            inputs => {
                let set = case.inputs.iter().zip(inputs).fold(
                    DocumentSet::new(),
                    |set, (path, input)| {
                        set.with_document(url::Url::from_file_path(path).unwrap().as_str(), input)
                    },
                );
                reader.read_document_set(&set)
            }
        }
    };
    match (&case.expected, read(None)) {
        (Expected::Invalid, Err(_)) => Outcome::Pass,
        (Expected::Invalid, Ok(report)) if has_errors(&report) => Outcome::Pass,
        (Expected::Invalid, Ok(_)) => Outcome::Fail {
            reason: "accepts an invalid document".to_owned(),
            detail: String::new(),
        },
        (Expected::Valid(_), Err(error)) => Outcome::Fail {
            reason: rejection(&error),
            detail: error.to_string(),
        },
        (Expected::Valid(_), Ok(report)) if has_errors(&report) => Outcome::Fail {
            reason: "reports an error on a valid document".to_owned(),
            detail: report
                .findings
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        },
        (Expected::Valid(outputs), Ok(_)) => outputs
            .iter()
            .map(|(target, output)| {
                let report = read(target.as_deref()).unwrap();
                let expected = instance::read(&fs::read(output).unwrap());
                let actual = facts(&report);
                match compare(actual.clone(), expected.facts) {
                    Outcome::Pass => compare_relationships(
                        &relationships(&report, &actual),
                        &expected.relationships,
                    ),
                    failure => failure,
                }
            })
            .find(|outcome| !matches!(outcome, Outcome::Pass))
            .unwrap_or(Outcome::Pass),
    }
}

fn has_errors(report: &Report) -> bool {
    report
        .findings
        .iter()
        .any(|finding| finding.severity() == Severity::Error)
}

/// The unsupported feature a document uses outside the groups that test it, such as
/// a fraction in a test about comments.
fn unsupported_feature(input: &[u8]) -> Option<&'static str> {
    let mut reader = NsReader::from_reader(input);
    loop {
        let (namespace, event) = reader.read_resolved_event().ok()?;
        match event {
            Event::Start(start) | Event::Empty(start)
                if matches!(namespace, ResolveResult::Bound(Namespace(INLINE))) =>
            {
                match start.local_name().as_ref() {
                    "tuple" => return Some("tuples"),
                    "fraction" => return Some("ix:fraction"),
                    _ => {}
                }
                if start.try_get_attribute("tupleRef").ok()?.is_some() {
                    return Some("tuples");
                }
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

fn compare(mut actual: Vec<instance::Fact>, mut expected: Vec<instance::Fact>) -> Outcome {
    actual.sort();
    expected.sort();
    if actual == expected {
        return Outcome::Pass;
    }
    let missing = expected.iter().find(|fact| !actual.contains(fact));
    let unexpected = actual.iter().find(|fact| !expected.contains(fact));
    let detail = match (missing, unexpected) {
        (Some(missing), Some(unexpected)) => {
            format!("expected {missing}, got {unexpected}")
        }
        (Some(missing), None) => format!("missing {missing}"),
        (None, Some(unexpected)) => format!("unexpected {unexpected}"),
        (None, None) => format!(
            "{} facts, {} expected, with duplicates",
            actual.len(),
            expected.len()
        ),
    };
    Outcome::Fail {
        reason: "extracts different facts".to_owned(),
        detail,
    }
}

fn compare_relationships(actual: &BTreeSet<String>, expected: &BTreeSet<String>) -> Outcome {
    if actual == expected {
        return Outcome::Pass;
    }
    let detail = match (
        expected.difference(actual).next(),
        actual.difference(expected).next(),
    ) {
        (Some(missing), Some(unexpected)) => format!("expected {missing}, got {unexpected}"),
        (Some(missing), None) => format!("missing {missing}"),
        (None, Some(unexpected)) => format!("unexpected {unexpected}"),
        (None, None) => String::new(),
    };
    Outcome::Fail {
        reason: "extracts different relationships".to_owned(),
        detail,
    }
}

/// The relationships of a report in the comparable form of
/// [`instance::relationship`]; `facts` are the report's facts in that form, in order.
fn relationships(report: &Report, facts: &[instance::Fact]) -> BTreeSet<String> {
    let by_id: BTreeMap<&str, String> = report
        .facts
        .iter()
        .zip(facts)
        .filter_map(|(fact, comparable)| Some((fact.id.as_deref()?, comparable.to_string())))
        .collect();
    let end = |id: &str| match report.footnote(id) {
        Some(footnote) => instance::footnote(
            &footnote.role,
            footnote.language.as_deref().unwrap_or_default(),
            footnote.title.as_deref().unwrap_or_default(),
            &footnote.content,
        ),
        None => by_id.get(id).cloned().unwrap_or_else(|| format!("#{id}")),
    };
    let mut relationships = BTreeSet::new();
    for relationship in &report.relationships {
        let order = relationship
            .order
            .map_or_else(String::new, |order| order.to_string());
        for from in &relationship.from {
            for to in &relationship.to {
                relationships.insert(instance::relationship(
                    &relationship.link_role,
                    &relationship.arcrole,
                    &order,
                    &end(from),
                    &end(to),
                ));
            }
        }
    }
    relationships
}

/// Why a valid document is rejected, without the details that differ between cases.
fn rejection(error: &ixtick_core::Error) -> String {
    match error.root() {
        ixtick_core::Error::Transform {
            source: TransformError::Unknown { name },
            ..
        } => format!(
            "transformation registry `{}` not supported",
            name.namespace()
        ),
        other => format!("rejects a valid document: {other}"),
    }
}

fn facts(report: &Report) -> Vec<instance::Fact> {
    let unit = |id: &str| {
        let unit = report.unit(id).unwrap();
        let names = |measures: &[QName]| measures.iter().map(clark).collect();
        instance::unit_text(names(&unit.numerators), names(&unit.denominators))
    };
    report
        .facts
        .iter()
        .map(|fact| {
            let context = report.context(&fact.context_ref).unwrap();
            let value = match &fact.value {
                FactValue::Nil => None,
                FactValue::Numeric(number) => Some(number.to_string()),
                FactValue::Text(text) => Some(text.clone()),
                other => panic!("unexpected value {other:?}"),
            };
            instance::Fact {
                concept: clark(&fact.concept),
                entity: format!("{} {}", context.entity.scheme, context.entity.identifier),
                period: period(context),
                dimensions: instance::dimensions(&dimensions(context)),
                unit: fact.unit_ref.as_deref().map_or_else(String::new, unit),
                decimals: fact.decimals.map_or_else(String::new, |d| d.to_string()),
                value: instance::value(value.as_deref(), fact.unit_ref.is_some()),
            }
        })
        .collect()
}

fn clark(name: &QName) -> String {
    instance::clark(name.namespace(), name.local_name())
}

fn period(context: &Context) -> String {
    match context.period {
        Period::Instant(date) => date.to_string(),
        Period::Duration { start, end } => format!("{start}/{end}"),
        Period::Forever => "forever".to_owned(),
    }
}

fn dimensions(context: &Context) -> BTreeMap<String, String> {
    context
        .entity
        .segment
        .iter()
        .chain(&context.scenario)
        .map(|dimension| match dimension {
            Dimension::Explicit { dimension, member } => (clark(dimension), clark(member)),
            Dimension::Typed { dimension, value } => (clark(dimension), value.clone()),
        })
        .collect()
}

#[test]
fn conformance_suite() {
    let suite = suite();
    if !suite.join("index.xml").exists() {
        eprintln!("skipped: no conformance suite in {}", suite.display());
        return;
    }
    let results: Vec<(Case, Outcome)> = suite::cases(&suite)
        .into_iter()
        .map(|case| {
            let outcome = run(&case);
            (case, outcome)
        })
        .collect();
    let mut lines = String::new();
    for (case, outcome) in &results {
        writeln!(lines, "{} {}", outcome.status(), case.name).unwrap();
        if let Outcome::Fail { reason, detail } = outcome {
            eprintln!("{}: {reason}\n    {detail}", case.name);
        }
    }
    if std::env::var_os("IXTICK_UPDATE_CONFORMANCE").is_some() {
        fs::write(expected_file(), &lines).unwrap();
        write_docs(&results);
        return;
    }
    let expected = fs::read_to_string(expected_file()).unwrap_or_default();
    let changes: Vec<String> = expected
        .lines()
        .zip(lines.lines())
        .filter(|(before, now)| before != now)
        .map(|(before, now)| format!("was `{before}`, now `{now}`"))
        .collect();
    assert!(
        changes.is_empty() && expected.lines().count() == lines.lines().count(),
        "conformance results changed; review them and run with IXTICK_UPDATE_CONFORMANCE=1 \
         to record them:\n{}",
        changes.join("\n")
    );
}

#[derive(Default)]
struct Tally {
    pass: usize,
    fail: usize,
    out_of_scope: usize,
}

fn write_docs(results: &[(Case, Outcome)]) {
    let mut groups: BTreeMap<&str, Tally> = BTreeMap::new();
    let mut failures: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    let mut unsupported: BTreeMap<&str, usize> = BTreeMap::new();
    for (case, outcome) in results {
        let tally = groups.entry(case.group.as_str()).or_default();
        match outcome {
            Outcome::Pass => tally.pass += 1,
            Outcome::Fail { reason, .. } => {
                tally.fail += 1;
                failures.entry(reason.clone()).or_default().push(&case.name);
            }
            Outcome::OutOfScope(reason) => {
                tally.out_of_scope += 1;
                *unsupported.entry(reason).or_default() += 1;
            }
        }
    }
    let total = |field: fn(&Tally) -> usize| groups.values().map(field).sum::<usize>();
    let (pass, fail, out) = (
        total(|t| t.pass),
        total(|t| t.fail),
        total(|t| t.out_of_scope),
    );
    let summary = format!(
        "ixtick passes **{pass} of the {} cases** in scope ({} %). Another {out} cases \
         test features ixtick does not support yet.",
        pass + fail,
        percent(pass, pass + fail)
    );
    let mut section = format!("{summary}\n\n");
    write!(
        section,
        "```mermaid\npie showData title All {} cases\n    \"Pass\" : {pass}\n    \"Fail\" : {fail}\n    \"Out of scope\" : {out}\n```\n\n",
        results.len()
    )
    .unwrap();
    section.push_str("| Group | Pass | Fail | Out of scope | Pass rate in scope |\n");
    section.push_str("| --- | ---: | ---: | ---: | ---: |\n");
    for (group, tally) in &groups {
        let in_scope = tally.pass + tally.fail;
        let rate = if in_scope == 0 {
            "–".to_owned()
        } else {
            format!("{} %", percent(tally.pass, in_scope))
        };
        writeln!(
            section,
            "| `{group}` | {} | {} | {} | {rate} |",
            tally.pass, tally.fail, tally.out_of_scope
        )
        .unwrap();
    }
    section.push_str("\n### Out of scope\n\n");
    for (reason, count) in &unsupported {
        writeln!(section, "- {reason}: {count} cases").unwrap();
    }
    section.push_str("\n### Failures\n\n");
    for (reason, cases) in &failures {
        writeln!(
            section,
            "- {} ({}): {}",
            reason,
            cases.len(),
            code_list(cases)
        )
        .unwrap();
    }
    replace_between(&repository().join("docs/conformance.md"), RESULTS, &section);
    replace_between(
        &repository().join("README.md"),
        SUMMARY,
        &format!("{summary}\n"),
    );
}

/// Replaces the text between a pair of markers, which stay in place.
fn replace_between(path: &Path, (begin_marker, end_marker): (&str, &str), content: &str) {
    let text = fs::read_to_string(path).unwrap();
    let begin = text.find(begin_marker).unwrap() + begin_marker.len();
    let end = text.find(end_marker).unwrap();
    fs::write(
        path,
        format!("{}\n\n{content}\n{}", &text[..begin], &text[end..]),
    )
    .unwrap();
}

fn code_list(cases: &[&str]) -> String {
    cases
        .iter()
        .map(|case| format!("`{case}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `part` as a whole percentage of `whole`, rounded to the nearest unit.
fn percent(part: usize, whole: usize) -> usize {
    (200 * part + whole) / (2 * whole)
}
