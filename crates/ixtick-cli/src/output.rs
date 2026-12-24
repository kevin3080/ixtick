//! The `ixtick extract` output, format version 1, described by
//! `schema/extract-v1.schema.json`.
//!
//! Every fact is self-contained: its entity, period, dimensions and unit are resolved,
//! so the facts read directly as rows of a table. Numbers are strings, so they stay
//! exact, and names are written `prefix:local` with the prefixes listed once.

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap, btree_map::Entry},
};

use ixtick_core::{
    Context, Decimals, Dimension, Fact, FactValue, Footnote, Period, QName, Report, Unit, Warning,
};
use serde::Serialize;
use serde_json::Value;

use crate::{
    labels::Labels,
    lines::{Documents, Places},
};

/// The version of this output format; it changes only when a change could break a
/// consumer.
pub(crate) const FORMAT_VERSION: u32 = 1;

/// Why a report cannot be written in this format.
#[derive(Debug, thiserror::Error)]
pub(crate) enum OutputError {
    /// One prefix is bound to two namespaces, so `prefix:local` names would be ambiguous.
    #[error("prefix `{prefix}` is bound to both `{first}` and `{second}`")]
    PrefixConflict {
        prefix: String,
        first: String,
        second: String,
    },
    /// A fact refers to a context or unit the report does not hold.
    #[error("fact refers to unknown {kind} `{id}`")]
    UnknownReference { kind: &'static str, id: String },
    /// A fact holds a kind of value added to the core after this output was written.
    #[error("fact holds a kind of value the output does not know")]
    UnknownValue,
}

/// The whole output of `ixtick extract --format json`.
#[derive(Debug, Serialize)]
pub(crate) struct Extraction<'r> {
    format_version: u32,
    document: String,
    schema_refs: &'r [String],
    namespaces: BTreeMap<String, String>,
    pub(crate) facts: Vec<FactOutput<'r>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    footnotes: Vec<FootnoteOutput<'r>>,
    pub(crate) warnings: Vec<WarningOutput>,
}

/// A footnote attached to at least one fact of the output.
#[derive(Debug, Serialize)]
struct FootnoteOutput<'r> {
    id: &'r str,
    role: &'r str,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<&'r str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<&'r str>,
    content: &'r str,
}

/// One fact, with everything needed to read it on its own.
#[derive(Debug, Serialize)]
pub(crate) struct FactOutput<'r> {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<&'r str>,
    #[serde(rename = "type")]
    pub(crate) kind: &'static str,
    pub(crate) concept: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) label: Option<&'r str>,
    pub(crate) value: Option<Cow<'r, str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    decimals: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<&'r str>,
    entity: EntityOutput<'r>,
    pub(crate) period: PeriodOutput,
    pub(crate) dimensions: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    dimension_labels: BTreeMap<String, DimensionLabels<'r>>,
    context: &'r str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) inline: Option<InlineOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) source: Option<SourceOutput<'r>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    footnotes: Vec<&'r str>,
}

/// The labels of a dimension and of its member; typed members have none.
#[derive(Debug, Serialize)]
struct DimensionLabels<'r> {
    #[serde(skip_serializing_if = "Option::is_none")]
    dimension: Option<&'r str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    member: Option<&'r str>,
}

#[derive(Debug, Serialize)]
struct EntityOutput<'r> {
    scheme: &'r str,
    identifier: &'r str,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum PeriodOutput {
    Instant { instant: String },
    Duration { start: String, end: String },
    Forever { forever: bool },
}

#[derive(Debug, Serialize)]
pub(crate) struct InlineOutput {
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<i32>,
    hidden: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub(crate) escape: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct SourceOutput<'r> {
    /// The document the fact is in, when the report was read from several.
    #[serde(skip_serializing_if = "Option::is_none")]
    document: Option<String>,
    line: usize,
    column: usize,
    offset: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) displayed: Option<&'r str>,
}

/// A condition that did not stop extraction but may affect completeness.
#[derive(Debug, Serialize)]
pub(crate) struct WarningOutput {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    element: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attribute: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    facts: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    concepts: Option<usize>,
    pub(crate) message: String,
}

impl WarningOutput {
    fn new(kind: &'static str, message: String) -> Self {
        Self {
            kind,
            element: None,
            attribute: None,
            target: None,
            facts: None,
            concepts: None,
            message,
        }
    }
}

/// Collects the namespace of every prefix written, failing on ambiguous prefixes.
#[derive(Default)]
struct Names {
    namespaces: BTreeMap<String, String>,
}

impl Names {
    fn name(&mut self, name: &QName) -> Result<String, OutputError> {
        let Some(prefix) = name.prefix() else {
            return Ok(if name.namespace().is_empty() {
                name.local_name().to_owned()
            } else {
                format!("{{{}}}{}", name.namespace(), name.local_name())
            });
        };
        match self.namespaces.entry(prefix.to_owned()) {
            Entry::Vacant(entry) => {
                entry.insert(name.namespace().to_owned());
            }
            Entry::Occupied(entry) if entry.get() != name.namespace() => {
                return Err(OutputError::PrefixConflict {
                    prefix: prefix.to_owned(),
                    first: entry.get().clone(),
                    second: name.namespace().to_owned(),
                });
            }
            Entry::Occupied(_) => {}
        }
        Ok(format!("{prefix}:{}", name.local_name()))
    }

    fn unit(&mut self, unit: &Unit) -> Result<String, OutputError> {
        let mut measures = |measures: &[QName]| -> Result<String, OutputError> {
            let mut names = measures
                .iter()
                .map(|measure| self.name(measure))
                .collect::<Result<Vec<_>, _>>()?;
            names.sort();
            Ok(names.join("*"))
        };
        let numerators = measures(&unit.numerators)?;
        if unit.denominators.is_empty() {
            return Ok(numerators);
        }
        Ok(format!("{numerators}/{}", measures(&unit.denominators)?))
    }
}

impl<'r> Extraction<'r> {
    /// Builds the output for `facts` of `report`, read from `documents` and named
    /// `document` as a whole, with `labels` when given.
    pub(crate) fn new(
        report: &'r Report,
        facts: impl IntoIterator<Item = &'r Fact>,
        documents: &Documents<'_>,
        document: String,
        labels: Option<&Labels<'r>>,
    ) -> Result<Self, OutputError> {
        let facts: Vec<&Fact> = facts.into_iter().collect();
        let places = documents.places(
            facts
                .iter()
                .filter_map(|fact| fact.inline.as_ref())
                .map(|inline| (inline.document, inline.offset)),
        );
        let mut names = Names::default();
        let footnotes_by_fact = footnotes_by_fact(report);
        let facts = facts
            .into_iter()
            .map(|fact| {
                let mut output = fact_output(report, fact, documents, &places, &mut names)?;
                if let Some(labels) = labels {
                    add_labels(&mut output, fact, report, labels, &mut names)?;
                }
                if let Some(id) = fact.id.as_deref() {
                    output.footnotes = footnotes_by_fact.get(id).cloned().unwrap_or_default();
                }
                Ok(output)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let used: BTreeSet<&str> = facts
            .iter()
            .flat_map(|fact| fact.footnotes.iter().copied())
            .collect();
        let footnotes = report
            .footnotes
            .iter()
            .filter(|footnote| used.contains(footnote.id.as_str()))
            .map(footnote_output)
            .collect();
        let mut warnings: Vec<WarningOutput> = report.warnings.iter().map(warning_output).collect();
        if labels.is_some() {
            warnings.extend(unlabelled(&facts));
        }
        Ok(Self {
            format_version: FORMAT_VERSION,
            document,
            schema_refs: &report.schema_refs,
            namespaces: names.namespaces,
            facts,
            footnotes,
            warnings,
        })
    }
}

fn add_labels<'r>(
    output: &mut FactOutput<'r>,
    fact: &Fact,
    report: &Report,
    labels: &Labels<'r>,
    names: &mut Names,
) -> Result<(), OutputError> {
    output.label = labels.concept(&fact.concept);
    let Some(context) = report.context(&fact.context_ref) else {
        return Ok(());
    };
    for dimension in context.entity.segment.iter().chain(&context.scenario) {
        let (axis, member) = match dimension {
            Dimension::Explicit { dimension, member } => (dimension, Some(member)),
            Dimension::Typed { dimension, .. } => (dimension, None),
        };
        let found = DimensionLabels {
            dimension: labels.standard(axis),
            member: member.and_then(|member| labels.standard(member)),
        };
        if found.dimension.is_some() || found.member.is_some() {
            output.dimension_labels.insert(names.name(axis)?, found);
        }
    }
    Ok(())
}

/// One warning naming how many concepts of the output have no label.
fn unlabelled(facts: &[FactOutput<'_>]) -> Option<WarningOutput> {
    let concepts: BTreeSet<&str> = facts
        .iter()
        .filter(|fact| fact.label.is_none())
        .map(|fact| fact.concept.as_str())
        .collect();
    let first = concepts.first()?;
    let message = match concepts.len() {
        1 => format!("concept {first} has no label in the taxonomy"),
        count => format!("{count} concepts have no label in the taxonomy, such as {first}"),
    };
    Some(WarningOutput {
        concepts: Some(concepts.len()),
        ..WarningOutput::new("missing_labels", message)
    })
}

/// The identifiers of the footnotes of each fact, built once so that writing many
/// facts does not search every relationship for each of them.
fn footnotes_by_fact(report: &Report) -> HashMap<&str, Vec<&str>> {
    let footnotes: BTreeSet<&str> = report
        .footnotes
        .iter()
        .map(|footnote| footnote.id.as_str())
        .collect();
    let pairs = report.relationships.iter().flat_map(|relationship| {
        relationship
            .to
            .iter()
            .filter(|to| footnotes.contains(to.as_str()))
            .flat_map(|to| {
                relationship
                    .from
                    .iter()
                    .map(move |from| (from.as_str(), to.as_str()))
            })
    });
    let mut by_fact: HashMap<&str, Vec<&str>> = HashMap::new();
    for (from, to) in pairs {
        let ids = by_fact.entry(from).or_default();
        if !ids.contains(&to) {
            ids.push(to);
        }
    }
    by_fact
}

fn footnote_output(footnote: &Footnote) -> FootnoteOutput<'_> {
    FootnoteOutput {
        id: &footnote.id,
        role: &footnote.role,
        language: footnote.language.as_deref(),
        title: footnote.title.as_deref(),
        content: &footnote.content,
    }
}

fn fact_output<'r>(
    report: &'r Report,
    fact: &'r Fact,
    documents: &Documents<'_>,
    places: &Places,
    names: &mut Names,
) -> Result<FactOutput<'r>, OutputError> {
    let context =
        report
            .context(&fact.context_ref)
            .ok_or_else(|| OutputError::UnknownReference {
                kind: "context",
                id: fact.context_ref.clone(),
            })?;
    let unit = fact
        .unit_ref
        .as_deref()
        .map(|id| {
            report
                .unit(id)
                .ok_or_else(|| OutputError::UnknownReference {
                    kind: "unit",
                    id: id.to_owned(),
                })
        })
        .transpose()?
        .map(|unit| names.unit(unit))
        .transpose()?;
    let (kind, value) = match &fact.value {
        FactValue::Nil => ("nil", None),
        FactValue::Numeric(number) => ("numeric", Some(Cow::Owned(number.to_string()))),
        FactValue::Text(text) => ("text", Some(Cow::Borrowed(text.as_str()))),
        _ => return Err(OutputError::UnknownValue),
    };
    let inline = fact
        .inline
        .as_ref()
        .map(|inline| {
            Ok::<_, OutputError>(InlineOutput {
                format: inline
                    .format
                    .as_ref()
                    .map(|format| names.name(format))
                    .transpose()?,
                scale: inline.scale,
                hidden: inline.hidden,
                escape: inline.escape,
            })
        })
        .transpose()?;
    let source = fact.inline.as_ref().map(|inline| {
        let (line, column) = places.of(inline.document, inline.offset);
        SourceOutput {
            document: documents.name(inline.document).map(str::to_owned),
            line,
            column,
            offset: inline.offset,
            displayed: inline.displayed.as_deref(),
        }
    });
    Ok(FactOutput {
        id: fact.id.as_deref(),
        kind,
        concept: names.name(&fact.concept)?,
        label: None,
        value,
        decimals: fact.decimals.map(|decimals| match decimals {
            Decimals::Infinite => Value::from("INF"),
            Decimals::Places(places) => Value::from(places),
        }),
        unit,
        language: fact.language.as_deref(),
        entity: EntityOutput {
            scheme: &context.entity.scheme,
            identifier: &context.entity.identifier,
        },
        period: period_output(&context.period),
        dimensions: dimensions(context, names)?,
        dimension_labels: BTreeMap::new(),
        context: &fact.context_ref,
        inline,
        source,
        footnotes: Vec::new(),
    })
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes fields by reference"
)]
fn is_false(value: &bool) -> bool {
    !value
}

fn period_output(period: &Period) -> PeriodOutput {
    match period {
        Period::Instant(date) => PeriodOutput::Instant {
            instant: date.to_string(),
        },
        Period::Duration { start, end } => PeriodOutput::Duration {
            start: start.to_string(),
            end: end.to_string(),
        },
        Period::Forever => PeriodOutput::Forever { forever: true },
    }
}

fn dimensions(
    context: &Context,
    names: &mut Names,
) -> Result<BTreeMap<String, String>, OutputError> {
    context
        .entity
        .segment
        .iter()
        .chain(&context.scenario)
        .map(|dimension| match dimension {
            Dimension::Explicit { dimension, member } => {
                Ok((names.name(dimension)?, names.name(member)?))
            }
            Dimension::Typed { dimension, value } => Ok((names.name(dimension)?, value.clone())),
        })
        .collect()
}

fn warning_output(warning: &Warning) -> WarningOutput {
    let message = warning.to_string();
    match warning {
        Warning::UnsupportedElement { element } => WarningOutput {
            element: Some(element.to_string()),
            ..WarningOutput::new("unsupported_element", message)
        },
        Warning::UnsupportedAttribute { element, attribute } => WarningOutput {
            element: Some(element.to_string()),
            attribute: Some(attribute.clone()),
            ..WarningOutput::new("unsupported_attribute", message)
        },
        Warning::OtherTarget { target, facts } => WarningOutput {
            target: target.clone(),
            facts: Some(*facts),
            ..WarningOutput::new("other_target", message)
        },
        _ => WarningOutput::new("other", message),
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::indexing_slicing,
        reason = "a test fails loudly on purpose"
    )]

    use ixtick_core::QName;
    use serde_json::json;

    use super::*;

    const DOCUMENT: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml"
        xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
        xmlns:xbrli="http://www.xbrl.org/2003/instance"
        xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
        xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
        xmlns:e="http://example.com/e"><body>
        <ix:header><ix:resources>
        <xbrli:context id="c-1"><xbrli:entity><xbrli:identifier scheme="s">1</xbrli:identifier></xbrli:entity>
        <xbrli:period><xbrli:forever/></xbrli:period>
        <xbrli:scenario><xbrldi:typedMember dimension="e:Axis"><e:Key>A-1</e:Key></xbrldi:typedMember></xbrli:scenario></xbrli:context>
        <xbrli:unit id="u"><xbrli:divide>
        <xbrli:unitNumerator><xbrli:measure>iso4217:USD</xbrli:measure><xbrli:measure>e:Pure</xbrli:measure></xbrli:unitNumerator>
        <xbrli:unitDenominator><xbrli:measure>xbrli:shares</xbrli:measure></xbrli:unitDenominator>
        </xbrli:divide></xbrli:unit>
        </ix:resources></ix:header>
        <ix:nonFraction name="e:Ratio" contextRef="c-1" unitRef="u" decimals="INF">2</ix:nonFraction>
        <ix:fraction name="e:F" contextRef="c-1" unitRef="u"/>
        </body></html>"#;

    fn report(document: &str) -> Report {
        ixtick_core::read_inline(document.as_bytes()).unwrap()
    }

    #[test]
    fn writes_forever_periods_typed_dimensions_and_divided_units() {
        let report = report(DOCUMENT);
        let output = serde_json::to_value(
            Extraction::new(
                &report,
                &report.facts,
                &Documents::single(DOCUMENT.as_bytes()),
                "d.htm".into(),
                None,
            )
            .unwrap(),
        )
        .unwrap();
        let fact = &output["facts"][0];
        assert_eq!(fact["period"], json!({ "forever": true }));
        assert_eq!(fact["dimensions"], json!({ "e:Axis": "A-1" }));
        assert_eq!(fact["unit"], "e:Pure*iso4217:USD/xbrli:shares");
        assert_eq!(fact["decimals"], "INF");
        assert_eq!(output["warnings"][0]["type"], "unsupported_element");
        assert_eq!(output["warnings"][0]["element"], "ix:fraction");
        assert_eq!(output["namespaces"]["e"], "http://example.com/e");
    }

    #[test]
    fn writes_names_without_prefix_and_attribute_warnings() {
        let mut names = Names::default();
        assert_eq!(names.name(&QName::new("", "local")).unwrap(), "local");
        assert_eq!(
            names
                .name(&QName::new("http://example.com/n", "local"))
                .unwrap(),
            "{http://example.com/n}local"
        );
        let warning = warning_output(&Warning::UnsupportedAttribute {
            element: QName::new("http://www.xbrl.org/2013/inlineXBRL", "nonFraction")
                .with_prefix("ix"),
            attribute: "target".into(),
        });
        assert_eq!(
            (
                warning.kind,
                warning.element.as_deref(),
                warning.attribute.as_deref()
            ),
            (
                "unsupported_attribute",
                Some("ix:nonFraction"),
                Some("target")
            )
        );
    }

    #[test]
    fn rejects_references_the_report_does_not_hold() {
        let mut report = report(DOCUMENT);
        report.facts.truncate(1);
        report.units.clear();
        let error = Extraction::new(
            &report,
            &report.facts,
            &Documents::single(b""),
            "d.htm".into(),
            None,
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "fact refers to unknown unit `u`");
        report.contexts.clear();
        let error = Extraction::new(
            &report,
            &report.facts,
            &Documents::single(b""),
            "d.htm".into(),
            None,
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "fact refers to unknown context `c-1`");
    }

    #[test]
    fn facts_without_inline_source_have_no_source() {
        let mut report = report(DOCUMENT);
        report.facts.truncate(1);
        report.facts[0].inline = None;
        let output = serde_json::to_value(
            Extraction::new(
                &report,
                &report.facts,
                &Documents::single(b""),
                "d.htm".into(),
                None,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(output["facts"][0].get("source"), None);
        assert_eq!(output["facts"][0].get("inline"), None);
    }
}
