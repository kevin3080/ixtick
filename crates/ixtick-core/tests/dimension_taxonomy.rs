//! Checks a taxonomy made to break each rule of XBRL Dimensions 1.0 over taxonomies.
//! Arelle reports the same findings for `tests/data/dimension_taxonomy` with
//! `arelleCmdLine --file r.htm --validate`, and one more: `xbrl.5.1.4.3:cycles`, the
//! directed cycle of domain-member arcs, which is an XBRL 2.1 rule over arcroles.
#![allow(clippy::unwrap_used, reason = "a test fails loudly on purpose")]

use std::collections::HashMap;

use ixtick_core::{Error, Limit, Limits, Rule, Validator, load_taxonomy, read_inline};

#[test]
fn dimensional_declarations_and_relationships_are_checked() {
    let report = read_inline(include_bytes!("data/dimension_taxonomy/r.htm")).unwrap();
    let schema = include_bytes!("data/dimension_taxonomy/t.xsd").to_vec();
    let source = HashMap::from([("file:///filing/t.xsd".to_owned(), schema)]);
    let taxonomy = load_taxonomy(&report, "file:///filing/r.htm", &source).unwrap();
    let mut findings: Vec<Rule> = Validator::new()
        .validate(&report, &taxonomy)
        .unwrap()
        .into_iter()
        .chain(taxonomy.findings)
        .map(|finding| finding.rule)
        .collect();
    findings.sort_by_key(|rule| rule.code());
    let mut expected = vec![
        Rule::DRSDirectedCycle,
        Rule::DimensionDefaultSource,
        Rule::DimensionDefaultTarget,
        Rule::DimensionDomainSource,
        Rule::DimensionDomainSource,
        Rule::DimensionDomainTarget,
        Rule::DimensionElementIsNotAbstract,
        Rule::DomainMemberSource,
        Rule::DomainMemberTarget,
        Rule::HasHypercubeMissingContextElementAttribute,
        Rule::HasHypercubeSource,
        Rule::HasHypercubeTarget,
        Rule::HypercubeDimensionSource,
        Rule::HypercubeDimensionTarget,
        Rule::HypercubeElementIsNotAbstract,
        Rule::OutOfDTSSchema,
        Rule::PrimaryItemPolymorphism,
        Rule::TargetRoleNotResolved,
        Rule::TooManyDefaultMembers,
        Rule::TypedDimension,
        Rule::TypedDimensionURI,
        Rule::TypedDomainRef,
    ];
    expected.sort_by_key(|rule| rule.code());
    assert_eq!(findings, expected);
}

#[test]
fn dimensional_checks_stop_at_their_step_limit() {
    let report = read_inline(include_bytes!("data/dimension_taxonomy/r.htm")).unwrap();
    let schema = include_bytes!("data/dimension_taxonomy/t.xsd").to_vec();
    let source = HashMap::from([("file:///filing/t.xsd".to_owned(), schema)]);
    let taxonomy = load_taxonomy(&report, "file:///filing/r.htm", &source).unwrap();
    let validate = |max_dimensional_steps| {
        let limits = Limits {
            max_dimensional_steps,
            ..Limits::default()
        };
        Validator::new()
            .with_limits(limits)
            .validate(&report, &taxonomy)
    };
    assert!(matches!(
        validate(1),
        Err(Error::LimitExceeded {
            limit: Limit::DimensionalSteps,
            actual: 2,
            max: 1
        })
    ));
    assert!(validate(1_000).is_ok());
}
