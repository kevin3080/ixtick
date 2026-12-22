use std::fmt;

/// A rule the document or its report breaks, recorded without stopping: reading goes
/// on past it, so every problem of a document is reported at once. Problems that
/// leave no report to build, such as a fact without its context, are an
/// [`Error`](crate::Error) instead.
///
/// ```
/// use ixtick_core::{Rule, Severity, inline::Reader};
///
/// let html = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>No facts</p></body></html>"#;
/// let report = Reader::default().read(html)?;
/// let rules: Vec<Rule> = report.findings.iter().map(|finding| finding.rule).collect();
/// assert_eq!(rules, [Rule::HeaderAbsent, Rule::ReferencesAbsent, Rule::ResourcesAbsent]);
/// assert_eq!(report.findings.first().unwrap().severity(), Severity::Error);
/// # Ok::<(), ixtick_core::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Finding {
    /// The rule broken.
    pub rule: Rule,
    /// What breaks it, for a person to read.
    pub message: String,
    /// Byte offset in the document where it was found, when it has one place.
    pub position: Option<u64>,
}

impl Finding {
    pub(crate) fn new(rule: Rule, message: impl Into<String>, position: Option<u64>) -> Self {
        Self {
            rule,
            message: message.into(),
            position,
        }
    }

    /// How serious the finding is; it depends on the rule.
    #[must_use]
    pub fn severity(&self) -> Severity {
        self.rule.severity()
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.rule, self.message)?;
        match self.position {
            Some(position) => write!(f, " at byte {position}"),
            None => Ok(()),
        }
    }
}

/// A rule a document or its facts may break. The code of each rule is the one the
/// XBRL International conformance suites use for it, or Arelle's where they have none,
/// so results can be compared with other processors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Rule {
    /// The document has no `ix:header`.
    HeaderAbsent,
    /// A target document has no `ix:references`.
    ReferencesAbsent,
    /// The document has no `ix:resources`.
    ResourcesAbsent,
    /// An Inline XBRL element is inside an `xbrli:context`.
    MisplacedIxElement,
    /// An Inline XBRL element has an attribute in the XBRL instance namespace.
    InvalidAttributeContent,
    /// An element is where the Inline XBRL schema does not allow it: out of order
    /// within `ix:header`, or not among the elements its parent may contain.
    UnexpectedElement,
    /// An element the Inline XBRL schema requires content in, such as `ix:hidden` or
    /// `ix:references`, is empty.
    EmptyElement,
    /// An Inline XBRL element has an attribute its schema does not declare.
    UnexpectedAttribute,
    /// A duration context does not end after it starts (XBRL 2.1 §4.7.2). A date as
    /// the end of a period means the end of that day, so a period may start and end on
    /// the same date.
    PeriodStartAfterEnd,
    /// A segment holds an element of the XBRL instance namespace (XBRL 2.1 §4.7.3.2).
    SegmentXbrliElement,
    /// A scenario holds an element of the XBRL instance namespace (XBRL 2.1 §4.7.4).
    ScenarioXbrliElement,
    /// Facts for the same concept, equivalent contexts, equivalent units and the same
    /// language have values that disagree: numbers that do not agree within their
    /// `decimals`, or different texts, as the XBRL International note *Handling
    /// Duplicate Facts in XBRL and Inline XBRL* defines it. XBRL 2.1 allows them, so
    /// this is a warning; some regulators reject them.
    InconsistentDuplicateFacts,
    /// An `ix:footnote` has no `xml:lang` of its own nor from an ancestor.
    FootnoteWithoutXmlLangInScope,
    /// An `ix:relationship` starts from an identifier that is not a fact's.
    DanglingRelationshipFromRef,
    /// An `ix:relationship` leads to an identifier that is neither a footnote's nor a
    /// fact's.
    DanglingRelationshipToRef,
    /// An `ix:relationship` has the same identifier in `fromRefs` and `toRefs`.
    RelationshipCrossDuplication,
    /// An `ix:relationship` leads to footnotes and facts at once.
    RelationshipMixedToRefs,
    /// A taxonomy document the report refers to cannot be read: it was not found,
    /// or it is not well-formed.
    TaxonomyDocumentUnreadable,
    /// A locator points to an element a schema that was read does not declare.
    UnresolvedLocator,
    /// Locators point to a schema that was not supplied, and the concepts were
    /// identified by the `prefix_name` convention of their identifiers.
    ConceptsResolvedByConvention,
    /// Locators point to a schema that was not supplied and whose namespace is
    /// unknown, so their concepts cannot be identified.
    LocatorOutsideTaxonomy,
    /// A reported total does not agree with the sum of its contributing facts, each
    /// multiplied by the weight of its calculation arc, within the rounding interval
    /// their `decimals` give them (Calculation 1.1, round to nearest).
    InconsistentCalculation,
    /// A fact in a calculation has digits beyond the place its `decimals` make it
    /// accurate to, such as 1234 with decimals -2, so the calculations it takes part
    /// in are not checked (Calculation 1.1).
    ExcessDigits,
    /// A calculation network has two arcs from the same total to the same
    /// contributing concept (Calculation 1.1).
    DuplicateCalculationRelationships,
    /// A reported total does not equal the sum of its contributing facts, each
    /// rounded to its `decimals` and multiplied by the weight of its calculation arc,
    /// once the sum is rounded to the `decimals` of the total (XBRL 2.1 §5.2.5.2).
    CalculationInconsistency,
    /// A fact's context has a period of the other kind than its concept's
    /// `periodType`: an instant for a duration concept, or the reverse.
    ContextPeriodType,
    /// A monetary fact's unit is not one measure alone.
    MonetaryUnitNotSingleMeasure,
    /// A monetary fact's unit is not an ISO 4217 currency, such as `iso4217:USD`.
    MonetaryUnitNotMonetaryMeasure,
    /// A shares fact's unit is not one measure alone.
    SharesUnitNotSingleMeasure,
    /// A shares fact's unit is not `xbrli:shares`.
    SharesUnitNotSharesMeasure,
    /// A calculation arc between concepts of the same balance has a negative weight.
    BalanceCalcWeightIllegalNegative,
    /// A calculation arc between a debit and a credit concept has a positive weight.
    BalanceCalcWeightIllegalPositive,
    /// A calculation arc has a concept that is not numeric at one end.
    NonNumericCalc,
    /// A calculation arc has a weight of zero.
    ZeroWeight,
    /// A calculation arc has a concept that is not decimal at one end, such as a
    /// float (Calculation 1.1).
    NonDecimalItemNode,
    /// A fact's context meets the hypercubes of no extended link role where its concept
    /// has them (XBRL Dimensions 1.0).
    PrimaryItemDimensionallyInvalid,
    /// A context gives an explicit member to something that is not an explicit
    /// dimension.
    ExplicitMemberNotExplicitDimension,
    /// A context gives a typed member to something that is not a typed dimension.
    TypedMemberNotTypedDimension,
    /// A context gives an explicit dimension a member no schema declares.
    ExplicitMemberUndefinedQName,
    /// A context gives an explicit dimension its default member, which contexts leave
    /// out.
    DefaultValueUsedInInstance,
    /// A context gives a dimension more than one value, in one context element or in
    /// both.
    RepeatedDimensionInInstance,
    /// An arc's `xbrldt:targetRole` has no `link:roleRef` in its linkbase.
    TargetRoleNotResolved,
}

impl Rule {
    /// How serious breaking the rule is.
    #[must_use]
    pub fn severity(self) -> Severity {
        match self {
            Self::InconsistentDuplicateFacts
            | Self::ConceptsResolvedByConvention
            | Self::LocatorOutsideTaxonomy
            | Self::InconsistentCalculation
            | Self::ExcessDigits
            | Self::CalculationInconsistency => Severity::Warning,
            _ => Severity::Error,
        }
    }

    /// The rule's name, as in the conformance suite.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::HeaderAbsent => "HeaderAbsent",
            Self::ReferencesAbsent => "ReferencesAbsent",
            Self::ResourcesAbsent => "ResourcesAbsent",
            Self::MisplacedIxElement => "MisplacedIXElement",
            Self::InvalidAttributeContent => "InvalidAttributeContent",
            Self::UnexpectedElement => "UnexpectedElement",
            Self::EmptyElement => "EmptyElement",
            Self::UnexpectedAttribute => "UnexpectedAttribute",
            Self::PeriodStartAfterEnd => "xbrl.4.7.2:periodStartBeforeEnd",
            Self::SegmentXbrliElement => "xbrl.4.7.3.2:segmentXbrliElement",
            Self::ScenarioXbrliElement => "xbrl.4.7.4:scenarioXbrliElement",
            Self::InconsistentDuplicateFacts => "InconsistentDuplicateFacts",
            Self::FootnoteWithoutXmlLangInScope => "FootnoteWithoutXmlLangInScope",
            Self::DanglingRelationshipFromRef => "DanglingRelationshipFromRef",
            Self::DanglingRelationshipToRef => "DanglingRelationshipToRef",
            Self::RelationshipCrossDuplication => "RelationshipCrossDuplication",
            Self::RelationshipMixedToRefs => "RelationshipMixedToRefs",
            Self::TaxonomyDocumentUnreadable => "TaxonomyDocumentUnreadable",
            Self::UnresolvedLocator => "UnresolvedLocator",
            Self::ConceptsResolvedByConvention => "ConceptsResolvedByConvention",
            Self::LocatorOutsideTaxonomy => "LocatorOutsideTaxonomy",
            Self::InconsistentCalculation => "calc11e:inconsistentCalculationUsingRounding",
            Self::ExcessDigits => "calc11e:excessDigits",
            Self::DuplicateCalculationRelationships => "calc11e:duplicateCalculationRelationships",
            Self::CalculationInconsistency => "xbrl.5.2.5.2:calcInconsistency",
            Self::ContextPeriodType => "xbrl.4.7.2:contextPeriodType",
            Self::MonetaryUnitNotSingleMeasure => "xbrl.4.8.2:monetaryFactUnit-notSingleMeasure",
            Self::MonetaryUnitNotMonetaryMeasure => {
                "xbrl.4.8.2:monetaryFactUnit-notMonetaryMeasure"
            }
            Self::SharesUnitNotSingleMeasure => "xbrl.4.8.2:sharesFactUnit-notSingleMeasure",
            Self::SharesUnitNotSharesMeasure => "xbrl.4.8.2:sharesFactUnit-notSharesMeasure",
            Self::BalanceCalcWeightIllegalNegative => {
                "xbrl.5.1.1.2:balanceCalcWeightIllegalNegative"
            }
            Self::BalanceCalcWeightIllegalPositive => {
                "xbrl.5.1.1.2:balanceCalcWeightIllegalPositive"
            }
            Self::NonNumericCalc => "xbrl.5.2.5.2:nonNumericCalc",
            Self::ZeroWeight => "xbrl.5.2.5.2.1:zeroWeight",
            Self::NonDecimalItemNode => "calc11e:nonDecimalItemNode",
            Self::PrimaryItemDimensionallyInvalid => "xbrldie:PrimaryItemDimensionallyInvalidError",
            Self::ExplicitMemberNotExplicitDimension => {
                "xbrldie:ExplicitMemberNotExplicitDimensionError"
            }
            Self::TypedMemberNotTypedDimension => "xbrldie:TypedMemberNotTypedDimensionError",
            Self::ExplicitMemberUndefinedQName => "xbrldie:ExplicitMemberUndefinedQNameError",
            Self::DefaultValueUsedInInstance => "xbrldie:DefaultValueUsedInInstanceError",
            Self::RepeatedDimensionInInstance => "xbrldie:RepeatedDimensionInInstanceError",
            Self::TargetRoleNotResolved => "xbrldte:TargetRoleNotResolvedError",
        }
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// How serious a [`Finding`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
#[non_exhaustive]
pub enum Severity {
    /// The document breaks the specification: it is invalid.
    Error,
    /// The document is valid, but something in it is likely a mistake.
    Warning,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Error => "error",
            Self::Warning => "warning",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODES: [(Rule, &str); 41] = [
        (Rule::HeaderAbsent, "HeaderAbsent"),
        (Rule::ReferencesAbsent, "ReferencesAbsent"),
        (Rule::ResourcesAbsent, "ResourcesAbsent"),
        (Rule::MisplacedIxElement, "MisplacedIXElement"),
        (Rule::InvalidAttributeContent, "InvalidAttributeContent"),
        (Rule::UnexpectedElement, "UnexpectedElement"),
        (Rule::EmptyElement, "EmptyElement"),
        (Rule::UnexpectedAttribute, "UnexpectedAttribute"),
        (Rule::PeriodStartAfterEnd, "xbrl.4.7.2:periodStartBeforeEnd"),
        (
            Rule::SegmentXbrliElement,
            "xbrl.4.7.3.2:segmentXbrliElement",
        ),
        (
            Rule::ScenarioXbrliElement,
            "xbrl.4.7.4:scenarioXbrliElement",
        ),
        (
            Rule::InconsistentDuplicateFacts,
            "InconsistentDuplicateFacts",
        ),
        (
            Rule::FootnoteWithoutXmlLangInScope,
            "FootnoteWithoutXmlLangInScope",
        ),
        (
            Rule::DanglingRelationshipFromRef,
            "DanglingRelationshipFromRef",
        ),
        (Rule::DanglingRelationshipToRef, "DanglingRelationshipToRef"),
        (
            Rule::RelationshipCrossDuplication,
            "RelationshipCrossDuplication",
        ),
        (Rule::RelationshipMixedToRefs, "RelationshipMixedToRefs"),
        (
            Rule::TaxonomyDocumentUnreadable,
            "TaxonomyDocumentUnreadable",
        ),
        (Rule::UnresolvedLocator, "UnresolvedLocator"),
        (
            Rule::ConceptsResolvedByConvention,
            "ConceptsResolvedByConvention",
        ),
        (Rule::LocatorOutsideTaxonomy, "LocatorOutsideTaxonomy"),
        (
            Rule::InconsistentCalculation,
            "calc11e:inconsistentCalculationUsingRounding",
        ),
        (Rule::ExcessDigits, "calc11e:excessDigits"),
        (
            Rule::DuplicateCalculationRelationships,
            "calc11e:duplicateCalculationRelationships",
        ),
        (
            Rule::CalculationInconsistency,
            "xbrl.5.2.5.2:calcInconsistency",
        ),
        (Rule::ContextPeriodType, "xbrl.4.7.2:contextPeriodType"),
        (
            Rule::MonetaryUnitNotSingleMeasure,
            "xbrl.4.8.2:monetaryFactUnit-notSingleMeasure",
        ),
        (
            Rule::MonetaryUnitNotMonetaryMeasure,
            "xbrl.4.8.2:monetaryFactUnit-notMonetaryMeasure",
        ),
        (
            Rule::SharesUnitNotSingleMeasure,
            "xbrl.4.8.2:sharesFactUnit-notSingleMeasure",
        ),
        (
            Rule::SharesUnitNotSharesMeasure,
            "xbrl.4.8.2:sharesFactUnit-notSharesMeasure",
        ),
        (
            Rule::BalanceCalcWeightIllegalNegative,
            "xbrl.5.1.1.2:balanceCalcWeightIllegalNegative",
        ),
        (
            Rule::BalanceCalcWeightIllegalPositive,
            "xbrl.5.1.1.2:balanceCalcWeightIllegalPositive",
        ),
        (Rule::NonNumericCalc, "xbrl.5.2.5.2:nonNumericCalc"),
        (Rule::ZeroWeight, "xbrl.5.2.5.2.1:zeroWeight"),
        (Rule::NonDecimalItemNode, "calc11e:nonDecimalItemNode"),
        (
            Rule::PrimaryItemDimensionallyInvalid,
            "xbrldie:PrimaryItemDimensionallyInvalidError",
        ),
        (
            Rule::ExplicitMemberNotExplicitDimension,
            "xbrldie:ExplicitMemberNotExplicitDimensionError",
        ),
        (
            Rule::TypedMemberNotTypedDimension,
            "xbrldie:TypedMemberNotTypedDimensionError",
        ),
        (
            Rule::ExplicitMemberUndefinedQName,
            "xbrldie:ExplicitMemberUndefinedQNameError",
        ),
        (
            Rule::DefaultValueUsedInInstance,
            "xbrldie:DefaultValueUsedInInstanceError",
        ),
        (
            Rule::RepeatedDimensionInInstance,
            "xbrldie:RepeatedDimensionInInstanceError",
        ),
    ];

    #[test]
    fn codes_are_those_of_the_conformance_suites_or_arelle() {
        for (rule, code) in CODES {
            assert_eq!(rule.code(), code);
            assert_eq!(rule.to_string(), code);
        }
        assert_eq!(Severity::Warning.to_string(), "warning");
    }

    const XBRLDTE: [Rule; 1] = [Rule::TargetRoleNotResolved];

    #[test]
    fn rules_of_dimensional_taxonomies_take_the_xbrldte_code_of_their_name() {
        for rule in XBRLDTE {
            assert_eq!(rule.code(), format!("xbrldte:{rule:?}Error"));
        }
    }

    #[test]
    fn displays_rule_message_and_position() {
        let finding = Finding::new(Rule::EmptyElement, "ix:hidden has no facts", Some(42));
        assert_eq!(
            finding.to_string(),
            "EmptyElement: ix:hidden has no facts at byte 42"
        );
        let finding = Finding::new(Rule::HeaderAbsent, "no ix:header", None);
        assert_eq!(finding.to_string(), "HeaderAbsent: no ix:header");
    }
}
