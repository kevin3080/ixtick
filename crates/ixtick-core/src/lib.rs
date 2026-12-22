//! Exact, validated XBRL extraction.
//!
//! `ixtick-core` turns XBRL reports into a typed model whose numeric values are exact
//! decimals. The model is independent of the input format and of the regulator that
//! received the report; see the architecture decision records in `docs/adr`.
//!
//! # Features
//!
//! - `sec` (default): the U.S. Securities and Exchange Commission regulator, with its
//!   `ixt-sec` transformations.
//! - `serde`: derives `Serialize` and `Deserialize` for the model. Numeric values are
//!   serialized as decimal strings so they stay exact.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "a test fails loudly on purpose"
    )
)]
#![forbid(
    clippy::float_arithmetic,
    clippy::todo,
    clippy::unimplemented,
    clippy::dbg_macro
)]
#![cfg_attr(not(test), deny(clippy::arithmetic_side_effects))]

pub mod dts;
pub mod error;
pub mod inline;
pub mod limits;
pub mod model;
pub mod query;
pub mod regulator;
mod resources;
pub mod transform;
mod validate;
mod xml;

pub use dts::{DocumentSource, TaxonomyLoader, TaxonomyPackage};
pub use error::{Error, Result};
pub use inline::Reader;
pub use limits::{Limit, Limits};
pub use model::{
    Balance, Concept, ConceptArc, Context, ContextElement, Decimals, Dimension,
    DimensionalAttributes, Entity, Fact, FactValue, Finding, Footnote, Hypercubes, InlineSource,
    Label, Labeler, Period, PeriodDate, PeriodType, QName, Relationship, Report, RoleType, Rule,
    Severity, Taxonomy, Unit, Warning,
};
pub use validate::{CalculationMode, Validator};

use transform::TransformRegistry;

/// Every transformation available: the XBRL International registries and those of
/// each regulator enabled by a Cargo feature.
///
/// ```
/// use ixtick_core::QName;
///
/// let ixt = "http://www.xbrl.org/inlineXBRL/transformation/2020-02-12";
/// assert!(ixtick_core::transforms().contains(&QName::new(ixt, "num-dot-decimal")));
/// ```
#[must_use]
pub fn transforms() -> TransformRegistry {
    #[cfg_attr(
        not(feature = "sec"),
        expect(unused_mut, reason = "only regulators add to the registry")
    )]
    let mut registry = TransformRegistry::xbrl_international();
    #[cfg(feature = "sec")]
    regulator::Regulator::register_transforms(&regulator::sec::Sec, &mut registry);
    registry
}

/// Reads an Inline XBRL document with every available transformation and the default
/// [`Limits`]. Use [`Reader`] to read many documents or to change the limits.
///
/// ```
/// let html = br#"<html xmlns="http://www.w3.org/1999/xhtml"
///     xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
///     xmlns:xbrli="http://www.xbrl.org/2003/instance"
///     xmlns:iso4217="http://www.xbrl.org/2003/iso4217"><body>
///   <ix:header><ix:resources>
///     <xbrli:unit id="usd"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
///   </ix:resources></ix:header>
/// </body></html>"#;
///
/// let report = ixtick_core::read_inline(html)?;
/// assert_eq!(report.unit("usd").map(ToString::to_string).as_deref(), Some("iso4217:USD"));
/// # Ok::<(), ixtick_core::Error>(())
/// ```
///
/// # Errors
///
/// See [`Reader::read`].
pub fn read_inline(input: &[u8]) -> Result<Report> {
    Reader::new(transforms()).read(input)
}

/// Loads the taxonomy of `report` from `source` with the default [`Limits`]: the
/// schemas and linkbases its schema references lead to, resolved against
/// `base_url`, the URL the report was read from. Use [`TaxonomyLoader`] to change
/// the limits.
///
/// ```
/// use std::collections::HashMap;
/// use ixtick_core::Report;
///
/// let report = Report { schema_refs: vec!["ex.xsd".into()], ..Report::default() };
/// let source: HashMap<String, Vec<u8>> = HashMap::new();
/// let taxonomy = ixtick_core::load_taxonomy(&report, "file:///filing/ex.htm", &source)?;
/// assert_eq!(taxonomy.missing, ["file:///filing/ex.xsd"]);
/// # Ok::<(), ixtick_core::Error>(())
/// ```
///
/// # Errors
///
/// See [`TaxonomyLoader::load`].
pub fn load_taxonomy<S: DocumentSource + ?Sized>(
    report: &Report,
    base_url: &str,
    source: &S,
) -> Result<Taxonomy> {
    TaxonomyLoader::new(source).load(&report.schema_refs, base_url)
}

/// Checks `report` against its `taxonomy`, as [`load_taxonomy`] returns it, with the
/// default [`Validator`]: every calculation of the taxonomy whose facts are reported,
/// with Calculation 1.1 semantics. Use [`Validator`] to choose another
/// [`CalculationMode`]. The findings of reading the report and of loading the
/// taxonomy stay in [`Report::findings`] and [`Taxonomy::findings`].
///
/// ```
/// use ixtick_core::{ConceptArc, QName, Rule, Taxonomy};
///
/// let html = br#"<html xmlns="http://www.w3.org/1999/xhtml"
///     xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
///     xmlns:xbrli="http://www.xbrl.org/2003/instance"
///     xmlns:link="http://www.xbrl.org/2003/linkbase"
///     xmlns:xlink="http://www.w3.org/1999/xlink"
///     xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
///     xmlns:ex="urn:ex"><body>
///   <ix:header>
///     <ix:references><link:schemaRef xlink:type="simple" xlink:href="ex.xsd"/></ix:references>
///     <ix:resources>
///       <xbrli:context id="c"><xbrli:entity>
///         <xbrli:identifier scheme="urn:s">1</xbrli:identifier>
///       </xbrli:entity><xbrli:period><xbrli:instant>2026-12-31</xbrli:instant></xbrli:period>
///       </xbrli:context>
///       <xbrli:unit id="usd"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
///     </ix:resources>
///   </ix:header>
///   <ix:nonFraction name="ex:Assets" contextRef="c" unitRef="usd" decimals="0">13</ix:nonFraction>
///   <ix:nonFraction name="ex:Cash" contextRef="c" unitRef="usd" decimals="0">7</ix:nonFraction>
///   <ix:nonFraction name="ex:Loans" contextRef="c" unitRef="usd" decimals="0">4</ix:nonFraction>
/// </body></html>"#;
/// let report = ixtick_core::read_inline(html)?;
///
/// let arc = |to| ConceptArc {
///     link_role: "urn:ex:balance".into(),
///     arcrole: ConceptArc::SUMMATION_ITEM_11.into(),
///     from: QName::new("urn:ex", "Assets"),
///     to: QName::new("urn:ex", to),
///     order: 1.into(),
///     weight: Some(1.into()),
///     priority: 0,
///     prohibited: false,
///     preferred_label: None,
///     dimensional: Default::default(),
/// };
/// let taxonomy = Taxonomy { arcs: vec![arc("Cash"), arc("Loans")], ..Taxonomy::default() };
///
/// let findings = ixtick_core::validate(&report, &taxonomy);
/// assert_eq!(findings.first().map(|finding| finding.rule), Some(Rule::InconsistentCalculation));
/// # Ok::<(), ixtick_core::Error>(())
/// ```
#[must_use]
pub fn validate(report: &Report, taxonomy: &Taxonomy) -> Vec<Finding> {
    Validator::new().validate(report, taxonomy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transforms_include_every_enabled_registry() {
        let registry = transforms();
        let ixt = QName::new(transform::ixt::TR4, "num-dot-decimal");
        assert!(registry.contains(&ixt));
        #[cfg(feature = "sec")]
        assert!(registry.contains(&QName::new(regulator::sec::IXT_SEC, "numwordsen")));
    }

    #[test]
    fn read_inline_reads_a_document() {
        let html = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body/></html>"#;
        let report = read_inline(html).unwrap();
        assert_eq!(report.facts, []);
        assert_eq!(report.findings.len(), 3);
    }
}
