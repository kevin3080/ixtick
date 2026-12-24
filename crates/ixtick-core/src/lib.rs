//! Exact, validated XBRL extraction.
//!
//! `ixtick-core` turns XBRL reports into a typed model whose numeric values are exact
//! decimals. The model is independent of the input format and of the regulator that
//! received the report; see the architecture decision records in `docs/adr`.
//!
//! Reports are read as generic XBRL unless a [`Profile`] chooses one of the regulators
//! the build includes, whose extensions, such as their transformations, then apply.
//!
//! # Example
//!
//! Read a 10-K, select its total assets, and validate it against its taxonomy. The
//! library reads no files and opens no connections: the caller supplies every document,
//! here the files of the filing's folder, keyed by the URL the report's references
//! resolve to.
//!
//! ```no_run
//! use std::{collections::HashMap, fs};
//!
//! use ixtick_core::{ConceptName, FactFilter, Profile, TaxonomyLoader, Validator};
//!
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let report = Profile::named("sec")?
//!         .reader()
//!         .read(&fs::read("filing/aapl-20260926.htm")?)?;
//!
//!     let assets = FactFilter::new()
//!         .concept(ConceptName::parse("us-gaap:Assets", &report)?)
//!         .without_dimensions();
//!     for fact in assets.select(&report) {
//!         println!("{} {:?}", fact.context_ref, fact.value.as_numeric());
//!     }
//!
//!     let mut files = HashMap::new();
//!     for entry in fs::read_dir("filing")? {
//!         let path = entry?.path();
//!         if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
//!             files.insert(format!("file:///filing/{name}"), fs::read(&path)?);
//!         }
//!     }
//!     let taxonomy = TaxonomyLoader::new(&files)
//!         .load(&report.schema_refs, "file:///filing/aapl-20260926.htm")?;
//!     for finding in Validator::new().validate(&report, &taxonomy)? {
//!         println!("{finding}");
//!     }
//!     Ok(())
//! }
//! ```
//!
//! # Features
//!
//! - `sec` (default): includes the U.S. Securities and Exchange Commission regulator,
//!   with its `ixt-sec` transformations, as the `sec` profile.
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

mod dts;
mod error;
mod inline;
mod limits;
mod model;
mod profile;
mod query;
pub mod regulator;
mod resources;
pub mod transform;
mod validate;
mod xml;

pub use dts::{
    DocumentSource, EntryPoint, Layout, Metadata, PackagedReport, ReportFormat, ReportPackage,
    ReportPackageKind, SourceError, TaxonomyLoader, TaxonomyPackage,
};
pub use error::{Error, Result, TransformError};
pub use inline::{DocumentSet, Reader};
pub use limits::{Limit, Limits};
pub use model::{
    Balance, Concept, ConceptArc, Context, ContextElement, Decimals, Derivation, Derivations,
    Dimension, DimensionalAttributes, Entity, Fact, FactValue, Finding, Footnote, Hypercubes,
    InlineSource, Label, Labeler, Period, PeriodDate, PeriodType, QName, Relationship, Report,
    RoleType, Rule, Severity, Taxonomy, TypeDefinition, Unit, Warning,
};
pub use profile::{Profile, UnknownRegulator};
pub use query::{ConceptName, FactFilter, FactKind, QueryError};
pub use validate::{CalculationMode, Validator};
pub use xml::lines::{LineColumn, line_columns};

// The README is shown on crates.io; compiling its Rust example here keeps it in step
// with the API.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

/// Reads an Inline XBRL document as generic XBRL, with the default [`Limits`]. Use
/// [`Profile::reader`] to read it with a regulator's extensions, many documents, or
/// other limits.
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
    Profile::generic().reader().read(input)
}

/// The text of an XML document in UTF-8, decoded as the readers decode it: a UTF-8
/// document as it is, and a UTF-16 one, of either byte order and with or without a
/// byte order mark, without that mark. The byte positions in errors and findings are
/// offsets in the input, not in this text: [`line_columns`] turns them into lines and
/// columns.
///
/// ```
/// let mut utf16 = vec![0xFF, 0xFE];
/// utf16.extend("<a>café</a>".encode_utf16().flat_map(u16::to_le_bytes));
/// let text = ixtick_core::decode_document(&utf16)?;
/// assert_eq!(&*text, "<a>café</a>".as_bytes());
/// # Ok::<(), ixtick_core::Error>(())
/// ```
///
/// # Errors
///
/// Returns [`Error::Xml`] when the input is malformed UTF-16 or in an encoding ixtick
/// does not read, such as UTF-32, and [`Error::LimitExceeded`] when the input or the
/// decoded text is larger than the default [`Limits::max_document_bytes`].
pub fn decode_document(input: &[u8]) -> Result<std::borrow::Cow<'_, [u8]>> {
    xml::Document::decode(input, &Limits::default()).map(xml::Document::into_text)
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
/// let mut report = Report::default();
/// report.schema_refs = vec!["ex.xsd".into()];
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
/// let arc = |to| {
///     let assets = QName::new("urn:ex", "Assets");
///     let mut arc = ConceptArc::new("urn:ex:balance", ConceptArc::SUMMATION_ITEM_11, assets, QName::new("urn:ex", to));
///     arc.weight = Some(1.into());
///     arc
/// };
/// let mut taxonomy = Taxonomy::default();
/// taxonomy.arcs = vec![arc("Cash"), arc("Loans")];
///
/// let findings = ixtick_core::validate(&report, &taxonomy)?;
/// // The taxonomy built here declares no concept, so each fact is reported too.
/// assert!(findings.iter().any(|finding| finding.rule == Rule::InconsistentCalculation));
/// assert!(findings.iter().any(|finding| finding.rule == Rule::UndeclaredConcept));
/// # Ok::<(), ixtick_core::Error>(())
/// ```
///
/// # Errors
///
/// Returns [`Error::LimitExceeded`] when the dimensional relationship sets or the
/// calculations need more steps than the default [`Limits`] allow.
pub fn validate(report: &Report, taxonomy: &Taxonomy) -> Result<Vec<Finding>> {
    Validator::new().validate(report, taxonomy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_inline_reads_a_document() {
        let html = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body/></html>"#;
        let report = read_inline(html).unwrap();
        assert_eq!(report.facts, []);
        assert_eq!(report.findings.len(), 3);
    }
}
