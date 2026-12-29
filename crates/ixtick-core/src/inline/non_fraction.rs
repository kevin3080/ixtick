//! Reads `ix:nonFraction` elements, including nested ones, into numeric facts.

use quick_xml::events::{BytesStart, Event};

use super::{
    ReportBuilder,
    number::{NumberError, Presentation},
};
use crate::{
    error::{Error, Result},
    model::{Decimals, Fact, FactValue, InlineSource, QName, Warning},
    xml::{
        XmlReader,
        names::{self, ix::Element, xsi},
    },
};

const ELEMENT: &str = "ix:nonFraction";

/// What a nested `ix:nonFraction` shares with the element around it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Displayed {
    pub(super) text: String,
    format: Option<QName>,
    scale: i32,
    unit_ref: String,
    nil: bool,
}

/// An `ix:nonFraction` whose end tag has not been read yet.
struct Open {
    fact: usize,
    position: u64,
    negative: bool,
    /// What it shares with the fact nested in it, without the text.
    shared: Displayed,
    text: String,
    nested: Option<Displayed>,
}

impl ReportBuilder<'_> {
    /// Reads the `ix:nonFraction` whose start tag was just read, and any fact nested
    /// in it, adding them to the report in document order. The facts around the one
    /// being read are kept in a `Vec`, not on the call stack, because the document
    /// decides how many there are.
    pub(super) fn read_non_fraction(
        &mut self,
        reader: &mut XmlReader<'_>,
        start: &BytesStart<'_>,
        hidden: bool,
    ) -> Result<Displayed> {
        let mut around = Vec::new();
        let mut current = self.open_non_fraction(reader, start, hidden)?;
        loop {
            let event = reader.next()?;
            match &event {
                Event::Start(child)
                    if reader.element(child) == Some(Element::NonFraction)
                        && current.nested.is_none() =>
                {
                    let nested = self.open_non_fraction(reader, child, hidden)?;
                    around.push(std::mem::replace(&mut current, nested));
                }
                Event::Start(_) => {
                    return Err(invalid_content(
                        "only text or a single nested ix:nonFraction is allowed",
                        current.position,
                    ));
                }
                Event::End(_) => {
                    let displayed = self.close_non_fraction(current)?;
                    current = match around.pop() {
                        Some(outer) => Open {
                            nested: Some(displayed),
                            ..outer
                        },
                        None => return Ok(displayed),
                    };
                }
                Event::Eof => return Err(reader.unexpected_eof()),
                _ => reader.push_text(&mut current.text, &event)?,
            }
        }
    }

    /// Adds the fact of the `ix:nonFraction` whose start tag was just read; its value
    /// is set when it is closed.
    fn open_non_fraction(
        &mut self,
        reader: &XmlReader<'_>,
        start: &BytesStart<'_>,
        hidden: bool,
    ) -> Result<Open> {
        self.check_attributes(reader, start, Element::NonFraction)?;
        let position = reader.position();
        let offset = reader.event_start();
        let attribute = |name| reader.attribute(start, name);
        let concept =
            reader.resolve_qname(&reader.required_attribute(start, ELEMENT, names::NAME)?)?;
        let context_ref = reader.required_token(start, ELEMENT, names::CONTEXT_REF)?;
        let unit_ref = reader.required_token(start, ELEMENT, names::UNIT_REF)?;
        let id = reader.token_attribute(start, names::ID)?;
        let format = attribute(names::FORMAT)?
            .map(|format| reader.resolve_qname(&format))
            .transpose()?;
        let scale = attribute(names::SCALE)?
            .map(|scale| parse_attribute(&scale, "scale", position))
            .transpose()?;
        let negative = is_negative(attribute(names::SIGN)?.as_deref(), position)?;
        let nil = match attribute(xsi::NIL)?.as_deref() {
            None | Some("false" | "0") => false,
            Some("true" | "1") => true,
            Some(other) => return Err(invalid_attribute("nil", other, position)),
        };
        let decimals = attribute(names::DECIMALS)?
            .map(|decimals| parse_attribute::<Decimals>(&decimals, "decimals", position))
            .transpose()?;
        let precision = attribute(names::PRECISION)?.is_some();
        check_accuracy(nil, decimals.is_some(), precision, position)?;
        if precision {
            self.report.warnings.push(Warning::UnsupportedAttribute {
                element: reader.element_name(start),
                attribute: names::PRECISION.local_name.to_owned(),
            });
        }

        let fact = self.begin_fact(
            reader,
            start,
            Fact {
                id,
                concept,
                context_ref,
                unit_ref: Some(unit_ref.clone()),
                value: FactValue::Nil,
                decimals,
                language: None,
                inline: Some(InlineSource {
                    format: format.clone(),
                    scale,
                    hidden,
                    escape: false,
                    offset,
                    document: 0,
                    displayed: None,
                }),
            },
            position,
        )?;
        Ok(Open {
            fact,
            position,
            negative,
            shared: Displayed {
                text: String::new(),
                format,
                scale: scale.unwrap_or(0),
                unit_ref,
                nil,
            },
            text: String::new(),
            nested: None,
        })
    }

    /// Sets the value of the fact of an `ix:nonFraction` whose end tag was just read.
    fn close_non_fraction(&mut self, element: Open) -> Result<Displayed> {
        let Open {
            fact,
            position,
            negative,
            shared,
            text,
            nested,
        } = element;
        let text = displayed_text(&shared, text, nested, position)?;
        let number = if shared.nil {
            None
        } else {
            let presentation = Presentation {
                format: shared.format.as_ref(),
                scale: shared.scale,
                negative,
            };
            let number = presentation
                .value(&text, self.transforms)
                .map_err(|error| number_error(error, shared.scale, position))?;
            Some(number)
        };
        if let Some(fact) = self.report.facts.get_mut(fact) {
            if let Some(inline) = fact.inline.as_mut() {
                inline.displayed = Some(text.clone());
            }
            if let Some(number) = number {
                fact.value = FactValue::Numeric(number);
            }
        }
        Ok(Displayed { text, ..shared })
    }
}

/// The text an `ix:nonFraction` displays: its own, or that of exactly one nested
/// `ix:nonFraction` with nothing else around it, not even whitespace.
fn displayed_text(
    shared: &Displayed,
    text: String,
    nested: Option<Displayed>,
    position: u64,
) -> Result<String> {
    match nested {
        Some(_) if !text.is_empty() => Err(invalid_content(
            "text is not allowed around a nested ix:nonFraction",
            position,
        )),
        Some(nested) => {
            shared.check_nested(&nested, position)?;
            Ok(nested.text)
        }
        None if !shared.nil && text.trim_matches([' ', '\t', '\n', '\r']).is_empty() => Err(
            invalid_content("a fact that is not nil must have content", position),
        ),
        None => Ok(text),
    }
}

impl Displayed {
    fn check_nested(&self, nested: &Self, position: u64) -> Result<()> {
        let mismatch = if self.format != nested.format {
            Some("format")
        } else if self.scale != nested.scale {
            Some("scale")
        } else if self.unit_ref != nested.unit_ref {
            Some("unitRef")
        } else if self.nil != nested.nil {
            Some("nil")
        } else {
            None
        };
        match mismatch {
            Some(attribute) => Err(Error::NestedMismatch {
                attribute,
                position,
            }),
            None => Ok(()),
        }
    }
}

/// Whether the `sign` attribute makes the value negative; `-` is its only valid value.
fn is_negative(sign: Option<&str>, position: u64) -> Result<bool> {
    match sign {
        None => Ok(false),
        Some("-") => Ok(true),
        Some(other) => Err(invalid_attribute("sign", other, position)),
    }
}

/// A nil fact has neither `decimals` nor `precision`; any other has exactly one.
fn check_accuracy(nil: bool, decimals: bool, precision: bool, position: u64) -> Result<()> {
    let conflict = |first, second| Error::ConflictingAttributes {
        element: ELEMENT,
        first,
        second,
        position,
    };
    match (nil, decimals, precision) {
        (true, true, _) => Err(conflict("nil", "decimals")),
        (true, false, true) => Err(conflict("nil", "precision")),
        (false, true, true) => Err(conflict("decimals", "precision")),
        (false, false, false) => Err(Error::MissingAttribute {
            element: ELEMENT,
            attribute: "decimals",
            position,
        }),
        _ => Ok(()),
    }
}

fn parse_attribute<T: std::str::FromStr>(
    value: &str,
    attribute: &'static str,
    position: u64,
) -> Result<T> {
    value
        .trim()
        .parse()
        .map_err(|_unparsable| invalid_attribute(attribute, value, position))
}

fn invalid_attribute(attribute: &'static str, value: &str, position: u64) -> Error {
    Error::InvalidAttribute {
        element: ELEMENT,
        attribute,
        value: value.to_owned(),
        position,
    }
}

fn invalid_content(reason: &'static str, position: u64) -> Error {
    Error::InvalidContent {
        element: ELEMENT,
        reason,
        position,
    }
}

fn number_error(error: NumberError, scale: i32, position: u64) -> Error {
    match error {
        NumberError::Transform(source) => Error::Transform { source, position },
        NumberError::Invalid(value) => Error::InvalidNumber { value, position },
        NumberError::OutOfRange(value) => Error::NumberOutOfRange {
            value,
            scale,
            position,
        },
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;

    use crate::{
        Error, Limit, Limits, Report, Result, TransformError, Warning,
        inline::Reader,
        model::{Decimals, FactValue},
        transform::TransformRegistry,
    };

    const HEADER: &str = r#"<ix:header>
        <ix:hidden>
            <ix:nonFraction name="us-gaap:Assets" contextRef="c-1" unitRef="usd" decimals="0">5</ix:nonFraction>
        </ix:hidden>
        <ix:resources>
            <xbrli:context id="c-1">
                <xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">1</xbrli:identifier></xbrli:entity>
                <xbrli:period><xbrli:instant>2026-09-26</xbrli:instant></xbrli:period>
            </xbrli:context>
            <xbrli:unit id="usd"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
            <xbrli:unit id="shares"><xbrli:measure>xbrli:shares</xbrli:measure></xbrli:unit>
        </ix:resources>
    </ix:header>"#;

    fn read_with(body: &str, limits: Limits) -> Result<Report> {
        let html = format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml"
                xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
                xmlns:ixt="http://www.xbrl.org/inlineXBRL/transformation/2020-02-12"
                xmlns:xbrli="http://www.xbrl.org/2003/instance"
                xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
                xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
                xmlns:us-gaap="http://fasb.org/us-gaap/2025"><body><p>{body}</p>{HEADER}</body></html>"#
        );
        Reader::new(TransformRegistry::xbrl_international())
            .with_limits(limits)
            .read(html.as_bytes())
    }

    fn read(body: &str) -> Result<Report> {
        read_with(body, Limits::default())
    }

    fn fact(attributes: &str, content: &str) -> String {
        format!(
            r#"<ix:nonFraction name="us-gaap:Assets" contextRef="c-1" unitRef="usd" {attributes}>{content}</ix:nonFraction>"#
        )
    }

    fn values(report: &Report) -> Vec<String> {
        report
            .facts
            .iter()
            .map(|fact| match &fact.value {
                FactValue::Numeric(number) => number.to_string(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn reads_formatted_scaled_and_signed_facts() {
        let body = fact(
            r#"id="f-1" decimals="-6" scale="6" sign="-" format="ixt:num-dot-decimal""#,
            "1,234",
        );
        let report = read(&body).unwrap();
        assert_eq!(values(&report), ["-1234000000", "5"]);
        let fact = report.facts.first().unwrap();
        assert_eq!(fact.id.as_deref(), Some("f-1"));
        assert_eq!(fact.concept.to_string(), "us-gaap:Assets");
        assert_eq!(fact.context_ref, "c-1");
        assert_eq!(fact.unit_ref.as_deref(), Some("usd"));
        assert_eq!(fact.decimals, Some(Decimals::Places(-6)));
        let inline = fact.inline.as_ref().unwrap();
        assert_eq!(
            inline.format.as_ref().unwrap().local_name(),
            "num-dot-decimal"
        );
        assert_eq!(inline.scale, Some(6));
        assert!(!inline.hidden);
        assert!(report.facts.get(1).unwrap().inline.as_ref().unwrap().hidden);
    }

    #[test]
    fn nested_facts_share_the_displayed_value_in_document_order() {
        let inner = r#"<ix:nonFraction id="inner" name="us-gaap:Liabilities" contextRef="c-1" unitRef="usd" decimals="0" scale="3" format="ixt:num-dot-decimal">1,500</ix:nonFraction>"#;
        let body = fact(
            r#"id="outer" decimals="0" scale="3" format="ixt:num-dot-decimal""#,
            inner,
        );
        let report = read(&body).unwrap();
        let ids: Vec<_> = report.facts.iter().map(|fact| fact.id.as_deref()).collect();
        assert_eq!(ids, [Some("outer"), Some("inner"), None]);
        assert_eq!(values(&report), ["1500000", "1500000", "5"]);
    }

    #[test]
    fn identifiers_and_references_collapse_whitespace() {
        let inner = r#"<ix:nonFraction id="inner" name="us-gaap:Assets" contextRef="c-1" unitRef="usd   " decimals="0">1</ix:nonFraction>"#;
        let outer = format!(
            r#"<ix:nonFraction id=" outer " name="us-gaap:Assets" contextRef=" c-1" unitRef="  usd " decimals="0">{inner}</ix:nonFraction>"#
        );
        let report = read(&outer).unwrap();
        let fact = report.facts.first().unwrap();
        assert_eq!(fact.id.as_deref(), Some("outer"));
        assert_eq!(fact.context_ref, "c-1");
        assert_eq!(fact.unit_ref.as_deref(), Some("usd"));
    }

    #[test]
    fn nested_facts_must_match_their_parent() {
        let cases = [
            (r#"decimals="0" scale="3""#, r#"decimals="0""#, "scale"),
            (
                r#"decimals="0" format="ixt:num-dot-decimal""#,
                r#"decimals="0""#,
                "format",
            ),
            (r#"xsi:nil="true""#, r#"decimals="0""#, "nil"),
        ];
        for (outer, inner, attribute) in cases {
            let body = fact(outer, &fact(inner, "1"));
            assert!(
                matches!(read(&body), Err(Error::NestedMismatch { attribute: actual, .. }) if actual == attribute),
                "{attribute}"
            );
        }
        let other_unit = r#"<ix:nonFraction name="us-gaap:Assets" contextRef="c-1" unitRef="shares" decimals="0">1</ix:nonFraction>"#;
        assert!(matches!(
            read(&fact(r#"decimals="0""#, other_unit)),
            Err(Error::NestedMismatch {
                attribute: "unitRef",
                ..
            })
        ));
    }

    #[test]
    fn rejects_invalid_content() {
        let nested = fact(r#"decimals="0""#, "1");
        for content in [
            format!("1 {nested}"),
            format!(" {nested}"),
            format!("{nested}{nested}"),
            "<b>1</b>".to_owned(),
            String::new(),
            " ".to_owned(),
        ] {
            assert!(
                matches!(
                    read(&fact(r#"decimals="0""#, &content)),
                    Err(Error::InvalidContent { .. })
                ),
                "{content}"
            );
        }
    }

    #[test]
    fn ignores_comments_and_processing_instructions() {
        let report = read(&fact(r#"decimals="0""#, "1<!-- note -->2<?pi x?>3")).unwrap();
        assert_eq!(values(&report), ["123", "5"]);
    }

    #[test]
    fn nil_facts_have_no_value_or_accuracy() {
        let report = read(&fact(r#"xsi:nil="true""#, "")).unwrap();
        assert_eq!(report.facts.first().unwrap().value, FactValue::Nil);
        assert_eq!(report.facts.first().unwrap().decimals, None);
    }

    #[test]
    fn requires_exactly_one_accuracy_attribute() {
        let cases = [
            (r#"xsi:nil="true" decimals="0""#, Some(("nil", "decimals"))),
            (
                r#"xsi:nil="true" precision="2""#,
                Some(("nil", "precision")),
            ),
            (
                r#"decimals="0" precision="2""#,
                Some(("decimals", "precision")),
            ),
            (r#"xsi:nil="false""#, None),
            ("", None),
        ];
        for (attributes, conflict) in cases {
            let result = read(&fact(attributes, "1"));
            match conflict {
                Some(pair) => assert!(
                    matches!(result, Err(Error::ConflictingAttributes { first, second, .. }) if (first, second) == pair),
                    "{attributes}"
                ),
                None => assert!(
                    matches!(
                        result,
                        Err(Error::MissingAttribute {
                            attribute: "decimals",
                            ..
                        })
                    ),
                    "{attributes}"
                ),
            }
        }
    }

    #[test]
    fn warns_that_precision_is_ignored() {
        let report = read(&fact(r#"precision="4""#, "1")).unwrap();
        assert_eq!(report.facts.first().unwrap().decimals, None);
        assert!(matches!(
            report.warnings.as_slice(),
            [Warning::UnsupportedAttribute { attribute, .. }] if attribute == "precision"
        ));
    }

    #[test]
    fn rejects_invalid_attribute_values() {
        for (attributes, attribute) in [
            (r#"decimals="0" sign="+""#, "sign"),
            (r#"decimals="0" scale="six""#, "scale"),
            (r#"decimals="two""#, "decimals"),
            (r#"decimals="0" xsi:nil="yes""#, "nil"),
        ] {
            assert!(
                matches!(read(&fact(attributes, "1")), Err(Error::InvalidAttribute { attribute: actual, .. }) if actual == attribute),
                "{attributes}"
            );
        }
    }

    #[test]
    fn requires_name_context_and_unit() {
        for (body, attribute) in [
            (
                r#"<ix:nonFraction contextRef="c-1" unitRef="usd" decimals="0">1</ix:nonFraction>"#,
                "name",
            ),
            (
                r#"<ix:nonFraction name="us-gaap:Assets" unitRef="usd" decimals="0">1</ix:nonFraction>"#,
                "contextRef",
            ),
            (
                r#"<ix:nonFraction name="us-gaap:Assets" contextRef="c-1" decimals="0">1</ix:nonFraction>"#,
                "unitRef",
            ),
        ] {
            assert!(
                matches!(read(body), Err(Error::MissingAttribute { attribute: actual, .. }) if actual == attribute),
                "{attribute}"
            );
        }
    }

    #[test]
    fn rejects_values_that_cannot_be_numbers() {
        assert!(matches!(
            read(&fact(r#"decimals="0""#, "-5")),
            Err(Error::InvalidNumber { value, .. }) if value == "-5"
        ));
        assert!(matches!(
            read(&fact(
                r#"decimals="0" format="ixt:num-dot-decimal""#,
                "five"
            )),
            Err(Error::Transform {
                source: TransformError::InvalidInput { .. },
                ..
            })
        ));
        assert!(matches!(
            read(&fact(r#"decimals="0" format="ixt:no-such-format""#, "5")),
            Err(Error::Transform {
                source: TransformError::Unknown { .. },
                ..
            })
        ));
        assert!(matches!(
            read(&fact(r#"decimals="0" scale="40""#, "5")),
            Err(Error::NumberOutOfRange { scale: 40, .. })
        ));
    }

    #[test]
    fn references_must_resolve() {
        let unknown_context = r#"<ix:nonFraction name="us-gaap:Assets" contextRef="c-9" unitRef="usd" decimals="0">1</ix:nonFraction>"#;
        let unknown_unit = r#"<ix:nonFraction name="us-gaap:Assets" contextRef="c-1" unitRef="eur" decimals="0">1</ix:nonFraction>"#;
        assert!(
            matches!(read(unknown_context), Err(Error::UnknownContext { id, .. }) if id == "c-9")
        );
        assert!(matches!(read(unknown_unit), Err(Error::UnknownUnit { id, .. }) if id == "eur"));
    }

    #[test]
    fn rejects_duplicate_fact_ids_and_too_many_facts() {
        let body = fact(r#"id="f-1" decimals="0""#, "1").repeat(2);
        assert!(matches!(read(&body), Err(Error::DuplicateId { id, .. }) if id == "f-1"));
        let limits = Limits {
            max_facts: 1,
            ..Limits::default()
        };
        assert!(matches!(
            read_with(&fact(r#"decimals="0""#, "1"), limits),
            Err(Error::LimitExceeded {
                limit: Limit::Facts,
                ..
            })
        ));
    }

    #[test]
    fn warns_about_fractions_and_tuples() {
        let body = r#"<ix:tuple name="us-gaap:T"><ix:fraction name="us-gaap:F"><ix:numerator>1</ix:numerator></ix:fraction></ix:tuple>"#;
        let report = read(body).unwrap();
        let warnings: Vec<_> = report.warnings.iter().map(ToString::to_string).collect();
        assert_eq!(
            warnings,
            [
                "unsupported element ix:tuple was skipped",
                "unsupported element ix:fraction was skipped"
            ]
        );
        assert_eq!(values(&report), ["5"]);
        assert_eq!(
            report.facts.first().unwrap().value.as_numeric(),
            Some(Decimal::from(5))
        );
    }
}
