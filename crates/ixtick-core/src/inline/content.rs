//! The content of an element that holds a text value: an `ix:nonNumeric`,
//! `ix:continuation` or `ix:footnote`.
//!
//! Content is kept both as text and as escaped XHTML, because which one a fact uses is
//! only known once its continuation chain is resolved. Inline XBRL elements inside are
//! read as facts of their own and dissolved, keeping their content, except
//! `ix:exclude`, whose content is left out.

use quick_xml::events::{BytesStart, Event};

use super::ReportBuilder;
use crate::{
    error::Result,
    limits::Limit,
    model::Warning,
    xml::{XmlReader, names::ix},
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

    fn append(&mut self, reader: &XmlReader<'_>, other: &Self) -> Result<()> {
        self.text.push_str(&other.text);
        self.html.push_str(&other.html);
        self.check(reader)
    }

    fn check(&self, reader: &XmlReader<'_>) -> Result<()> {
        reader.limits().check(Limit::TextBytes, self.html.len())
    }
}

impl ReportBuilder<'_> {
    /// Reads the content of the element whose start tag was just read, up to and
    /// including its end tag.
    pub(super) fn read_content(
        &mut self,
        reader: &mut XmlReader<'_>,
        hidden: bool,
    ) -> Result<Content> {
        let depth = reader.depth();
        let mut content = Content::default();
        loop {
            let event = reader.next()?;
            match &event {
                Event::Start(child) => self.read_child(reader, child, hidden, &mut content)?,
                Event::End(_) if reader.depth() < depth => return Ok(content),
                Event::Eof => return Err(reader.unexpected_eof()),
                _ => {
                    let mut text = String::new();
                    reader.push_text(&mut text, &event)?;
                    content.push_str(reader, &text)?;
                }
            }
        }
    }

    fn read_child(
        &mut self,
        reader: &mut XmlReader<'_>,
        child: &BytesStart<'_>,
        hidden: bool,
        content: &mut Content,
    ) -> Result<()> {
        if reader.is(child, ix::EXCLUDE) {
            self.read_content(reader, hidden).map(drop)
        } else if reader.is(child, ix::NON_FRACTION) {
            let displayed = self.read_non_fraction(reader, child, hidden)?;
            content.push_str(reader, &displayed.text)
        } else if reader.is(child, ix::NON_NUMERIC) {
            let nested = self.read_non_numeric(reader, child, hidden)?;
            content.append(reader, &nested)
        } else if reader.is(child, ix::CONTINUATION) {
            let nested = self.read_continuation(reader, child, hidden)?;
            content.append(reader, &nested)
        } else if reader.is(child, ix::FOOTNOTE) {
            let nested = self.read_footnote(reader, child, hidden)?;
            content.append(reader, &nested)
        } else if reader.is(child, ix::FRACTION) {
            self.skip_unsupported(reader, child)
        } else if is_inline(reader, child) {
            if reader.is(child, ix::TUPLE) {
                let element = reader.element_name(child);
                self.report
                    .warnings
                    .push(Warning::UnsupportedElement { element });
            }
            let nested = self.read_content(reader, hidden)?;
            content.append(reader, &nested)
        } else {
            let name = child.local_name().as_ref().to_owned();
            let mut attributes = reader.attributes_as_written(child)?;
            attributes.sort();
            let nested = self.read_content(reader, hidden)?;
            content.html.push('<');
            content.html.push_str(&name);
            for (key, value) in &attributes {
                content.html.push(' ');
                content.html.push_str(key);
                content.html.push_str("=\"");
                escape_into(&mut content.html, value, true);
                content.html.push('"');
            }
            if nested.html.is_empty() && VOID_ELEMENTS.contains(&name.as_str()) {
                content.html.push_str("/>");
            } else {
                content.html.push('>');
                content.html.push_str(&nested.html);
                content.html.push_str("</");
                content.html.push_str(&name);
                content.html.push('>');
            }
            content.text.push_str(&nested.text);
            content.check(reader)
        }
    }
}

fn is_inline(reader: &XmlReader<'_>, start: &BytesStart<'_>) -> bool {
    reader.element_name(start).namespace() == crate::xml::names::IX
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
