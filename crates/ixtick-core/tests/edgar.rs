//! Compares reports read from the local EDGAR fixtures with the Arelle and SEC
//! references. Fixtures are never committed; see `fixtures/README.md` to generate them.
#![cfg(feature = "sec")]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails loudly on purpose"
)]

use std::fs;

#[allow(dead_code, reason = "each test binary uses part of the shared helpers")]
mod reference;

use reference::{
    TextLike, check, compare, fixtures, load, numeric_facts, reference_numeric_facts,
    reference_text_facts, text_facts,
};

/// The reader of SEC filings, which use the `ixt-sec` transformations.
fn sec_reader() -> ixtick_core::Reader {
    ixtick_core::Profile::named("sec").unwrap().reader()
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
        let text = text_facts(&report, TextLike::Exact);
        compare(
            &name,
            "Arelle",
            "text",
            &text,
            &reference_text_facts(&arelle, TextLike::Exact),
        );
        compare(
            &name,
            "the SEC",
            "text",
            &text_facts(&report, TextLike::Sec),
            &reference_text_facts(&sec, TextLike::Sec),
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
