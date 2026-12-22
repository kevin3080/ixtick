//! Checks a filing made to break each rule of XBRL Dimensions 1.0 over contexts and
//! facts. Arelle reports the same findings for `tests/data/dimensions`, and no other,
//! with `arelleCmdLine --file r.htm --validate`.
#![allow(clippy::unwrap_used, reason = "a test fails loudly on purpose")]

use std::collections::HashMap;

use ixtick_core::{Rule, Validator, load_taxonomy, read_inline};

#[test]
fn contexts_and_facts_are_checked_against_the_dimensions_of_the_taxonomy() {
    let report = read_inline(include_bytes!("data/dimensions/r.htm")).unwrap();
    let schema = include_bytes!("data/dimensions/t.xsd").to_vec();
    let source = HashMap::from([("file:///filing/t.xsd".to_owned(), schema)]);
    let taxonomy = load_taxonomy(&report, "file:///filing/r.htm", &source).unwrap();
    let mut findings: Vec<(String, String)> = Validator::new()
        .validate(&report, &taxonomy)
        .unwrap()
        .into_iter()
        .map(|finding| {
            let subject = finding
                .message
                .split_whitespace()
                .take(4)
                .collect::<Vec<_>>()
                .join(" ");
            (finding.rule.to_string(), subject)
        })
        .collect();
    findings.sort();
    let invalid = |subject: &'static str| (Rule::PrimaryItemDimensionallyInvalid, subject);
    let mut expected: Vec<(String, String)> = [
        (
            Rule::DefaultValueUsedInInstance,
            "context default gives t:RegionAxis",
        ),
        (
            Rule::ExplicitMemberNotExplicitDimension,
            "context other gives t:Other",
        ),
        (
            Rule::ExplicitMemberNotExplicitDimension,
            "context product gives t:ProductAxis",
        ),
        (
            Rule::ExplicitMemberUndefinedQName,
            "context pluto gives t:RegionAxis",
        ),
        (
            Rule::RepeatedDimensionInInstance,
            "context both gives dimension",
        ),
        (
            Rule::RepeatedDimensionInInstance,
            "context twice gives dimension",
        ),
        (
            Rule::TypedMemberNotTypedDimension,
            "context typed gives t:RegionAxis",
        ),
        invalid("t:Sales in context mars"),
        invalid("t:Sales in context other"),
        invalid("t:Sales in context pluto"),
        invalid("t:Sales in context product"),
        invalid("t:Sales in context typed"),
        // Inherited from t:Sales, through their domain-member relationship.
        invalid("t:SalesOfGoods in context mars"),
    ]
    .into_iter()
    .map(|(rule, subject)| (rule.to_string(), subject.to_owned()))
    .collect();
    expected.sort();
    assert_eq!(findings, expected);
}
