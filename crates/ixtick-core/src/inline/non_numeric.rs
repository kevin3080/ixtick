//! Opens and closes `ix:nonNumeric` facts and the `ix:continuation` and `ix:footnote` elements
//! whose content may continue elsewhere in the document.

use quick_xml::events::BytesStart;

use super::{ReportBuilder, content::Content};
use crate::{
    error::{Error, Result},
    limits::Limit,
    model::{Fact, FactValue, Footnote, InlineSource, QName, Rule},
    xml::{
        XmlReader,
        names::{self, ix::Element, xsi},
    },
};

const ELEMENT: &str = "ix:nonNumeric";

/// A text fact whose value is known once its continuation chain is resolved.
#[derive(Debug)]
pub(super) struct TextFact {
    pub(super) fact: usize,
    pub(super) chain: Chain,
    pub(super) format: Option<QName>,
    pub(super) escape: bool,
    pub(super) nil: bool,
}

/// The start of a continuation chain: the content of a fact or footnote and the
/// continuation it is continued at, if any.
#[derive(Debug)]
pub(super) struct Chain {
    pub(super) holder: usize,
    pub(super) content: Content,
    pub(super) continued_at: Option<String>,
    pub(super) position: u64,
}

/// An `ix:continuation`, waiting for the chain that reaches it.
#[derive(Debug)]
pub(super) struct Continuation {
    pub(super) id: String,
    pub(super) chain: Chain,
}

/// An element that can be part of a continuation chain, while its content is read.
#[derive(Debug)]
pub(super) struct Holder {
    index: usize,
    continued_at: Option<String>,
    position: u64,
    kind: HolderKind,
}

#[derive(Debug)]
enum HolderKind {
    Fact {
        fact: usize,
        format: Option<QName>,
        escape: bool,
        nil: bool,
    },
    Continuation {
        id: String,
    },
    Footnote(Footnote),
}

impl ReportBuilder<'_> {
    /// Adds the fact of the `ix:nonNumeric` whose start tag was just read.
    pub(super) fn open_non_numeric(
        &mut self,
        reader: &XmlReader<'_>,
        start: &BytesStart<'_>,
        hidden: bool,
    ) -> Result<Holder> {
        self.check_attributes(reader, start, Element::NonNumeric)?;
        let position = reader.position();
        let offset = reader.event_start();
        let concept =
            reader.resolve_qname(&reader.required_attribute(start, ELEMENT, names::NAME)?)?;
        let context_ref = reader.required_token(start, ELEMENT, names::CONTEXT_REF)?;
        let id = reader.token_attribute(start, names::ID)?;
        let format = reader
            .attribute(start, names::FORMAT)?
            .map(|format| reader.resolve_qname(&format))
            .transpose()?;
        let escape = boolean(reader, start, names::ESCAPE, position)?;
        let nil = boolean(reader, start, xsi::NIL, position)?;
        let continued_at = reader.token_attribute(start, names::CONTINUED_AT)?;
        let fact = self.begin_fact(
            reader,
            start,
            Fact {
                id,
                concept,
                context_ref,
                unit_ref: None,
                value: FactValue::Nil,
                decimals: None,
                language: reader.language(),
                inline: Some(InlineSource {
                    format: format.clone(),
                    scale: None,
                    hidden,
                    escape,
                    offset,
                    document: 0,
                    displayed: None,
                }),
            },
            position,
        )?;
        let kind = HolderKind::Fact {
            fact,
            format,
            escape,
            nil,
        };
        Ok(self.open_holder(kind, continued_at, position))
    }

    /// Registers the `ix:continuation` whose start tag was just read.
    pub(super) fn open_continuation(
        &mut self,
        reader: &XmlReader<'_>,
        start: &BytesStart<'_>,
    ) -> Result<Holder> {
        self.check_attributes(reader, start, Element::Continuation)?;
        let position = reader.position();
        let id = reader.required_token(start, "ix:continuation", names::ID)?;
        self.register_element_id(reader, &id)?;
        let continued_at = reader.token_attribute(start, names::CONTINUED_AT)?;
        Ok(self.open_holder(HolderKind::Continuation { id }, continued_at, position))
    }

    /// Registers the `ix:footnote` whose start tag was just read. Its content is known
    /// once its continuation chain is resolved.
    pub(super) fn open_footnote(
        &mut self,
        reader: &XmlReader<'_>,
        start: &BytesStart<'_>,
    ) -> Result<Holder> {
        self.check_attributes(reader, start, Element::Footnote)?;
        if reader.language().is_none() {
            let message = "ix:footnote must have a language: no xml:lang is in scope".to_owned();
            self.find(
                Rule::FootnoteWithoutXmlLangInScope,
                message,
                Some(reader.event_start()),
            );
        }
        let position = reader.position();
        let id = reader.required_token(start, "ix:footnote", names::ID)?;
        self.register_element_id(reader, &id)?;
        let footnote = Footnote {
            id,
            role: reader.attribute(start, names::FOOTNOTE_ROLE)?.map_or_else(
                || Footnote::DEFAULT_ROLE.to_owned(),
                |role| role.trim().to_owned(),
            ),
            language: reader.language(),
            title: reader.attribute(start, names::TITLE)?,
            content: String::new(),
        };
        let continued_at = reader.token_attribute(start, names::CONTINUED_AT)?;
        Ok(self.open_holder(HolderKind::Footnote(footnote), continued_at, position))
    }

    /// Opens an element that can be part of a continuation chain, recording which such
    /// elements it is nested in.
    fn open_holder(
        &mut self,
        kind: HolderKind,
        continued_at: Option<String>,
        position: u64,
    ) -> Holder {
        let index = self.holder_ancestors.len();
        self.holder_ancestors.push(self.open_holders.clone());
        self.open_holders.push(index);
        Holder {
            index,
            continued_at,
            position,
            kind,
        }
    }

    /// Keeps the content of the innermost open holder, whose end tag was just read,
    /// until its continuation chain is resolved.
    pub(super) fn close_holder(&mut self, holder: Holder, content: Content) -> Result<()> {
        self.open_holders.pop();
        // The elements around it hold its content too.
        if !self.open_holders.is_empty() {
            let bytes = content.text.len().saturating_add(content.html.len());
            self.nested_text = self.nested_text.saturating_add(bytes);
            self.limits
                .check(Limit::NestedTextBytes, self.nested_text)?;
        }
        let chain = Chain {
            holder: holder.index,
            content,
            continued_at: holder.continued_at,
            position: holder.position,
        };
        match holder.kind {
            HolderKind::Fact {
                fact,
                format,
                escape,
                nil,
            } => self.text_facts.push(TextFact {
                fact,
                chain,
                format,
                escape,
                nil,
            }),
            HolderKind::Continuation { id } => self.continuations.push(Continuation { id, chain }),
            HolderKind::Footnote(footnote) => self.footnotes.push((footnote, chain)),
        }
        Ok(())
    }
}

fn boolean(
    reader: &XmlReader<'_>,
    start: &BytesStart<'_>,
    name: names::Name,
    position: u64,
) -> Result<bool> {
    match reader.token_attribute(start, name)?.as_deref() {
        None | Some("false" | "0") => Ok(false),
        Some("true" | "1") => Ok(true),
        Some(other) => Err(Error::InvalidAttribute {
            element: ELEMENT,
            attribute: name.local_name,
            value: other.to_owned(),
            position,
        }),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Error, Limit, Limits, Report, Result, Warning, inline::Reader, model::FactValue,
        transform::TransformRegistry,
    };

    fn read(body: &str) -> Result<Report> {
        read_with(body, Limits::default())
    }

    fn read_with(body: &str, limits: Limits) -> Result<Report> {
        let html = format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml"
                xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
                xmlns:ixt="http://www.xbrl.org/inlineXBRL/transformation/2020-02-12"
                xmlns:xbrli="http://www.xbrl.org/2003/instance"
                xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
                xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
                xmlns:dei="http://xbrl.sec.gov/dei/2025"><body>{body}
                <ix:header>
                    <ix:hidden><ix:nonNumeric name="dei:Hidden" contextRef="c-1">h</ix:nonNumeric></ix:hidden>
                    <ix:resources>
                        <xbrli:context id="c-1">
                            <xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">1</xbrli:identifier></xbrli:entity>
                            <xbrli:period><xbrli:instant>2026-09-26</xbrli:instant></xbrli:period>
                        </xbrli:context>
                        <xbrli:unit id="usd"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
                    </ix:resources>
                </ix:header></body></html>"#
        );
        Reader::new(TransformRegistry::xbrl_international())
            .with_limits(limits)
            .read(html.as_bytes())
    }

    fn values(report: &Report) -> Vec<(String, String)> {
        report
            .facts
            .iter()
            .map(|fact| {
                let value = match &fact.value {
                    FactValue::Text(text) => text.clone(),
                    FactValue::Numeric(number) => number.to_string(),
                    FactValue::Nil => "nil".to_owned(),
                };
                (fact.concept.local_name().to_owned(), value)
            })
            .collect()
    }

    fn value(body: &str) -> String {
        let report = read(body).unwrap();
        values(&report).into_iter().next().unwrap().1
    }

    #[test]
    fn text_keeps_whitespace_and_dissolves_markup() {
        let body = r#"<ix:nonNumeric name="dei:Text" contextRef="c-1"> Apple <b>Inc.</b>&#160;&amp; co </ix:nonNumeric>"#;
        assert_eq!(value(body), " Apple Inc.\u{a0}& co ");
    }

    #[test]
    fn escaped_content_serializes_xhtml() {
        let body = r#"<ix:nonNumeric name="dei:Block" contextRef="c-1" escape="true"><div xmlns:x="urn:x" style="a&amp;b" id="d"><p>1 &lt; 2 &gt; 0 "q"</p><br/><td></td><img src="i.png"/></div></ix:nonNumeric>"#;
        assert_eq!(
            value(body),
            r#"<div id="d" style="a&amp;b"><p>1 &lt; 2 &gt; 0 "q"</p><br/><td></td><img src="i.png"/></div>"#
        );
    }

    #[test]
    fn nested_facts_are_read_and_dissolved_in_the_text() {
        let body = r#"<ix:nonNumeric name="dei:Outer" contextRef="c-1" escape="true"><p>Sales were $<ix:nonFraction name="dei:Sales" contextRef="c-1" unitRef="usd" decimals="0">5</ix:nonFraction> and <ix:nonNumeric name="dei:Inner" contextRef="c-1"><i>more</i></ix:nonNumeric>.</p></ix:nonNumeric>"#;
        let report = read(body).unwrap();
        assert_eq!(
            values(&report),
            [
                (
                    "Outer".to_owned(),
                    "<p>Sales were $5 and <i>more</i>.</p>".to_owned()
                ),
                ("Sales".to_owned(), "5".to_owned()),
                ("Inner".to_owned(), "more".to_owned()),
                ("Hidden".to_owned(), "h".to_owned()),
            ]
        );
        assert!(report.facts.last().unwrap().inline.as_ref().unwrap().hidden);
    }

    #[test]
    fn excluded_content_is_left_out_but_its_facts_are_read() {
        let body = r#"<ix:nonNumeric name="dei:Text" contextRef="c-1">Kept <ix:exclude>dropped <ix:nonNumeric name="dei:Excluded" contextRef="c-1">x</ix:nonNumeric></ix:exclude>too</ix:nonNumeric>"#;
        let report = read(body).unwrap();
        let values = values(&report);
        assert_eq!(
            values.get(..2).unwrap(),
            [
                ("Text".to_owned(), "Kept too".to_owned()),
                ("Excluded".to_owned(), "x".to_owned())
            ]
        );
    }

    #[test]
    fn formats_and_nil_values() {
        let date = r#"<ix:nonNumeric name="dei:Date" contextRef="c-1" format="ixt:date-monthname-day-year-en"> September 26, <b>2026</b> </ix:nonNumeric>"#;
        assert_eq!(value(date), "2026-09-26");
        let report = read(date).unwrap();
        let displayed = report
            .facts
            .first()
            .unwrap()
            .inline
            .as_ref()
            .unwrap()
            .displayed
            .as_deref();
        assert_eq!(displayed, Some(" September 26, 2026 "));
        let nil =
            r#"<ix:nonNumeric name="dei:Nil" contextRef="c-1" xsi:nil="true"></ix:nonNumeric>"#;
        assert_eq!(value(nil), "nil");
        let invalid = r#"<ix:nonNumeric name="dei:Date" contextRef="c-1" format="ixt:date-monthname-day-year-en"></ix:nonNumeric>"#;
        assert!(matches!(read(invalid), Err(Error::Transform { .. })));
        let escape =
            r#"<ix:nonNumeric name="dei:X" contextRef="c-1" escape="yes">x</ix:nonNumeric>"#;
        assert!(matches!(
            read(escape),
            Err(Error::InvalidAttribute {
                attribute: "escape",
                ..
            })
        ));
    }

    #[test]
    fn continuations_are_joined_in_chain_order() {
        let body = r#"
            <ix:continuation id="c2">three</ix:continuation>
            <ix:nonNumeric name="dei:Text" contextRef="c-1" continuedAt="c1" escape="true">one </ix:nonNumeric>
            <ix:continuation id="c1" continuedAt="c2"><b>two</b> </ix:continuation>"#;
        assert_eq!(value(body), "one <b>two</b> three");
    }

    fn continued_at(target: &str) -> String {
        format!(
            r#"<ix:nonNumeric id="f" name="dei:T" contextRef="c-1" continuedAt="{target}">a</ix:nonNumeric>"#
        )
    }

    #[test]
    fn rejects_continuations_that_do_not_exist() {
        assert!(
            matches!(read(&continued_at("none")), Err(Error::DanglingContinuation { id, .. }) if id == "none")
        );
        assert!(matches!(
            read(&continued_at("f")),
            Err(Error::DanglingContinuation { .. })
        ));
    }

    #[test]
    fn rejects_continuation_cycles() {
        let cycle = format!(
            r#"{}<ix:continuation id="a" continuedAt="b">1</ix:continuation><ix:continuation id="b" continuedAt="a">2</ix:continuation>"#,
            continued_at("a")
        );
        assert!(matches!(read(&cycle), Err(Error::ContinuationReused { id, .. }) if id == "a"));
    }

    #[test]
    fn rejects_unreferenced_continuations() {
        let orphan = r#"<ix:continuation id="o" continuedAt="o">x</ix:continuation>"#;
        assert!(
            matches!(read(orphan), Err(Error::UnreferencedContinuation { id, .. }) if id == "o")
        );
    }

    #[test]
    fn rejects_continuations_nested_in_their_fact() {
        let nested = r#"<ix:nonNumeric name="dei:T" contextRef="c-1" continuedAt="n">a<ix:continuation id="n">b</ix:continuation></ix:nonNumeric>"#;
        assert!(matches!(
            read(nested),
            Err(Error::NestedContinuation { .. })
        ));
    }

    #[test]
    fn rejects_continuations_that_reuse_an_id() {
        let duplicate = format!(
            r#"{}<ix:continuation id="f">x</ix:continuation>"#,
            continued_at("f")
        );
        assert!(matches!(read(&duplicate), Err(Error::DuplicateId { id, .. }) if id == "f"));
    }

    #[test]
    fn text_facts_take_the_language_in_scope() {
        let body = r#"<div xml:lang="en-US"><ix:nonNumeric name="dei:A" contextRef="c-1">a</ix:nonNumeric>
            <ix:nonNumeric name="dei:B" contextRef="c-1" xml:lang="es">b</ix:nonNumeric></div>
            <ix:nonNumeric name="dei:C" contextRef="c-1">c</ix:nonNumeric>
            <ix:nonFraction name="dei:D" contextRef="c-1" unitRef="usd" decimals="0" xml:lang="en">1</ix:nonFraction>"#;
        let report = read(body).unwrap();
        let languages: Vec<(&str, Option<&str>)> = report
            .facts
            .iter()
            .map(|fact| (fact.concept.local_name(), fact.language.as_deref()))
            .collect();
        assert_eq!(
            languages,
            [
                ("A", Some("en-US")),
                ("B", Some("es")),
                ("C", None),
                ("D", None),
                ("Hidden", None)
            ]
        );
    }

    #[test]
    fn footnotes_need_a_language_in_scope() {
        let rules = |body: &str| -> Vec<crate::Rule> {
            read(body)
                .unwrap()
                .findings
                .iter()
                .map(|finding| finding.rule)
                .filter(|rule| *rule == crate::Rule::FootnoteWithoutXmlLangInScope)
                .collect()
        };
        assert_eq!(
            rules(r#"<ix:footnote id="f">Note</ix:footnote>"#),
            [crate::Rule::FootnoteWithoutXmlLangInScope]
        );
        assert_eq!(
            rules(r#"<div xml:lang="en"><ix:footnote id="f">Note</ix:footnote></div>"#),
            []
        );
    }

    #[test]
    fn footnote_chains_are_checked() {
        let body = r#"<ix:footnote id="fn" continuedAt="more">Note</ix:footnote><ix:continuation id="more">s</ix:continuation>"#;
        assert_eq!(values(&read(body).unwrap()).len(), 1);
        let dangling = r#"<ix:footnote id="fn" continuedAt="none">Note</ix:footnote>"#;
        assert!(matches!(
            read(dangling),
            Err(Error::DanglingContinuation { .. })
        ));
    }

    #[test]
    fn footnotes_must_have_an_id() {
        assert!(matches!(
            read("<ix:footnote>Note</ix:footnote>"),
            Err(Error::MissingAttribute {
                element: "ix:footnote",
                attribute: "id",
                ..
            })
        ));
    }

    #[test]
    fn exclude_must_be_inside_a_text_element() {
        let body = "<p>a <ix:exclude>b</ix:exclude></p>";
        assert!(matches!(
            read(body),
            Err(Error::InvalidContent {
                element: "ix:exclude",
                ..
            })
        ));
    }

    #[test]
    fn requires_name_and_context() {
        for (body, attribute) in [
            (
                r#"<ix:nonNumeric contextRef="c-1">x</ix:nonNumeric>"#,
                "name",
            ),
            (
                r#"<ix:nonNumeric name="dei:X">x</ix:nonNumeric>"#,
                "contextRef",
            ),
            ("<ix:continuation>x</ix:continuation>", "id"),
        ] {
            assert!(
                matches!(read(body), Err(Error::MissingAttribute { attribute: actual, .. }) if actual == attribute),
                "{attribute}"
            );
        }
        let unknown = r#"<ix:nonNumeric name="dei:X" contextRef="c-9">x</ix:nonNumeric>"#;
        assert!(matches!(read(unknown), Err(Error::UnknownContext { .. })));
    }

    #[test]
    fn tuples_are_dissolved_and_fractions_skipped_with_warnings() {
        let body = r#"<ix:nonNumeric name="dei:Text" contextRef="c-1">a<ix:tuple name="dei:T">b</ix:tuple><ix:fraction name="dei:F">c</ix:fraction>d</ix:nonNumeric>"#;
        let report = read(body).unwrap();
        assert_eq!(values(&report).first().unwrap().1, "abd");
        assert!(matches!(
            report.warnings.as_slice(),
            [
                Warning::UnsupportedElement { .. },
                Warning::UnsupportedElement { .. }
            ]
        ));
    }

    #[test]
    fn enforces_the_text_limit_on_content_and_chains() {
        let limits = Limits {
            max_text_bytes: 8,
            ..Limits::default()
        };
        let long = r#"<ix:nonNumeric name="dei:T" contextRef="c-1" escape="true"><b>12345</b></ix:nonNumeric>"#;
        let chained = r#"<ix:nonNumeric name="dei:T" contextRef="c-1" continuedAt="k">12345</ix:nonNumeric><ix:continuation id="k">6789</ix:continuation>"#;
        for body in [long, chained] {
            assert!(
                matches!(
                    read_with(body, limits),
                    Err(Error::LimitExceeded {
                        limit: Limit::TextBytes,
                        ..
                    })
                ),
                "{body}"
            );
        }
    }
}
