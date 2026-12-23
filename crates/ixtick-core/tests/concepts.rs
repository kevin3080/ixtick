//! Checks a filing made to break each rule between facts, calculation arcs and
//! their concepts once. Arelle reports the same findings for `tests/data/concepts`,
//! but `ix11.8.1.2:headerDisplayNone`, with
//! `arelleCmdLine --file r.htm --validate --calc c11r` (and `--calc xbrl21`).
#![allow(clippy::unwrap_used, reason = "a test fails loudly on purpose")]

use std::collections::{BTreeMap, HashMap};

use ixtick_core::{CalculationMode, Rule, Validator, load_taxonomy, read_inline};

fn rules(mode: CalculationMode) -> BTreeMap<String, usize> {
    let report = read_inline(include_bytes!("data/concepts/r.htm")).unwrap();
    let schema = include_bytes!("data/concepts/t.xsd").to_vec();
    let source = HashMap::from([("file:///filing/t.xsd".to_owned(), schema)]);
    let taxonomy = load_taxonomy(&report, "file:///filing/r.htm", &source).unwrap();
    let mut rules = BTreeMap::new();
    for finding in Validator::new()
        .with_calculations(mode)
        .validate(&report, &taxonomy)
        .unwrap()
    {
        *rules.entry(finding.rule.to_string()).or_default() += 1;
    }
    rules
}

#[test]
fn facts_and_calculation_arcs_are_checked_against_their_concepts() {
    let mut expected = BTreeMap::from([
        ("xbrl.4.7.2:contextPeriodType".to_owned(), 2),
        (
            "xbrl.4.8.2:monetaryFactUnit-notMonetaryMeasure".to_owned(),
            2,
        ),
        ("xbrl.4.8.2:monetaryFactUnit-notSingleMeasure".to_owned(), 1),
        ("xbrl.4.8.2:sharesFactUnit-notSharesMeasure".to_owned(), 1),
        ("xbrl.4.8.2:sharesFactUnit-notSingleMeasure".to_owned(), 1),
        (
            "xbrl.5.1.1.2:balanceCalcWeightIllegalNegative".to_owned(),
            1,
        ),
        (
            "xbrl.5.1.1.2:balanceCalcWeightIllegalPositive".to_owned(),
            1,
        ),
        ("xbrl.5.2.5.2.1:zeroWeight".to_owned(), 1),
        ("xbrl.5.2.5.2:nonNumericCalc".to_owned(), 1),
    ]);
    assert_eq!(rules(CalculationMode::Xbrl21), expected);
    // Calculation 1.1 also requires decimal concepts: the float and the string.
    expected.insert("calc11e:nonDecimalItemNode".to_owned(), 2);
    assert_eq!(rules(CalculationMode::Calc11), expected);
}

#[test]
fn facts_of_a_namespace_no_schema_declares_are_reported() {
    let document = String::from_utf8(include_bytes!("data/concepts/r.htm").to_vec()).unwrap();
    let namespaces = document.find("xmlns:").unwrap();
    let (head, tail) = document.split_at(namespaces);
    let document = format!(r#"{head}xmlns:other="urn:other" {tail}"#);
    let fact = r#"<ix:nonNumeric name="other:Thing" contextRef="end">x</ix:nonNumeric>"#;
    let document = document.replacen("</ix:header>", &format!("</ix:header>{fact}"), 1);
    let report = read_inline(document.as_bytes()).unwrap();
    let schema = include_bytes!("data/concepts/t.xsd").to_vec();
    let source = HashMap::from([("file:///filing/t.xsd".to_owned(), schema)]);
    let taxonomy = load_taxonomy(&report, "file:///filing/r.htm", &source).unwrap();
    // The base schema of XBRL is not supplied, but it does not declare urn:other.
    assert_eq!(
        taxonomy.missing,
        ["http://www.xbrl.org/2003/xbrl-instance-2003-12-31.xsd"]
    );
    assert!(
        !taxonomy
            .missing_namespaces
            .values()
            .any(|namespace| namespace == "urn:other")
    );
    let undeclared: Vec<String> = Validator::new()
        .validate(&report, &taxonomy)
        .unwrap()
        .into_iter()
        .filter(|finding| finding.rule == Rule::UndeclaredConcept)
        .map(|finding| finding.message)
        .collect();
    assert_eq!(
        undeclared,
        [
            "fact other:Thing has no schema definition: no schema of the taxonomy declares its concept"
        ]
    );
}
