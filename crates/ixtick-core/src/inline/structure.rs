//! Rules of the Inline XBRL schema and specification on where elements go and which
//! attributes they carry. Breaking them leaves the facts readable, so they are
//! recorded as findings rather than errors.

use quick_xml::events::BytesStart;

use super::ReportBuilder;
use crate::{
    error::Result,
    model::{Finding, QName, Rule},
    xml::{
        XmlReader,
        names::{IX, XBRLI, XSI, ix::Element},
    },
};

const XML: &str = "http://www.w3.org/XML/1998/namespace";

/// Attributes of other namespaces an element accepts besides those it declares.
#[derive(Clone, Copy)]
enum Others {
    None,
    /// Only `xml:` attributes, such as `xml:lang`.
    Xml,
    /// Attributes of any namespace but Inline XBRL's (`##other`).
    Any,
}

/// The unqualified attributes the Inline XBRL schema declares on an element, and the
/// other attributes it accepts; `None` for elements whose attributes are not checked
/// because the element is not supported yet.
fn declared(element: Element) -> Option<(&'static [&'static str], Others)> {
    Some(match element {
        Element::Header | Element::Hidden | Element::Resources | Element::Exclude => {
            (&[], Others::None)
        }
        Element::References => (&["id", "target"], Others::Any),
        Element::NonFraction => (
            &[
                "contextRef",
                "decimals",
                "format",
                "id",
                "name",
                "order",
                "precision",
                "scale",
                "sign",
                "target",
                "tupleRef",
                "unitRef",
            ],
            Others::Any,
        ),
        Element::NonNumeric => (
            &[
                "contextRef",
                "continuedAt",
                "escape",
                "format",
                "id",
                "name",
                "order",
                "target",
                "tupleRef",
            ],
            Others::Any,
        ),
        Element::Continuation => (&["continuedAt", "id"], Others::None),
        Element::Footnote => (&["continuedAt", "footnoteRole", "id", "title"], Others::Xml),
        Element::Relationship => (
            &["arcrole", "fromRefs", "linkRole", "order", "toRefs"],
            Others::Xml,
        ),
        Element::Fraction | Element::Tuple | Element::Other => return None,
    })
}

/// Elements that must not carry attributes in the XBRL instance namespace.
fn rejects_xbrli_attributes(element: Element) -> bool {
    matches!(
        element,
        Element::NonFraction | Element::NonNumeric | Element::References | Element::Relationship
    )
}

/// Whether `ix:hidden` may contain `element`: only facts, tuples and footnotes.
pub(super) fn allowed_in_hidden(element: Option<Element>) -> bool {
    matches!(
        element,
        Some(
            Element::NonFraction
                | Element::NonNumeric
                | Element::Fraction
                | Element::Tuple
                | Element::Footnote
        )
    )
}

/// The parts of `ix:header`, in the order its content model
/// `(ix:hidden? ix:references* ix:resources?)` requires.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum HeaderPart {
    Hidden,
    References,
    Resources,
}

/// Follows the children of one `ix:header` through its content model.
#[derive(Default)]
pub(super) struct HeaderContent {
    last: Option<HeaderPart>,
}

impl HeaderContent {
    /// Whether `element` may come next; only `ix:references` may repeat.
    pub(super) fn accepts(&mut self, element: Option<Element>) -> bool {
        let part = match element {
            Some(Element::Hidden) => HeaderPart::Hidden,
            Some(Element::References) => HeaderPart::References,
            Some(Element::Resources) => HeaderPart::Resources,
            _ => return false,
        };
        let in_order = self
            .last
            .is_none_or(|last| part > last || part == HeaderPart::References && last == part);
        if in_order {
            self.last = Some(part);
        }
        in_order
    }
}

impl ReportBuilder<'_> {
    pub(super) fn find(&mut self, rule: Rule, message: String, position: Option<u64>) {
        self.findings.push(Finding::new(rule, message, position));
    }

    /// Records an element its parent may not contain.
    pub(super) fn find_unexpected(
        &mut self,
        reader: &XmlReader<'_>,
        child: &BytesStart<'_>,
        parent: &str,
    ) {
        let message = format!(
            "{} is not allowed here in {parent}",
            reader.element_name(child)
        );
        self.find(Rule::UnexpectedElement, message, Some(reader.event_start()));
    }

    /// Records the attributes of an Inline XBRL element its schema does not declare,
    /// and those in the XBRL instance namespace where the specification forbids them.
    pub(super) fn check_attributes(
        &mut self,
        reader: &XmlReader<'_>,
        start: &BytesStart<'_>,
        element: Element,
    ) -> Result<()> {
        let Some((names, others)) = declared(element) else {
            return Ok(());
        };
        let position = Some(reader.event_start());
        let element_name = reader.element_name(start);
        for attribute in reader.attribute_names(start)? {
            let namespace = attribute.namespace();
            if namespace == XBRLI && rejects_xbrli_attributes(element) {
                let message = format!(
                    "{element_name} has attribute {} of the XBRL instance namespace",
                    written(&attribute)
                );
                self.find(Rule::InvalidAttributeContent, message, position);
                continue;
            }
            let accepted = match namespace {
                "" => names.contains(&attribute.local_name()),
                XSI => true,
                XML => !matches!(others, Others::None),
                IX => false,
                _ => matches!(others, Others::Any),
            };
            if !accepted {
                let message = format!(
                    "{element_name} does not allow attribute {}",
                    written(&attribute)
                );
                self.find(Rule::UnexpectedAttribute, message, position);
            }
        }
        Ok(())
    }
}

/// An attribute name as written: unprefixed attributes have no namespace to show.
fn written(name: &QName) -> String {
    if name.namespace().is_empty() {
        name.local_name().to_owned()
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_content_follows_hidden_references_resources() {
        let mut content = HeaderContent::default();
        assert!(content.accepts(Some(Element::Hidden)));
        assert!(content.accepts(Some(Element::References)));
        assert!(content.accepts(Some(Element::References)));
        assert!(content.accepts(Some(Element::Resources)));
        assert!(!content.accepts(Some(Element::References)));
        assert!(!content.accepts(Some(Element::Resources)));
        assert!(!content.accepts(Some(Element::NonNumeric)));
        assert!(!content.accepts(None));
    }

    #[test]
    fn hidden_may_appear_only_first_and_once() {
        let mut content = HeaderContent::default();
        assert!(content.accepts(Some(Element::Resources)));
        assert!(!content.accepts(Some(Element::Hidden)));
        let mut content = HeaderContent::default();
        assert!(content.accepts(Some(Element::Hidden)));
        assert!(!content.accepts(Some(Element::Hidden)));
    }
}
