//! Reads `ix:nonNumeric`, `ix:continuation` and `ix:footnote`, the elements that hold a
//! text value.
//!
//! Content is kept both as text and as escaped XHTML, because which one a fact uses is
//! only known once its continuation chain is resolved. Inline XBRL elements inside are
//! read as facts of their own and dissolved, keeping their content, except
//! `ix:exclude`, whose content is left out.
//!
//! The document decides how deep these elements nest, so the open ones are kept in a
//! `Vec` rather than on the call stack, which may be small.

use quick_xml::events::{BytesStart, Event};

use super::{ReportBuilder, non_numeric::Holder};
use crate::{
    error::Result,
    limits::Limit,
    xml::{XmlReader, names::ix::Element},
};

/// XHTML elements that never have content, serialized as `<br/>`.
const VOID_ELEMENTS: [&str; 13] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "wbr",
];

/// The content of an element, as text and as escaped XHTML.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Content {
    pub(super) text: String,
    pub(super) html: String,
}

impl Content {
    fn push_str(&mut self, reader: &XmlReader<'_>, text: &str) -> Result<()> {
        self.text.push_str(text);
        escape_into(&mut self.html, text, false);
        self.check(reader)
    }

    /// Writes the start tag of an XHTML element, with its attributes.
    fn open_tag(
        &mut self,
        reader: &XmlReader<'_>,
        name: &str,
        attributes: &[(String, String)],
    ) -> Result<()> {
        self.html.push('<');
        self.html.push_str(name);
        for (key, value) in attributes {
            self.html.push(' ');
            self.html.push_str(key);
            self.html.push_str("=\"");
            escape_into(&mut self.html, value, true);
            self.html.push('"');
        }
        self.html.push('>');
        self.check(reader)
    }

    /// Writes the end tag of the element whose content starts at `start`.
    fn close_tag(&mut self, reader: &XmlReader<'_>, name: &str, start: usize) -> Result<()> {
        if self.html.len() == start && VOID_ELEMENTS.contains(&name) {
            self.html.pop();
            self.html.push_str("/>");
        } else {
            self.html.push_str("</");
            self.html.push_str(name);
            self.html.push('>');
        }
        self.check(reader)
    }

    fn append(&mut self, reader: &XmlReader<'_>, other: &Self) -> Result<()> {
        self.text.push_str(&other.text);
        self.html.push_str(&other.html);
        self.check(reader)
    }

    fn check(&self, reader: &XmlReader<'_>) -> Result<()> {
        reader.limits().check(Limit::TextBytes, self.html.len())
    }
}

/// An element whose end tag has not been read yet.
enum Open {
    /// An element that holds a text value, and the content around it.
    Holder { holder: Holder, around: Content },
    /// An `ix:exclude`, and the content around it.
    Excluded { around: Content },
    /// An Inline XBRL element whose content belongs to the element around it.
    Dissolved,
    /// An XHTML element, whose content starts at `start` in the XHTML around it.
    Html { name: String, start: usize },
}

impl ReportBuilder<'_> {
    /// Reads the element that holds a text value whose start tag was just read, up to
    /// and including its end tag, and every fact inside it.
    pub(super) fn read_text_element(
        &mut self,
        reader: &mut XmlReader<'_>,
        start: &BytesStart<'_>,
        hidden: bool,
    ) -> Result<()> {
        let mut content = Content::default();
        let mut open = vec![self.open_element(reader, start, hidden, &mut content)?];
        loop {
            let event = reader.next()?;
            match &event {
                Event::Start(child) => match reader.element(child) {
                    Some(Element::NonFraction) => {
                        let displayed = self.read_non_fraction(reader, child, hidden)?;
                        content.push_str(reader, &displayed.text)?;
                    }
                    Some(Element::Fraction) => self.skip_unsupported(reader, child)?,
                    _ => open.push(self.open_element(reader, child, hidden, &mut content)?),
                },
                Event::End(_) => self.close_element(reader, open.pop(), &mut content)?,
                Event::Eof => return Err(reader.unexpected_eof()),
                _ => {
                    let mut text = String::new();
                    reader.push_text(&mut text, &event)?;
                    content.push_str(reader, &text)?;
                }
            }
            if open.is_empty() {
                return Ok(());
            }
        }
    }

    /// Opens an element, leaving in `content` where its content goes: a new one for the
    /// elements that need it apart from the content around them.
    fn open_element(
        &mut self,
        reader: &XmlReader<'_>,
        start: &BytesStart<'_>,
        hidden: bool,
        content: &mut Content,
    ) -> Result<Open> {
        let holder = match reader.element(start) {
            Some(Element::NonNumeric) => self.open_non_numeric(reader, start, hidden)?,
            Some(Element::Continuation) => self.open_continuation(reader, start)?,
            Some(Element::Footnote) => self.open_footnote(reader, start)?,
            Some(Element::Exclude) => {
                self.check_attributes(reader, start, Element::Exclude)?;
                let around = std::mem::take(content);
                return Ok(Open::Excluded { around });
            }
            Some(element) => {
                if element == Element::Tuple {
                    self.warn_unsupported(reader, start)?;
                }
                return Ok(Open::Dissolved);
            }
            None => {
                let name = start.local_name().as_ref().to_owned();
                let mut attributes = reader.attributes_as_written(start)?;
                attributes.sort();
                content.open_tag(reader, &name, &attributes)?;
                let start = content.html.len();
                return Ok(Open::Html { name, start });
            }
        };
        let around = std::mem::take(content);
        Ok(Open::Holder { holder, around })
    }

    /// Closes the innermost open element, leaving in `content` the content around it
    /// with its own.
    fn close_element(
        &mut self,
        reader: &XmlReader<'_>,
        element: Option<Open>,
        content: &mut Content,
    ) -> Result<()> {
        match element {
            Some(Open::Holder { holder, mut around }) => {
                around.append(reader, content)?;
                let own = std::mem::replace(content, around);
                self.close_holder(holder, own)
            }
            Some(Open::Excluded { around }) => {
                *content = around;
                Ok(())
            }
            Some(Open::Dissolved) | None => Ok(()),
            Some(Open::Html { name, start }) => content.close_tag(reader, &name, start),
        }
    }
}

/// Escapes `&`, `<` and `>` in text, or `&`, `<` and `"` in an attribute value.
fn escape_into(output: &mut String, text: &str, attribute: bool) {
    for character in text.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' if !attribute => output.push_str("&gt;"),
            '"' if attribute => output.push_str("&quot;"),
            other => output.push(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_text_and_attributes_differently() {
        let mut text = String::new();
        escape_into(&mut text, r#"a & b < c > "d""#, false);
        assert_eq!(text, r#"a &amp; b &lt; c &gt; "d""#);
        let mut attribute = String::new();
        escape_into(&mut attribute, r#"a & b < c > "d""#, true);
        assert_eq!(attribute, "a &amp; b &lt; c > &quot;d&quot;");
    }
}
