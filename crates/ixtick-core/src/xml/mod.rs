//! A hardened XML reader shared by every format reader.
//!
//! Input is untrusted. The reader never resolves external entities, DTDs or any
//! network reference, never expands entities declared in a document type
//! declaration, and enforces the configured [`Limits`] on size and nesting. It rejects
//! characters outside the `Char` production of XML 1.0, written as they are or as
//! character references.

pub(crate) mod encoding;
pub(crate) mod lines;
pub(crate) mod names;

use std::{borrow::Cow, cell::RefCell, collections::HashSet, sync::Arc};

use quick_xml::{
    NsReader, XmlVersion,
    escape::resolve_predefined_entity,
    events::{BytesRef, BytesStart, Event},
    name::{Namespace, NamespaceError, ResolveResult},
};

use crate::{
    error::{Error, Result},
    limits::{Limit, Limits},
    model::QName,
};
pub(crate) use encoding::Document;
use names::{Elements, Name};

pub(crate) struct XmlReader<'i> {
    inner: NsReader<&'i [u8]>,
    document: &'i Document<'i>,
    limits: Limits,
    depth: usize,
    /// Whether the root element has started, since a document has exactly one.
    rooted: bool,
    event_start: u64,
    /// Where the document starts in the position space of its document set, added to
    /// every position the reader gives, so positions of different documents differ.
    base: u64,
    /// The `xml:lang` values in scope, each with the depth of the element declaring it.
    languages: Vec<(usize, Arc<str>)>,
    /// The namespaces resolved so far, shared by every name in them: a document binds a
    /// few and names them once per fact or concept.
    namespaces: RefCell<HashSet<Arc<str>>>,
}

impl<'i> XmlReader<'i> {
    /// A reader of `document`, which [`Document::decode`] has turned into UTF-8.
    pub(crate) fn new(document: &'i Document<'i>, limits: Limits) -> Result<Self> {
        Self::starting_at(document, limits, 0)
    }

    /// A reader of `document` whose positions start at `base`, the first position of
    /// the document in its document set.
    pub(crate) fn starting_at(
        document: &'i Document<'i>,
        limits: Limits,
        base: u64,
    ) -> Result<Self> {
        let input = document.text();
        limits.check(Limit::DocumentBytes, input.len())?;
        if let Some((position, character)) = forbidden_character(input) {
            return Err(not_allowed(
                "character",
                character,
                base.saturating_add(position),
            ));
        }
        let mut inner = NsReader::from_reader(input);
        inner
            .resolver_mut()
            .set_max_namespace_bindings(limits.max_namespace_bindings);
        let config = inner.config_mut();
        config.expand_empty_elements = true;
        config.check_end_names = true;
        Ok(Self {
            inner,
            document,
            limits,
            depth: 0,
            rooted: false,
            event_start: base,
            base,
            languages: Vec::new(),
            namespaces: RefCell::default(),
        })
    }

    pub(crate) fn limits(&self) -> &Limits {
        &self.limits
    }

    pub(crate) fn position(&self) -> u64 {
        self.base.saturating_add(self.inner.buffer_position())
    }

    /// The byte offset where the last event read starts, such as the `<` of a tag.
    pub(crate) fn event_start(&self) -> u64 {
        self.event_start
    }

    /// Reads the next event, tracking depth and rejecting entity references that
    /// are neither predefined nor character references.
    pub(crate) fn next(&mut self) -> Result<Event<'i>> {
        self.event_start = self.position();
        let event = self
            .inner
            .read_event()
            .map_err(|error| self.xml_error(&error))?;
        match &event {
            Event::Start(start) => {
                if let Some((offset, character)) = forbidden_reference(start.as_ref().as_bytes()) {
                    let position = self.event_start.saturating_add(1).saturating_add(offset);
                    return Err(not_allowed("character reference to", character, position));
                }
                if self.depth == 0 && self.rooted {
                    return Err(self.not_well_formed("the document has a second root element"));
                }
                self.rooted = true;
                self.depth = self.depth.saturating_add(1);
                self.limits.check(Limit::Depth, self.depth)?;
                self.enter_language(start)?;
            }
            Event::Text(text)
                if self.depth == 0
                    && !text
                        .bytes()
                        .all(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r')) =>
            {
                return Err(self.not_well_formed("text outside the root element"));
            }
            Event::CData(_) | Event::GeneralRef(_) if self.depth == 0 => {
                return Err(self.not_well_formed("text outside the root element"));
            }
            Event::Eof if !self.rooted => {
                return Err(self.not_well_formed("the document has no root element"));
            }
            Event::End(_) => {
                if self
                    .languages
                    .last()
                    .is_some_and(|(depth, _)| *depth == self.depth)
                {
                    self.languages.pop();
                }
                self.depth = self.depth.saturating_sub(1);
            }
            Event::GeneralRef(reference) => {
                self.resolve_reference(reference)?;
            }
            Event::Decl(declaration) => {
                if let Some(declared) = declaration.encoding() {
                    let declared = declared.map_err(|error| self.xml_error(&error.into()))?;
                    self.document.check_declared(&declared, self.event_start)?;
                }
            }
            _ => {}
        }
        Ok(event)
    }

    pub(crate) fn depth(&self) -> usize {
        self.depth
    }

    /// The language in scope at the element whose start tag was just read, from its
    /// own `xml:lang` or its nearest ancestor's. An empty `xml:lang` means none.
    pub(crate) fn language(&self) -> Option<Arc<str>> {
        self.languages
            .last()
            .map(|(_, language)| Arc::clone(language))
            .filter(|language| !language.is_empty())
    }

    /// The shared copy of `namespace`.
    fn shared(&self, namespace: &str) -> Arc<str> {
        let mut namespaces = self.namespaces.borrow_mut();
        if let Some(shared) = namespaces.get(namespace) {
            return Arc::clone(shared);
        }
        let shared = Arc::from(namespace);
        namespaces.insert(Arc::clone(&shared));
        shared
    }

    /// Notes the `xml:lang` of an element just entered. The `xml` prefix is bound to
    /// its namespace by XML itself and cannot be redeclared, so the name is fixed.
    fn enter_language(&mut self, start: &BytesStart<'_>) -> Result<()> {
        // Few elements declare a language: searching the raw attributes is much
        // cheaper than parsing every attribute of every element.
        if !start.attributes_raw().contains("xml:lang") {
            return Ok(());
        }
        let attribute = start
            .try_get_attribute("xml:lang")
            .map_err(|error| self.xml_error(&error.into()))?;
        if let Some(attribute) = attribute {
            let value = attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|error| self.xml_error(&error))?;
            self.limits.check(Limit::AttributeBytes, value.len())?;
            self.languages.push((self.depth, value.trim().into()));
        }
        Ok(())
    }

    /// Skips the rest of the element whose start tag was just read.
    pub(crate) fn skip(&mut self) -> Result<()> {
        let depth = self.depth;
        while self.depth >= depth {
            if let Event::Eof = self.next()? {
                return Err(self.unexpected_eof());
            }
        }
        Ok(())
    }

    /// Reads the text content of the element whose start tag was just read,
    /// including the text of nested elements, and consumes its end tag.
    pub(crate) fn read_text(&mut self) -> Result<String> {
        let depth = self.depth;
        let mut text = String::new();
        while self.depth >= depth {
            let event = self.next()?;
            if let Event::Eof = event {
                return Err(self.unexpected_eof());
            }
            self.push_text(&mut text, &event)?;
        }
        Ok(text)
    }

    /// Appends the character data of a text, CDATA or reference event to `text`,
    /// enforcing the text limit; other events add nothing.
    pub(crate) fn push_text(&self, text: &mut String, event: &Event<'_>) -> Result<()> {
        match event {
            Event::Text(content) => text.push_str(&content.xml10_content()),
            Event::CData(content) => text.push_str(&content.xml10_content()),
            Event::GeneralRef(reference) => text.push_str(&self.resolve_reference(reference)?),
            _ => return Ok(()),
        }
        self.limits.check(Limit::TextBytes, text.len())
    }

    pub(crate) fn is(&self, start: &BytesStart<'_>, name: Name) -> bool {
        let (namespace, local_name) = self.inner.resolver().resolve_element(start.name());
        local_name.as_ref() == name.local_name
            && matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == name.namespace)
    }

    /// The element `start` opens among those of `E`'s namespace, or `None` for an
    /// element of another namespace.
    pub(crate) fn element<E: Elements>(&self, start: &BytesStart<'_>) -> Option<E> {
        let (namespace, local_name) = self.inner.resolver().resolve_element(start.name());
        matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == E::NAMESPACE)
            .then(|| E::from_local_name(local_name.as_ref()))
    }

    pub(crate) fn element_name(&self, start: &BytesStart<'_>) -> QName {
        let name = start.name();
        let (namespace, local_name) = self.inner.resolver().resolve_element(name);
        let namespace = match namespace {
            ResolveResult::Bound(Namespace(uri)) => uri,
            ResolveResult::Unbound | ResolveResult::Unknown(_) => "",
        };
        let qname = QName::new(self.shared(namespace), local_name.as_ref());
        match name.prefix() {
            Some(prefix) => qname.with_prefix(prefix.as_ref()),
            None => qname,
        }
    }

    /// The value of an attribute, with entity references resolved and whitespace
    /// normalized as XML 1.0 requires.
    pub(crate) fn attribute(&self, start: &BytesStart<'_>, name: Name) -> Result<Option<String>> {
        for attribute in start.attributes() {
            let attribute = attribute.map_err(|error| self.xml_error(&error.into()))?;
            let (namespace, local_name) = self.inner.resolver().resolve_attribute(attribute.key);
            let namespace_matches = match namespace {
                ResolveResult::Bound(Namespace(uri)) => uri == name.namespace,
                ResolveResult::Unbound => name.namespace.is_empty(),
                ResolveResult::Unknown(_) => false,
            };
            if namespace_matches && local_name.as_ref() == name.local_name {
                let value = attribute
                    .normalized_value(XmlVersion::Implicit1_0)
                    .map_err(|error| self.xml_error(&error))?;
                self.limits.check(Limit::AttributeBytes, value.len())?;
                return Ok(Some(value.into_owned()));
            }
        }
        Ok(None)
    }

    /// The names of an element's attributes, namespace declarations aside, with the
    /// prefix they are written with. An unprefixed attribute has no namespace.
    pub(crate) fn attribute_names(&self, start: &BytesStart<'_>) -> Result<Vec<QName>> {
        let mut names = Vec::new();
        for attribute in start.attributes() {
            let attribute = attribute.map_err(|error| self.xml_error(&error.into()))?;
            let key = attribute.key.as_ref();
            if key == "xmlns" || key.starts_with("xmlns:") {
                continue;
            }
            let (namespace, local_name) = self.inner.resolver().resolve_attribute(attribute.key);
            let namespace = match namespace {
                ResolveResult::Bound(Namespace(uri)) => uri,
                ResolveResult::Unbound | ResolveResult::Unknown(_) => "",
            };
            let name = QName::new(self.shared(namespace), local_name.as_ref());
            names.push(match attribute.key.prefix() {
                Some(prefix) => name.with_prefix(prefix.as_ref()),
                None => name,
            });
        }
        Ok(names)
    }

    /// Every attribute of an element except namespace declarations, as written in the
    /// input, with values normalized as XML 1.0 requires.
    pub(crate) fn attributes_as_written(
        &self,
        start: &BytesStart<'_>,
    ) -> Result<Vec<(String, String)>> {
        let mut attributes = Vec::new();
        for attribute in start.attributes() {
            let attribute = attribute.map_err(|error| self.xml_error(&error.into()))?;
            let key = attribute.key.as_ref();
            if key == "xmlns" || key.starts_with("xmlns:") {
                continue;
            }
            let value = attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|error| self.xml_error(&error))?;
            self.limits.check(Limit::AttributeBytes, value.len())?;
            attributes.push((key.to_owned(), value.into_owned()));
        }
        Ok(attributes)
    }

    /// The value of an attribute whose type collapses whitespace, such as `xs:ID`,
    /// `xs:IDREF` or `xs:NCName`, with leading and trailing whitespace removed.
    pub(crate) fn token_attribute(
        &self,
        start: &BytesStart<'_>,
        name: Name,
    ) -> Result<Option<String>> {
        Ok(self
            .attribute(start, name)?
            .map(|value| value.trim_matches([' ', '\t', '\n', '\r']).to_owned()))
    }

    /// Like [`Self::token_attribute`], for a required attribute.
    pub(crate) fn required_token(
        &self,
        start: &BytesStart<'_>,
        element: &'static str,
        name: Name,
    ) -> Result<String> {
        self.token_attribute(start, name)?
            .ok_or(Error::MissingAttribute {
                element,
                attribute: name.local_name,
                position: self.position(),
            })
    }

    pub(crate) fn required_attribute(
        &self,
        start: &BytesStart<'_>,
        element: &'static str,
        name: Name,
    ) -> Result<String> {
        self.attribute(start, name)?.ok_or(Error::MissingAttribute {
            element,
            attribute: name.local_name,
            position: self.position(),
        })
    }

    /// Resolves a lexical `xs:QName` against the namespace bindings in scope, using
    /// the default namespace for unprefixed names as XML Schema requires.
    pub(crate) fn resolve_qname(&self, lexical: &str) -> Result<QName> {
        let lexical = lexical.trim();
        let name = quick_xml::name::QName(lexical);
        let (namespace, local_name) = self.inner.resolver().resolve_element(name);
        let qname = match namespace {
            ResolveResult::Bound(Namespace(uri)) => {
                QName::new(self.shared(uri), local_name.as_ref())
            }
            ResolveResult::Unbound => QName::new("", local_name.as_ref()),
            ResolveResult::Unknown(prefix) => {
                return Err(Error::UnboundPrefix {
                    prefix,
                    position: self.position(),
                });
            }
        };
        if local_name.as_ref().is_empty() {
            return Err(Error::InvalidQName {
                value: lexical.to_owned(),
                position: self.position(),
            });
        }
        Ok(match name.prefix() {
            Some(prefix) => qname.with_prefix(prefix.as_ref()),
            None => qname,
        })
    }

    pub(crate) fn unexpected_eof(&self) -> Error {
        Error::Xml {
            message: "unexpected end of document".to_owned(),
            position: self.position(),
        }
    }

    fn resolve_reference(&self, reference: &BytesRef<'_>) -> Result<Cow<'static, str>> {
        if let Some(character) = reference
            .resolve_char_ref()
            .map_err(|error| self.xml_error(&error))?
        {
            if !is_xml_char(character) {
                let character = u32::from(character);
                return Err(not_allowed(
                    "character reference to",
                    character,
                    self.position(),
                ));
            }
            return Ok(Cow::Owned(character.to_string()));
        }
        let name = reference.xml10_content();
        resolve_predefined_entity(&name)
            .map(Cow::Borrowed)
            .ok_or_else(|| Error::Xml {
                message: format!("undefined entity `&{name};`"),
                position: self.position(),
            })
    }

    fn not_well_formed(&self, message: &str) -> Error {
        Error::Xml {
            message: message.to_owned(),
            position: self.event_start,
        }
    }

    fn xml_error(&self, error: &quick_xml::Error) -> Error {
        // The resolver fails as it adds the declaration one past its maximum.
        if let quick_xml::Error::Namespace(NamespaceError::TooManyBindings(max)) = error {
            return Error::LimitExceeded {
                limit: Limit::NamespaceBindings,
                actual: max.saturating_add(1),
                max: *max,
            };
        }
        Error::Xml {
            message: error.to_string(),
            position: self.base.saturating_add(self.inner.error_position()),
        }
    }
}

/// The offset and code point of the first character of `input` outside the `Char`
/// production of XML 1.0: a C0 control other than tab, line feed and carriage return,
/// or U+FFFE or U+FFFF. Surrogates cannot occur in valid UTF-8.
///
/// It checks bytes, which is right only for UTF-8, where no byte of a multibyte
/// sequence is below 0x80: a document in another encoding must be decoded to UTF-8
/// before it reaches the reader.
fn forbidden_character(input: &[u8]) -> Option<(u64, u32)> {
    // Blocks checked without branching let the compiler use vector instructions, so
    // the scan stays a small part of reading a large document; only a block that may
    // hold such a character is checked byte by byte.
    let (blocks, tail) = input.as_chunks::<64>();
    for (index, block) in blocks.iter().enumerate() {
        if block.iter().fold(0, |found, byte| found | suspect(*byte)) != 0 {
            let start = index.saturating_mul(64);
            if let Some(found) = first_from(input, start..start.saturating_add(64)) {
                return Some(found);
            }
        }
    }
    first_from(input, input.len().saturating_sub(tail.len())..input.len())
}

/// 1 when `byte` may start a character XML does not allow, otherwise 0: a byte below
/// 0x20 other than tab, line feed and carriage return, or 0xEF, which leads U+FFFE and
/// U+FFFF. It is computed without branches, so that blocks of bytes are checked with
/// vector instructions.
fn suspect(byte: u8) -> u8 {
    u8::from(byte < 0x20)
        & u8::from(byte != b'\t')
        & u8::from(byte != b'\n')
        & u8::from(byte != b'\r')
        | u8::from(byte == 0xEF)
}

/// The first character XML does not allow that starts at an offset in `offsets`.
fn first_from(input: &[u8], offsets: std::ops::Range<usize>) -> Option<(u64, u32)> {
    offsets.into_iter().find_map(|offset| {
        let character = match input.get(offset..)? {
            [byte @ (0x00..=0x08 | 0x0B | 0x0C | 0x0E..=0x1F), ..] => u32::from(*byte),
            [0xEF, 0xBF, 0xBE, ..] => 0xFFFE,
            [0xEF, 0xBF, 0xBF, ..] => 0xFFFF,
            _ => return None,
        };
        Some((u64::try_from(offset).unwrap_or(u64::MAX), character))
    })
}

/// The offset and code point of the first character reference in the start tag
/// `tag` to a character outside the `Char` production, in any attribute, read or
/// not. A reference too large for a code point counts as U+FFFFFFFF.
fn forbidden_reference(tag: &[u8]) -> Option<(u64, u32)> {
    // Most tags hold no reference: finding none without branching keeps the check of
    // every start tag cheap.
    if tag
        .iter()
        .fold(0, |found, byte| found | u8::from(*byte == b'&'))
        == 0
    {
        return None;
    }
    let mut rest = tag;
    let mut offset = 0_usize;
    while let Some(start) = rest.iter().position(|byte| *byte == b'&') {
        offset = offset.saturating_add(start);
        let after = rest.get(start.saturating_add(1)..).unwrap_or_default();
        let Some(reference) = after.strip_prefix(b"#") else {
            offset = offset.saturating_add(1);
            rest = after;
            continue;
        };
        let (digits, radix) = match reference.strip_prefix(b"x") {
            Some(hex) => (hex, 16),
            None => (reference, 10),
        };
        let end = digits.iter().position(|byte| *byte == b';');
        let value = end.and_then(|end| digits.get(..end)).and_then(|digits| {
            let digits = std::str::from_utf8(digits).ok()?;
            Some(u32::from_str_radix(digits, radix).unwrap_or(u32::MAX))
        });
        if let Some(value) = value
            && !char::from_u32(value).is_some_and(is_xml_char)
        {
            return Some((u64::try_from(offset).unwrap_or(u64::MAX), value));
        }
        offset = offset.saturating_add(2);
        rest = reference;
    }
    None
}

/// Whether `character` is in the `Char` production of XML 1.0.
fn is_xml_char(character: char) -> bool {
    matches!(
        character,
        '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..
    )
}

/// The error for a character XML does not allow, named by its code point so that the
/// message never carries the character itself.
fn not_allowed(what: &str, character: u32, position: u64) -> Error {
    Error::Xml {
        message: format!("{what} U+{character:04X} is not allowed in XML"),
        position,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    use names::{XBRLI, ix, xbrli};

    /// A reader of `xml`, whose decoded document lives until the test ends.
    fn read_with(xml: &[u8], limits: Limits) -> Result<XmlReader<'_>> {
        let document = Box::leak(Box::new(Document::decode(xml, &limits)?));
        XmlReader::new(document, limits)
    }

    fn reader(xml: &str) -> XmlReader<'_> {
        read_with(xml.as_bytes(), Limits::default()).unwrap()
    }

    fn first_start<'i>(reader: &mut XmlReader<'i>) -> BytesStart<'i> {
        loop {
            if let Event::Start(start) = reader.next().unwrap() {
                return start;
            }
        }
    }

    /// The language in scope at each start tag, by local name.
    fn languages(xml: &str) -> Vec<(String, Option<String>)> {
        let mut reader = reader(xml);
        let mut languages = Vec::new();
        loop {
            match reader.next().unwrap() {
                Event::Start(start) => languages.push((
                    start.local_name().as_ref().to_owned(),
                    reader.language().map(|language| language.to_string()),
                )),
                Event::Eof => return languages,
                _ => {}
            }
        }
    }

    #[test]
    fn xml_lang_is_inherited_until_redeclared_or_emptied() {
        let found = languages(
            r#"<a xml:lang="en-US"><b><c xml:lang=" es "/></b><d xml:lang=""><e/></d><f/></a>"#,
        );
        let expected: Vec<(String, Option<String>)> = [
            ("a", Some("en-US")),
            ("b", Some("en-US")),
            ("c", Some("es")),
            ("d", None),
            ("e", None),
            ("f", Some("en-US")),
        ]
        .into_iter()
        .map(|(name, language)| (name.to_owned(), language.map(str::to_owned)))
        .collect();
        assert_eq!(found, expected);
    }

    fn first_error(xml: &[u8], limits: Limits) -> Option<Error> {
        let mut reader = match read_with(xml, limits) {
            Ok(reader) => reader,
            Err(error) => return Some(error),
        };
        std::iter::from_fn(|| match reader.next() {
            Ok(Event::Eof) => None,
            event => Some(event),
        })
        .find_map(Result::err)
    }

    #[test]
    fn rejects_malformed_or_oversized_languages() {
        let error = |xml: &[u8]| first_error(xml, Limits::default());
        assert!(matches!(
            error(b"<a xml:lang=en></a>"),
            Some(Error::Xml { .. })
        ));
        assert!(matches!(
            error(br#"<a xml:lang="&bogus;"></a>"#),
            Some(Error::Xml { .. })
        ));
        let limits = Limits {
            max_attribute_bytes: 2,
            ..Limits::default()
        };
        assert!(matches!(
            first_error(br#"<a xml:lang="en-US"></a>"#, limits),
            Some(Error::LimitExceeded {
                limit: Limit::AttributeBytes,
                ..
            })
        ));
    }

    #[test]
    fn xml_lang_in_another_attribute_value_declares_no_language() {
        assert_eq!(
            languages(r#"<a title="xml:lang"/>"#),
            [("a".to_owned(), None)]
        );
    }

    #[test]
    fn rejects_undefined_entities_in_attribute_values() {
        let mut reader = reader(r#"<a id="&bogus;"/>"#);
        let start = first_start(&mut reader);
        assert!(matches!(
            reader.attribute(&start, names::ID),
            Err(Error::Xml { .. })
        ));
        assert!(matches!(
            reader.attributes_as_written(&start),
            Err(Error::Xml { .. })
        ));
    }

    #[test]
    fn names_with_undeclared_prefixes_have_no_namespace() {
        let mut reader = reader(r#"<u:a u:id="x"/>"#);
        let start = first_start(&mut reader);
        assert_eq!(reader.element_name(&start).namespace(), "");
        assert_eq!(reader.attribute(&start, names::ID).unwrap(), None);
    }

    #[test]
    fn rejects_invalid_character_references() {
        assert!(matches!(
            first_error(b"<a>&#xFFFFFFFF;</a>", Limits::default()),
            Some(Error::Xml { .. })
        ));
    }

    #[test]
    fn rejects_characters_outside_the_xml_char_production() {
        let cases: [(&[u8], &str, u64); 7] = [
            (b"<a>a\x01b</a>", "character U+0001", 4),
            (b"<a x='\x1f'/>", "character U+001F", 6),
            (b"<a><!-- \x0b --></a>", "character U+000B", 8),
            ("<a>\u{FFFE}</a>".as_bytes(), "character U+FFFE", 3),
            (b"<a>&#xFFFF;</a>", "character reference to U+FFFF", 11),
            (
                b"<a><b unread='a&#x1;'/></a>",
                "character reference to U+0001",
                15,
            ),
            (
                b"<a><b c='&#99999999999;'/></a>",
                "character reference to U+FFFFFFFF",
                9,
            ),
        ];
        for (xml, message, position) in cases {
            let error = first_error(xml, Limits::default());
            let expected = Error::Xml {
                message: format!("{message} is not allowed in XML"),
                position,
            };
            assert_eq!(error, Some(expected), "{xml:?}");
        }
    }

    #[test]
    fn finds_forbidden_characters_at_any_offset() {
        for at in 0..140 {
            for (character, encoded) in [(0x01, "\u{1}"), (0x1F, "\u{1F}"), (0xFFFE, "\u{FFFE}")] {
                let input = format!("{}{encoded}\t\n\r\u{EFFF}{}", "a".repeat(at), "b".repeat(9));
                let at = u64::try_from(at).unwrap();
                assert_eq!(forbidden_character(input.as_bytes()), Some((at, character)));
            }
        }
        assert_eq!(
            forbidden_character("\t\n\r\u{EFFF}\u{FFFD}é€😀".repeat(5).as_bytes()),
            None
        );
    }

    #[test]
    fn a_document_has_exactly_one_root_element_and_no_text_outside_it() {
        for (xml, expected) in [
            ("", "the document has no root element"),
            ("hello", "text outside the root element"),
            ("<!-- c --> <?p?>", "the document has no root element"),
            ("<a/>x", "text outside the root element"),
            ("<a/>&amp;", "text outside the root element"),
            ("<a/><b/>", "the document has a second root element"),
        ] {
            let message = match first_error(xml.as_bytes(), Limits::default()) {
                Some(Error::Xml { message, .. }) => message,
                other => format!("{other:?}"),
            };
            assert_eq!(message, expected, "{xml:?}");
        }
        let prolog = "\u{FEFF}<?xml version='1.0'?>\n<!-- c -->\r\n\t<a>x</a>\n<!-- d -->\n";
        assert_eq!(first_error(prolog.as_bytes(), Limits::default()), None);
    }

    #[test]
    fn accepts_whitespace_references_and_references_in_character_data() {
        let xml = "<a b='&#x9;&#10;&#xD;&#xE9;'>&#x9;\u{1F600}<![CDATA[&#x1;]]><!-- &#x1; --></a>";
        assert_eq!(first_error(xml.as_bytes(), Limits::default()), None);
    }

    #[test]
    fn read_text_reports_an_unexpected_end_of_document() {
        let mut reader = reader("<a>text");
        first_start(&mut reader);
        assert!(matches!(reader.read_text(), Err(Error::Xml { .. })));
    }

    #[test]
    fn rejects_documents_above_the_size_limit() {
        let limits = Limits {
            max_document_bytes: 4,
            ..Limits::default()
        };
        assert!(matches!(
            read_with(b"<a></a>", limits),
            Err(Error::LimitExceeded {
                limit: Limit::DocumentBytes,
                ..
            })
        ));
    }

    fn declaring(prefixes: usize) -> String {
        let mut xml = String::from("<a");
        for index in 0..prefixes {
            write!(xml, r#" xmlns:p{index}="urn:example:{index}""#).unwrap();
        }
        xml + "><b/></a>"
    }

    fn read_all(xml: &str, limits: Limits) -> Result<()> {
        let mut reader = read_with(xml.as_bytes(), limits)?;
        while !matches!(reader.next()?, Event::Eof) {}
        Ok(())
    }

    #[test]
    fn accepts_the_namespace_declarations_of_real_filings() {
        // Apple's 2019 10-K declares 187 namespaces on its root element.
        assert!(read_all(&declaring(200), Limits::default()).is_ok());
    }

    #[test]
    fn rejects_namespace_declarations_above_the_limit() {
        let limits = Limits {
            max_namespace_bindings: 3,
            ..Limits::default()
        };
        assert!(read_all(&declaring(3), limits).is_ok());
        assert_eq!(
            read_all(&declaring(4), limits),
            Err(Error::LimitExceeded {
                limit: Limit::NamespaceBindings,
                actual: 4,
                max: 3,
            })
        );
    }

    #[test]
    fn rejects_nesting_above_the_depth_limit() {
        let limits = Limits {
            max_depth: 2,
            ..Limits::default()
        };
        let mut reader = read_with(b"<a><b><c/></b></a>", limits).unwrap();
        let error = loop {
            if let Err(error) = reader.next() {
                break error;
            }
        };
        assert!(matches!(
            error,
            Error::LimitExceeded {
                limit: Limit::Depth,
                actual: 3,
                ..
            }
        ));
    }

    #[test]
    fn never_expands_entities_declared_in_the_document() {
        let xml = r#"<!DOCTYPE a [<!ENTITY lol "lol"><!ENTITY xxe SYSTEM "file:///etc/passwd">]>
            <a>&lol;&xxe;</a>"#;
        let mut reader = reader(xml);
        first_start(&mut reader);
        assert!(matches!(
            reader.read_text(),
            Err(Error::Xml { message, .. }) if message == "undefined entity `&lol;`"
        ));
    }

    #[test]
    fn read_text_resolves_predefined_and_character_references() {
        let mut reader = reader("<a>A &amp; B &#x2014; <b>C</b><![CDATA[<D>]]></a>");
        first_start(&mut reader);
        assert_eq!(reader.read_text().unwrap(), "A & B \u{2014} C<D>");
        assert_eq!(reader.depth(), 0);
    }

    #[test]
    fn read_text_enforces_the_text_limit() {
        let limits = Limits {
            max_text_bytes: 3,
            ..Limits::default()
        };
        let mut reader = read_with(b"<a>abcd</a>", limits).unwrap();
        first_start(&mut reader);
        assert!(matches!(
            reader.read_text(),
            Err(Error::LimitExceeded {
                limit: Limit::TextBytes,
                ..
            })
        ));
    }

    #[test]
    fn event_start_is_the_offset_of_the_tag() {
        let mut reader = reader("<r>text<a/></r>");
        first_start(&mut reader);
        first_start(&mut reader);
        assert_eq!(reader.event_start(), 7);
    }

    #[test]
    fn skip_consumes_the_whole_element() {
        let mut reader = reader("<r><a><b>x</b></a><c/></r>");
        first_start(&mut reader);
        first_start(&mut reader);
        reader.skip().unwrap();
        assert_eq!(first_start(&mut reader).local_name().as_ref(), "c");
    }

    #[test]
    fn reports_unexpected_end_of_document() {
        let mut reader = reader("<a><b>");
        first_start(&mut reader);
        assert!(matches!(reader.skip(), Err(Error::Xml { .. })));
    }

    #[test]
    fn reports_malformed_xml_with_its_position() {
        let mut reader = reader("<a></b>");
        let error = loop {
            if let Err(error) = reader.next() {
                break error;
            }
        };
        assert!(matches!(error, Error::Xml { position: 3, .. }));
    }

    #[test]
    fn matches_elements_by_namespace_not_prefix() {
        let xml = format!(r#"<x:context xmlns:x="{XBRLI}"/>"#);
        let mut reader = reader(&xml);
        let start = first_start(&mut reader);
        assert_eq!(reader.element(&start), Some(xbrli::Element::Context));
        assert_eq!(reader.element::<ix::Element>(&start), None);
        assert_eq!(reader.element_name(&start).to_string(), "x:context");
    }

    #[test]
    fn reads_attributes_by_namespace() {
        let mut reader =
            reader(r#"<a xmlns:l="http://www.w3.org/1999/xlink" id=" c&amp;1 " l:href="s.xsd"/>"#);
        let start = first_start(&mut reader);
        assert_eq!(
            reader.attribute(&start, names::ID).unwrap().as_deref(),
            Some(" c&1 ")
        );
        assert_eq!(
            reader
                .attribute(&start, names::xlink::HREF)
                .unwrap()
                .as_deref(),
            Some("s.xsd")
        );
        assert_eq!(reader.attribute(&start, names::SCHEME).unwrap(), None);
        assert!(matches!(
            reader.required_attribute(&start, "a", names::SCHEME),
            Err(Error::MissingAttribute {
                element: "a",
                attribute: "scheme",
                ..
            })
        ));
    }

    #[test]
    fn enforces_the_attribute_limit() {
        let limits = Limits {
            max_attribute_bytes: 2,
            ..Limits::default()
        };
        let mut reader = read_with(br#"<a id="abc"/>"#, limits).unwrap();
        let start = first_start(&mut reader);
        assert!(matches!(
            reader.attribute(&start, names::ID),
            Err(Error::LimitExceeded {
                limit: Limit::AttributeBytes,
                ..
            })
        ));
    }

    #[test]
    fn resolves_qnames_in_scope() {
        let mut reader = reader(r#"<a xmlns="urn:default" xmlns:p="urn:p"/>"#);
        first_start(&mut reader);
        let prefixed = reader.resolve_qname(" p:Name ").unwrap();
        assert_eq!(prefixed, QName::new("urn:p", "Name"));
        assert_eq!(prefixed.prefix(), Some("p"));
        assert_eq!(
            reader.resolve_qname("Plain").unwrap(),
            QName::new("urn:default", "Plain")
        );
        assert!(matches!(
            reader.resolve_qname("q:Name"),
            Err(Error::UnboundPrefix { prefix, .. }) if prefix == "q"
        ));
        assert!(matches!(
            reader.resolve_qname("p:"),
            Err(Error::InvalidQName { .. })
        ));
    }

    #[test]
    fn unprefixed_qnames_without_default_namespace_have_no_namespace() {
        let mut reader = reader("<a/>");
        first_start(&mut reader);
        assert_eq!(
            reader.resolve_qname("Plain").unwrap(),
            QName::new("", "Plain")
        );
    }
}
