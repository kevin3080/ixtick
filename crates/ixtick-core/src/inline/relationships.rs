//! Reads `ix:relationship`, checks where its references lead, and decides which
//! relationships, footnotes and facts belong to the target document being read.

use std::collections::{HashMap, HashSet};

use quick_xml::events::BytesStart;
use rust_decimal::Decimal;

use super::ReportBuilder;
use crate::{
    error::{Error, Result},
    model::{Finding, Relationship, Rule, Warning},
    xml::{
        XmlReader,
        names::{self, ix::Element},
    },
};

const ELEMENT: &str = "ix:relationship";

/// A relationship as read, with where it was, until every identifier is known.
#[derive(Debug)]
pub(super) struct PendingRelationship {
    relationship: Relationship,
    position: u64,
}

impl ReportBuilder<'_> {
    /// Reads the `ix:relationship` whose start tag was just read.
    pub(super) fn read_relationship(
        &mut self,
        reader: &mut XmlReader<'_>,
        start: &BytesStart<'_>,
    ) -> Result<()> {
        self.check_attributes(reader, start, Element::Relationship)?;
        let position = reader.event_start();
        let references = |name| -> Result<Vec<String>> {
            let value = reader.required_attribute(start, ELEMENT, name)?;
            Ok(value.split_ascii_whitespace().map(str::to_owned).collect())
        };
        let from = references(names::FROM_REFS)?;
        let to = references(names::TO_REFS)?;
        let uri = |name, default: &str| -> Result<String> {
            Ok(reader
                .attribute(start, name)?
                .map_or_else(|| default.to_owned(), |value| value.trim().to_owned()))
        };
        let arcrole = uri(names::ARCROLE, Relationship::FACT_FOOTNOTE)?;
        let link_role = uri(names::LINK_ROLE, Relationship::DEFAULT_LINK_ROLE)?;
        let order = reader
            .attribute(start, names::ORDER)?
            .map(|order| {
                order
                    .trim()
                    .parse::<Decimal>()
                    .map_err(|_unparsable| Error::InvalidAttribute {
                        element: ELEMENT,
                        attribute: "order",
                        value: order.clone(),
                        position,
                    })
            })
            .transpose()?;
        reader.skip()?;
        self.relationships.push(PendingRelationship {
            relationship: Relationship {
                arcrole,
                link_role,
                from,
                to,
                order,
            },
            position,
        });
        Ok(())
    }

    /// Records the relationships whose references lead nowhere or mix footnotes with
    /// facts, then adds them to the report. Every fact must have been read.
    pub(super) fn check_relationships(&mut self) {
        let facts: HashSet<&str> = self
            .report
            .facts
            .iter()
            .filter_map(|fact| fact.id.as_deref())
            .chain(self.unsupported_fact_ids.iter().map(String::as_str))
            .collect();
        let footnotes: HashSet<&str> = self
            .report
            .footnotes
            .iter()
            .map(|footnote| footnote.id.as_str())
            .collect();
        let mut findings = Vec::new();
        for pending in &self.relationships {
            let relationship = &pending.relationship;
            let mut find = |rule, message: String| {
                findings.push(Finding::new(rule, message, Some(pending.position)));
            };
            for from in relationship
                .from
                .iter()
                .filter(|from| !facts.contains(from.as_str()))
            {
                let message = format!("ix:relationship starts from `{from}`, which is not a fact");
                find(Rule::DanglingRelationshipFromRef, message);
            }
            let leads_nowhere =
                |to: &&String| !facts.contains(to.as_str()) && !footnotes.contains(to.as_str());
            for to in relationship.to.iter().filter(leads_nowhere) {
                let message = format!(
                    "ix:relationship leads to `{to}`, which is neither a footnote nor a fact"
                );
                find(Rule::DanglingRelationshipToRef, message);
            }
            let to: HashSet<&str> = relationship.to.iter().map(String::as_str).collect();
            for both in relationship
                .from
                .iter()
                .filter(|from| to.contains(from.as_str()))
            {
                let message = format!("ix:relationship has `{both}` in both fromRefs and toRefs");
                find(Rule::RelationshipCrossDuplication, message);
            }
            let to_footnote = relationship
                .to
                .iter()
                .any(|to| footnotes.contains(to.as_str()));
            let to_fact = relationship.to.iter().any(|to| facts.contains(to.as_str()));
            if to_footnote && to_fact {
                let message = "ix:relationship leads to footnotes and facts at once".to_owned();
                find(Rule::RelationshipMixedToRefs, message);
            }
        }
        self.findings.extend(findings);
        self.report.relationships = std::mem::take(&mut self.relationships)
            .into_iter()
            .map(|pending| pending.relationship)
            .collect();
    }

    /// Keeps what belongs to the target document being read. A relationship belongs
    /// to the target documents of the facts it starts from, and keeps only those
    /// facts; a footnote belongs where a relationship leads to it; and a fact a
    /// relationship leads to is copied into the target document of the relationship.
    /// Copying is not transitive: the relationships of a copied fact stay in its own
    /// target document, as each relationship is placed by the facts it starts from.
    pub(super) fn keep_target_facts(&mut self) {
        let targets = std::mem::take(&mut self.fact_targets);
        let in_target: Vec<bool> = targets
            .iter()
            .map(|target| target.as_deref() == self.target)
            .collect();
        let kept: HashSet<String> = self
            .report
            .facts
            .iter()
            .zip(&in_target)
            .filter(|(_, in_target)| **in_target)
            .filter_map(|(fact, _)| fact.id.clone())
            .collect();
        self.report.relationships.retain_mut(|relationship| {
            relationship.from.retain(|from| kept.contains(from));
            !relationship.from.is_empty()
        });
        let led_to: HashSet<&str> = self
            .report
            .relationships
            .iter()
            .flat_map(|relationship| &relationship.to)
            .map(String::as_str)
            .collect();
        self.report
            .footnotes
            .retain(|footnote| led_to.contains(footnote.id.as_str()));
        let copied: Vec<bool> = self
            .report
            .facts
            .iter()
            .map(|fact| fact.id.as_deref().is_some_and(|id| led_to.contains(id)))
            .collect();
        let mut others: Vec<(Option<String>, usize)> = Vec::new();
        let mut positions: HashMap<Option<String>, usize> = HashMap::new();
        let mut keep = Vec::with_capacity(targets.len());
        for ((target, in_target), copied) in targets.into_iter().zip(in_target).zip(copied) {
            keep.push(in_target || copied);
            if in_target || copied {
                continue;
            }
            if let Some((_, count)) = positions
                .get(&target)
                .and_then(|&index| others.get_mut(index))
            {
                *count = count.saturating_add(1);
            } else {
                positions.insert(target.clone(), others.len());
                others.push((target, 1));
            }
        }
        let mut keep = keep.into_iter();
        self.report.facts.retain(|_| keep.next().unwrap_or(false));
        self.report.warnings.extend(
            others
                .into_iter()
                .map(|(target, facts)| Warning::OtherTarget { target, facts }),
        );
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;

    use crate::{
        Error, Report, Result, Rule, Warning, inline::Reader, model::Relationship,
        transform::TransformRegistry,
    };

    fn read_target(resources: &str, body: &str, target: Option<&str>) -> Result<Report> {
        let html = format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml"
                xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
                xmlns:xbrli="http://www.xbrl.org/2003/instance"
                xmlns:link="http://www.xbrl.org/2003/linkbase"
                xmlns:xlink="http://www.w3.org/1999/xlink"
                xmlns:ex="http://example.com" xml:lang="en"><body>
                <ix:header>
                    <ix:references><link:schemaRef xlink:type="simple" xlink:href="s.xsd"/></ix:references>
                    <ix:references target="a"><link:schemaRef xlink:type="simple" xlink:href="s.xsd"/></ix:references>
                    <ix:resources>
                        <xbrli:context id="c">
                            <xbrli:entity><xbrli:identifier scheme="s">1</xbrli:identifier></xbrli:entity>
                            <xbrli:period><xbrli:instant>2026-12-31</xbrli:instant></xbrli:period>
                        </xbrli:context>
                        {resources}
                    </ix:resources>
                </ix:header>{body}</body></html>"#
        );
        let reader = Reader::new(TransformRegistry::xbrl_international());
        match target {
            Some(target) => reader.with_target(target).read(html.as_bytes()),
            None => reader.read(html.as_bytes()),
        }
    }

    fn read(resources: &str, body: &str) -> Result<Report> {
        read_target(resources, body, None)
    }

    fn rules(resources: &str, body: &str) -> Vec<Rule> {
        let report = read(resources, body).unwrap();
        report.findings.iter().map(|finding| finding.rule).collect()
    }

    fn fact(id: &str) -> String {
        format!(r#"<ix:nonNumeric id="{id}" name="ex:{id}" contextRef="c">{id}</ix:nonNumeric>"#)
    }

    fn ids(report: &Report) -> Vec<&str> {
        report
            .facts
            .iter()
            .filter_map(|fact| fact.id.as_deref())
            .collect()
    }

    const NOTE: &str = r#"<ix:footnote id="n">Note</ix:footnote>"#;

    #[test]
    fn relationships_and_footnotes_take_their_defaults() {
        let body = format!("{}{NOTE}", fact("f"));
        let report = read(r#"<ix:relationship fromRefs=" f " toRefs="n"/>"#, &body).unwrap();
        assert_eq!(report.findings, []);
        assert_eq!(
            report.relationships,
            [Relationship {
                arcrole: Relationship::FACT_FOOTNOTE.to_owned(),
                link_role: Relationship::DEFAULT_LINK_ROLE.to_owned(),
                from: vec!["f".to_owned()],
                to: vec!["n".to_owned()],
                order: None,
            }]
        );
        let footnote = report.footnote("n").unwrap();
        assert_eq!(footnote.role, crate::Footnote::DEFAULT_ROLE);
        assert_eq!(footnote.language.as_deref(), Some("en"));
        assert_eq!(footnote.title, None);
        assert_eq!(footnote.content, "Note");
        assert_eq!(
            report.footnotes_of(report.facts.first().unwrap()),
            [footnote]
        );
    }

    #[test]
    fn relationships_and_footnotes_keep_what_they_declare() {
        let resources = r#"<ix:relationship fromRefs="f g" toRefs="n m" arcrole="urn:a"
            linkRole="urn:l" order="2.50"/><ix:relationship fromRefs="f" toRefs="n"/>"#;
        let body = format!(
            r#"{}{}<ix:footnote id="n" footnoteRole="urn:r" title="T" xml:lang="fr">A <b>b</b>
            </ix:footnote><ix:footnote id="m">M</ix:footnote>"#,
            fact("f"),
            fact("g")
        );
        let report = read(resources, &body).unwrap();
        let first = report.relationships.first().unwrap();
        assert_eq!(
            (first.arcrole.as_str(), first.link_role.as_str()),
            ("urn:a", "urn:l")
        );
        assert_eq!(first.order, Some(Decimal::new(250, 2)));
        let footnote = report.footnote("n").unwrap();
        assert_eq!(footnote.role, "urn:r");
        assert_eq!(footnote.title.as_deref(), Some("T"));
        assert_eq!(footnote.language.as_deref(), Some("fr"));
        assert!(footnote.content.contains("<b"), "{}", footnote.content);
        let notes: Vec<&str> = report
            .footnotes_of(report.facts.first().unwrap())
            .iter()
            .map(|footnote| footnote.id.as_str())
            .collect();
        assert_eq!(notes, ["n", "m"]);
        assert_eq!(report.footnotes_of(report.facts.get(1).unwrap()).len(), 2);
    }

    #[test]
    fn a_fact_without_an_identifier_has_no_footnotes() {
        let body = r#"<ix:nonNumeric name="ex:Text" contextRef="c">t</ix:nonNumeric>"#;
        let report = read("", body).unwrap();
        assert_eq!(
            report.footnotes_of(report.facts.first().unwrap()),
            Vec::<&crate::Footnote>::new()
        );
    }

    #[test]
    fn malformed_relationships_are_errors() {
        let body = format!("{}{NOTE}", fact("f"));
        assert!(matches!(
            read(
                r#"<ix:relationship fromRefs="f" toRefs="n" order="first"/>"#,
                &body
            ),
            Err(Error::InvalidAttribute {
                attribute: "order",
                ..
            })
        ));
        assert!(matches!(
            read(r#"<ix:relationship toRefs="n"/>"#, &body),
            Err(Error::MissingAttribute {
                attribute: "fromRefs",
                ..
            })
        ));
    }

    #[test]
    fn references_must_lead_to_facts_and_footnotes() {
        let body = format!("{}{}{NOTE}", fact("f"), fact("g"));
        assert_eq!(
            rules(r#"<ix:relationship fromRefs="x n" toRefs="f"/>"#, &body),
            [
                Rule::DanglingRelationshipFromRef,
                Rule::DanglingRelationshipFromRef
            ]
        );
        assert_eq!(
            rules(r#"<ix:relationship fromRefs="f" toRefs="y"/>"#, &body),
            [Rule::DanglingRelationshipToRef]
        );
        assert_eq!(
            rules(r#"<ix:relationship fromRefs="f g" toRefs="g"/>"#, &body),
            [Rule::RelationshipCrossDuplication]
        );
        assert_eq!(
            rules(r#"<ix:relationship fromRefs="f" toRefs="n g"/>"#, &body),
            [Rule::RelationshipMixedToRefs]
        );
    }

    #[test]
    fn unsupported_facts_can_be_referenced() {
        let body = format!(
            r#"{NOTE}<ix:fraction id="q" name="ex:F" contextRef="c"/><ix:tuple id="t" name="ex:T"/>"#
        );
        let report = read(r#"<ix:relationship fromRefs="q t" toRefs="n"/>"#, &body).unwrap();
        assert_eq!(report.findings, []);
    }

    #[test]
    fn relationships_belong_in_resources() {
        let body = format!(
            r#"{}{NOTE}<ix:relationship fromRefs="f" toRefs="n"/>"#,
            fact("f")
        );
        assert_eq!(rules("", &body), [Rule::UnexpectedElement]);
        let resources = r#"<ix:relationship fromRefs="f" toRefs="n" xbrli:x="1"/>"#;
        assert_eq!(
            rules(resources, &format!("{}{NOTE}", fact("f"))),
            [Rule::InvalidAttributeContent]
        );
    }

    #[test]
    fn unused_footnotes_are_left_out() {
        let report = read("", &format!("{}{NOTE}", fact("f"))).unwrap();
        assert_eq!(report.footnotes, []);
    }

    #[test]
    fn relationships_and_their_footnotes_follow_the_facts_they_start_from() {
        let resources = r#"<ix:relationship fromRefs="f g" toRefs="n"/>"#;
        let body = format!(
            r#"{}<ix:nonNumeric id="g" name="ex:Text" contextRef="c" target="a">g</ix:nonNumeric>{NOTE}"#,
            fact("f")
        );
        let default = read(resources, &body).unwrap();
        assert_eq!(default.relationships.first().unwrap().from, ["f"]);
        assert_eq!(default.footnotes.len(), 1);
        let other = read_target(resources, &body, Some("a")).unwrap();
        assert_eq!(other.relationships.first().unwrap().from, ["g"]);
        assert_eq!(other.footnotes.len(), 1);
        assert_eq!(ids(&other), ["g"]);
        let alone = read_target(resources, &format!("{}{NOTE}", fact("f")), Some("a")).unwrap();
        assert_eq!((alone.relationships.len(), alone.footnotes.len()), (0, 0));
    }

    #[test]
    fn explanatory_facts_are_copied_into_the_target_of_their_source_only() {
        let resources = r#"<ix:relationship fromRefs="g" toRefs="f"/>
            <ix:relationship fromRefs="f" toRefs="e"/>"#;
        let body = format!(
            r#"{}{}<ix:nonNumeric id="g" name="ex:Text" contextRef="c" target="a">g</ix:nonNumeric>"#,
            fact("f"),
            fact("e")
        );
        let other = read_target(resources, &body, Some("a")).unwrap();
        assert_eq!(ids(&other), ["f", "g"]);
        assert_eq!(other.relationships.len(), 1);
        let default = read(resources, &body).unwrap();
        assert_eq!(ids(&default), ["f", "e"]);
        assert_eq!(
            default.warnings,
            [Warning::OtherTarget {
                target: Some("a".to_owned()),
                facts: 1
            }]
        );
    }
}
