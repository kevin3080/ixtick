//! Checks a filing made to break each rule between facts, calculation arcs and
//! their concepts once. Arelle reports the same findings for `tests/data/concepts`,
//! but `ix11.8.1.2:headerDisplayNone`, with
//! `arelleCmdLine --file r.htm --validate --calc c11r` (and `--calc xbrl21`).
#![allow(clippy::unwrap_used, reason = "a test fails loudly on purpose")]

use std::collections::{BTreeMap, HashMap};

use ixtick_core::{CalculationMode, Validator, load_taxonomy, read_inline};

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
