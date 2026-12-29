//! Reader for Inline XBRL 1.1 documents.

mod content;
mod continuation;
mod non_fraction;
mod non_numeric;
mod number;
mod relationships;
mod set;
mod structure;

use std::collections::{BTreeSet, HashSet};

use quick_xml::events::{BytesStart, Event};
use url::Url;

pub use set::DocumentSet;
use set::Layout;
use structure::HeaderContent;

use crate::{
    error::{Error, Result},
    limits::{Limit, Limits},
    model::{Fact, Finding, Footnote, Report, Rule, Warning},
    resources::{ContextNotes, OtherContent, for_each_child, read_context, read_unit},
    transform::TransformRegistry,
    validate,
    xml::{
        Document, XmlReader,
        names::{self, IX, LINK, ix::Element, link, xbrli, xlink},
    },
};

/// Reads Inline XBRL 1.1 documents.
///
/// The reader applies the format transformations of the registry it is given;
/// [`Profile::transforms`](crate::Profile::transforms) returns those of a profile.
/// Taxonomy schemas a document references are recorded in [`Report::schema_refs`]
/// and never downloaded.
///
/// ```
/// use ixtick_core::{FactValue, Reader, transform::TransformRegistry};
/// use rust_decimal::Decimal;
///
/// let html = br#"<html xmlns="http://www.w3.org/1999/xhtml"
///     xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
///     xmlns:ixt="http://www.xbrl.org/inlineXBRL/transformation/2020-02-12"
///     xmlns:xbrli="http://www.xbrl.org/2003/instance"
///     xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
///     xmlns:us-gaap="http://fasb.org/us-gaap/2025"><body>
///   <ix:header><ix:resources>
///     <xbrli:context id="c-1">
///       <xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">1</xbrli:identifier></xbrli:entity>
///       <xbrli:period><xbrli:instant>2026-09-26</xbrli:instant></xbrli:period>
///     </xbrli:context>
///     <xbrli:unit id="usd"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
///   </ix:resources></ix:header>
///   <p>Total assets: $<ix:nonFraction name="us-gaap:Assets" contextRef="c-1" unitRef="usd"
///     decimals="-6" scale="6" format="ixt:num-dot-decimal">359,241</ix:nonFraction> million</p>
/// </body></html>"#;
///
/// let report = Reader::new(TransformRegistry::xbrl_international()).read(html)?;
/// assert_eq!(report.facts.first().unwrap().value, FactValue::Numeric(Decimal::new(359_241_000_000, 0)));
/// # Ok::<(), ixtick_core::Error>(())
/// ```
#[derive(Debug, Default)]
pub struct Reader {
    transforms: TransformRegistry,
    limits: Limits,
    target: Option<String>,
}

impl Reader {
    /// A reader applying `transforms`, with the default [`Limits`].
    #[must_use]
    pub fn new(transforms: TransformRegistry) -> Self {
        Self {
            transforms,
            limits: Limits::default(),
            target: None,
        }
    }

    /// Replaces the [`Limits`] applied to each document.
    ///
    /// ```
    /// use ixtick_core::{Error, Limit, Limits, Reader};
    ///
    /// let reader = Reader::default().with_limits(Limits::default().with_max_document_bytes(8));
    /// let result = reader.read(b"<html></html>");
    /// assert!(matches!(result, Err(Error::LimitExceeded { limit: Limit::DocumentBytes, .. })));
    /// ```
    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Reads the report of a target document instead of the default one.
    ///
    /// Facts and references with a `target` attribute belong to the target document of
    /// that name, and the others to the default target document. Each is a report of
    /// its own: facts of the other target documents are left out with a
    /// [`Warning::OtherTarget`].
    ///
    /// ```
    /// use ixtick_core::{Warning, Reader};
    ///
    /// let html = br#"<html xmlns="http://www.w3.org/1999/xhtml"
    ///     xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
    ///     xmlns:xbrli="http://www.xbrl.org/2003/instance"
    ///     xmlns:dei="http://xbrl.sec.gov/dei/2025"><body>
    ///   <ix:header><ix:resources>
    ///     <xbrli:context id="c-1">
    ///       <xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">1</xbrli:identifier></xbrli:entity>
    ///       <xbrli:period><xbrli:instant>2026-09-26</xbrli:instant></xbrli:period>
    ///     </xbrli:context>
    ///   </ix:resources></ix:header>
    ///   <ix:nonNumeric name="dei:EntityRegistrantName" contextRef="c-1">Example</ix:nonNumeric>
    ///   <ix:nonNumeric name="dei:DocumentType" contextRef="c-1" target="notes">10-K</ix:nonNumeric>
    /// </body></html>"#;
    ///
    /// let default = Reader::default().read(html)?;
    /// assert_eq!(default.facts.len(), 1);
    /// assert_eq!(default.warnings, [Warning::OtherTarget { target: Some("notes".into()), facts: 1 }]);
    ///
    /// let notes = Reader::default().with_target("notes").read(html)?;
    /// assert_eq!(notes.facts.first().unwrap().concept.local_name(), "DocumentType");
    /// # Ok::<(), ixtick_core::Error>(())
    /// ```
    #[must_use]
    pub fn with_target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }

    /// Reads one Inline XBRL document, which must be well-formed XHTML.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] when the document is not well-formed, breaks the Inline
    /// XBRL or XBRL rules, uses a format the registry does not know, or exceeds a limit.
    pub fn read(&self, input: &[u8]) -> Result<Report> {
        let document = Document::decode(input, &self.limits)?;
        let mut report = self
            .build(&document)
            .map_err(|error| document.locate(error))?;
        document.translate(report.positions_mut());
        for finding in &mut report.findings {
            finding.document = finding.position.map(|_| 0);
        }
        Ok(report)
    }

    /// Reads the documents of an Inline XBRL document set, in the order the set gives
    /// them, into one report: identifiers are unique across the set, and headers,
    /// continuations and relationships may be spread over its documents. Each schema
    /// reference is resolved against the URL of the document that holds it, so
    /// [`Report::schema_refs`] holds absolute URLs, and every fact and finding names
    /// its document in [`Report::documents`].
    ///
    /// ```
    /// use ixtick_core::{DocumentSet, Reader};
    ///
    /// let head = br#"<html xmlns="http://www.w3.org/1999/xhtml"
    ///     xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:link="http://www.xbrl.org/2003/linkbase"
    ///     xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:xbrli="http://www.xbrl.org/2003/instance"><body>
    ///   <ix:header><ix:references><link:schemaRef xlink:type="simple" xlink:href="acme.xsd"/></ix:references>
    ///   <ix:resources><xbrli:context id="c">
    ///     <xbrli:entity><xbrli:identifier scheme="http://example.com">1</xbrli:identifier></xbrli:entity>
    ///     <xbrli:period><xbrli:instant>2026-12-31</xbrli:instant></xbrli:period>
    ///   </xbrli:context></ix:resources></ix:header>
    /// </body></html>"#;
    /// let notes = br#"<html xmlns="http://www.w3.org/1999/xhtml"
    ///     xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:acme="http://example.com/acme"><body>
    ///   <ix:nonNumeric name="acme:Policies" contextRef="c">Accounting policies</ix:nonNumeric>
    /// </body></html>"#;
    /// let set = DocumentSet::new()
    ///     .with_document("file:///filing/head.xhtml", head)
    ///     .with_document("file:///filing/notes/notes.xhtml", notes);
    /// let report = Reader::default().read_document_set(&set)?;
    /// assert_eq!(report.schema_refs, ["file:///filing/acme.xsd"]);
    /// assert_eq!(report.facts[0].inline.as_ref().unwrap().document, 1);
    /// assert!(report.findings.is_empty());
    /// # Ok::<(), ixtick_core::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::LimitExceeded`] when the set has more documents than
    /// [`Limits::max_set_documents`] or more bytes than
    /// [`Limits::max_document_set_bytes`], [`Error::InvalidUrl`] when a URL is not
    /// absolute, [`Error::RepeatedDocument`] when the set names a document twice, and
    /// any error [`Reader::read`] returns, as [`Error::InDocument`] naming the
    /// document it is in. The whole set fails: no report is returned.
    pub fn read_document_set(&self, set: &DocumentSet<'_>) -> Result<Report> {
        let documents = set.checked(&self.limits)?;
        let mut layout = Layout::default();
        let mut builder = ReportBuilder::new(&self.transforms, self.limits, self.target.as_deref());
        builder.in_set = true;
        for (url, bytes) in documents {
            let placed = layout.decode(url, bytes, &self.limits)?;
            builder.document_url = Some(placed.url.clone());
            let read = XmlReader::starting_at(&placed.document, self.limits, placed.start)
                .and_then(|mut reader| builder.read_document(&mut reader));
            if let Err(error) = read {
                return Err(placed.locate(error));
            }
            layout.push(placed);
        }
        let mut report = builder.finish().map_err(|error| layout.locate(error))?;
        layout.place(&mut report);
        report.documents = layout.urls();
        Ok(report)
    }

    /// The report in `document`, with positions in its decoded text.
    fn build(&self, document: &Document<'_>) -> Result<Report> {
        let mut reader = XmlReader::new(document, self.limits)?;
        let mut builder = ReportBuilder::new(&self.transforms, self.limits, self.target.as_deref());
        builder.read_document(&mut reader)?;
        builder.finish()
    }
}

/// A part of the document whose children are read by rules of their own.
enum Part {
    /// The body, or content that `ix:hidden` should not hold.
    Body {
        hidden: bool,
    },
    Header(HeaderContent),
    Hidden {
        empty: bool,
        position: u64,
    },
}

/// A part of the document being read, at the depth of the element it starts at.
struct Scope {
    depth: usize,
    part: Part,
}

struct ReportBuilder<'t> {
    transforms: &'t TransformRegistry,
    limits: Limits,
    target: Option<&'t str>,
    fact_targets: Vec<Option<String>>,
    report: Report,
    context_ids: HashSet<String>,
    unit_ids: HashSet<String>,
    element_ids: HashSet<String>,
    ids: HashSet<String>,
    fact_positions: Vec<u64>,
    text_facts: Vec<non_numeric::TextFact>,
    continuations: Vec<non_numeric::Continuation>,
    footnotes: Vec<(Footnote, non_numeric::Chain)>,
    relationships: Vec<relationships::PendingRelationship>,
    unsupported_fact_ids: HashSet<String>,
    holder_ancestors: Vec<Vec<usize>>,
    open_holders: Vec<usize>,
    /// The bytes of the content of the holders inside others.
    nested_text: usize,
    findings: Vec<Finding>,
    has_header: bool,
    has_resources: bool,
    reference_targets: HashSet<Option<String>>,
    /// The URL of the document being read, for a document set: its schema references
    /// are resolved against it.
    document_url: Option<Url>,
    /// Whether the report is read from a document set, which messages then name.
    in_set: bool,
}

impl<'t> ReportBuilder<'t> {
    fn new(transforms: &'t TransformRegistry, limits: Limits, target: Option<&'t str>) -> Self {
        Self {
            transforms,
            limits,
            target,
            fact_targets: Vec::new(),
            report: Report::default(),
            context_ids: HashSet::new(),
            unit_ids: HashSet::new(),
            element_ids: HashSet::new(),
            ids: HashSet::new(),
            fact_positions: Vec::new(),
            text_facts: Vec::new(),
            continuations: Vec::new(),
            footnotes: Vec::new(),
            relationships: Vec::new(),
            unsupported_fact_ids: HashSet::new(),
            holder_ancestors: Vec::new(),
            open_holders: Vec::new(),
            nested_text: 0,
            findings: Vec::new(),
            has_header: false,
            has_resources: false,
            reference_targets: HashSet::new(),
            document_url: None,
            in_set: false,
        }
    }

    /// Reads the elements of the document. Headers can be nested, against the
    /// specification, so the elements being read are kept in a `Vec` and not on the
    /// call stack.
    fn read_document(&mut self, reader: &mut XmlReader<'_>) -> Result<()> {
        let mut around: Vec<Scope> = Vec::new();
        let mut current = Scope {
            depth: reader.depth(),
            part: Part::Body { hidden: false },
        };
        loop {
            match reader.next()? {
                Event::Start(start) => {
                    let entered = self.read_part_child(reader, &start, &mut current.part)?;
                    let depth = reader.depth();
                    around.extend(
                        entered.map(|part| std::mem::replace(&mut current, Scope { depth, part })),
                    );
                }
                Event::End(_) if reader.depth() < current.depth => {
                    self.check_part(&current.part);
                    current = match around.pop() {
                        Some(scope) => scope,
                        None => return Ok(()),
                    };
                }
                Event::Eof if around.is_empty() => return Ok(()),
                Event::Eof => return Err(reader.unexpected_eof()),
                _ => {}
            }
        }
    }

    /// Reads a child of `part`, or returns the part of the document it starts.
    fn read_part_child(
        &mut self,
        reader: &mut XmlReader<'_>,
        child: &BytesStart<'_>,
        part: &mut Part,
    ) -> Result<Option<Part>> {
        match part {
            Part::Body { hidden } => self.read_element(reader, child, *hidden),
            Part::Header(content) => self.read_header_child(reader, child, content),
            Part::Hidden { empty, .. } => {
                *empty = false;
                self.read_hidden_child(reader, child)
            }
        }
    }

    /// Checks a part of the document once all of it is read.
    fn check_part(&mut self, part: &Part) {
        if let Part::Hidden {
            empty: true,
            position,
        } = part
        {
            let message = "ix:hidden must contain at least one fact".to_owned();
            self.find(Rule::EmptyElement, message, Some(*position));
        }
    }

    /// Reads an element of the body, or returns the part of the document it starts.
    fn read_element(
        &mut self,
        reader: &mut XmlReader<'_>,
        start: &BytesStart<'_>,
        hidden: bool,
    ) -> Result<Option<Part>> {
        match reader.element(start) {
            Some(Element::Header) => {
                self.has_header = true;
                self.check_attributes(reader, start, Element::Header)?;
                return Ok(Some(Part::Header(HeaderContent::default())));
            }
            Some(Element::NonFraction) => {
                self.read_non_fraction(reader, start, hidden)?;
            }
            Some(Element::NonNumeric | Element::Continuation | Element::Footnote) => {
                self.read_text_element(reader, start, hidden)?;
            }
            Some(Element::Exclude) => {
                return Err(Error::InvalidContent {
                    element: "ix:exclude",
                    reason: "it must be inside ix:nonNumeric, ix:continuation or ix:footnote",
                    position: reader.position(),
                });
            }
            Some(Element::Fraction) => self.skip_unsupported(reader, start)?,
            Some(Element::Tuple) => self.warn_unsupported(reader, start)?,
            Some(Element::Hidden | Element::References | Element::Resources) => {
                self.find_unexpected(reader, start, "the body: it belongs in ix:header");
            }
            Some(Element::Relationship) => {
                self.find_unexpected(reader, start, "the body: it belongs in ix:resources");
            }
            Some(Element::Other) | None => {}
        }
        Ok(None)
    }

    fn read_header_child(
        &mut self,
        reader: &mut XmlReader<'_>,
        child: &BytesStart<'_>,
        content: &mut HeaderContent,
    ) -> Result<Option<Part>> {
        let element = reader.element(child);
        if !content.accepts(element) {
            self.find_unexpected(reader, child, "ix:header");
        }
        match element {
            Some(Element::References) => self.read_references(reader, child)?,
            Some(Element::Resources) => self.read_resources(reader, child)?,
            Some(Element::Hidden) => {
                self.check_attributes(reader, child, Element::Hidden)?;
                return Ok(Some(Part::Hidden {
                    empty: true,
                    position: reader.event_start(),
                }));
            }
            _ => reader.skip()?,
        }
        Ok(None)
    }

    /// Reads a child of `ix:hidden`, which must be a fact or a footnote.
    fn read_hidden_child(
        &mut self,
        reader: &mut XmlReader<'_>,
        child: &BytesStart<'_>,
    ) -> Result<Option<Part>> {
        let element = reader.element(child);
        if !structure::allowed_in_hidden(element) {
            self.find_unexpected(reader, child, "ix:hidden");
        }
        match element {
            Some(Element::Tuple) => self.warn_unsupported(reader, child)?,
            Some(
                Element::Hidden
                | Element::References
                | Element::Resources
                | Element::Relationship
                | Element::Other,
            )
            | None => {}
            Some(_) => return self.read_element(reader, child, true),
        }
        Ok(Some(Part::Body { hidden: true }))
    }

    fn read_references(
        &mut self,
        reader: &mut XmlReader<'_>,
        start: &BytesStart<'_>,
    ) -> Result<()> {
        self.check_attributes(reader, start, Element::References)?;
        if let Some(id) = reader.token_attribute(start, names::ID)? {
            self.claim_id(reader, &id)?;
        }
        let target = reader.token_attribute(start, names::TARGET)?;
        let selected = target.as_deref() == self.target;
        self.reference_targets.insert(target);
        let position = reader.event_start();
        let mut empty = true;
        for_each_child(reader, |reader, child| {
            empty = false;
            self.read_reference(reader, child, selected)
        })?;
        if empty {
            let message = "ix:references must contain a schemaRef or linkbaseRef".to_owned();
            self.find(Rule::EmptyElement, message, Some(position));
        }
        Ok(())
    }

    /// Reads a child of `ix:references`, keeping its schema reference when the
    /// references are for the target document being read.
    fn read_reference(
        &mut self,
        reader: &mut XmlReader<'_>,
        child: &BytesStart<'_>,
        selected: bool,
    ) -> Result<()> {
        if reader.is(child, link::SCHEMA_REF) {
            let href = reader.required_attribute(child, "link:schemaRef", xlink::HREF)?;
            if selected {
                let href = match &self.document_url {
                    Some(base) => crate::dts::document_url(base, &href).map_or(href, String::from),
                    None => href,
                };
                self.report.schema_refs.push(href);
            }
            return reader.skip();
        }
        if is_named(reader, child, LINK, &["linkbaseRef"]) {
            return self.skip_unsupported(reader, child);
        }
        self.find_unexpected(reader, child, "ix:references");
        reader.skip()
    }

    fn read_resources(&mut self, reader: &mut XmlReader<'_>, start: &BytesStart<'_>) -> Result<()> {
        self.has_resources = true;
        self.check_attributes(reader, start, Element::Resources)?;
        for_each_child(reader, |reader, child| match reader.element(child) {
            Some(xbrli::Element::Context) => {
                let mut notes = ContextNotes::default();
                let context = read_context(reader, child, &mut notes)?;
                self.find_misplaced(&notes.other);
                self.findings.append(&mut notes.findings);
                self.claim_id(reader, &context.id)?;
                register(reader, &mut self.context_ids, &context.id, Limit::Contexts)?;
                self.report.contexts.push(context);
                Ok(())
            }
            Some(xbrli::Element::Unit) => {
                let unit = read_unit(reader, child)?;
                self.claim_id(reader, &unit.id)?;
                register(reader, &mut self.unit_ids, &unit.id, Limit::Units)?;
                self.report.units.push(unit);
                Ok(())
            }
            _ if reader.element::<Element>(child) == Some(Element::Relationship) => {
                self.read_relationship(reader, child)
            }
            _ if is_named(reader, child, LINK, &["roleRef", "arcroleRef"]) => {
                self.skip_unsupported(reader, child)
            }
            _ => {
                self.find_unexpected(reader, child, "ix:resources");
                reader.skip()
            }
        })
    }

    /// Records the Inline XBRL elements among the content a context skipped: no
    /// descendant of `xbrli:context` may be one.
    fn find_misplaced(&mut self, other: &[OtherContent]) {
        for content in other
            .iter()
            .filter(|content| content.name.namespace() == IX)
        {
            let message = format!("{} must not be inside xbrli:context", content.name);
            self.find(Rule::MisplacedIxElement, message, Some(content.position));
        }
    }

    fn skip_unsupported(
        &mut self,
        reader: &mut XmlReader<'_>,
        child: &BytesStart<'_>,
    ) -> Result<()> {
        self.warn_unsupported(reader, child)?;
        reader.skip()
    }

    /// Warns about an element that is not supported yet. The identifier of an
    /// unsupported fact is kept, so relationships to it do not seem to lead nowhere.
    fn warn_unsupported(&mut self, reader: &XmlReader<'_>, start: &BytesStart<'_>) -> Result<()> {
        if matches!(
            reader.element::<Element>(start),
            Some(Element::Fraction | Element::Tuple)
        ) && let Some(id) = reader.token_attribute(start, names::ID)?
        {
            self.unsupported_fact_ids.insert(id);
        }
        let element = reader.element_name(start);
        self.report
            .warnings
            .push(Warning::UnsupportedElement { element });
        Ok(())
    }

    /// Adds a fact whose value is set once its content is read, which keeps facts in
    /// the order their start tags appear, nested facts after the fact around them.
    fn begin_fact(
        &mut self,
        reader: &XmlReader<'_>,
        start: &BytesStart<'_>,
        fact: Fact,
        position: u64,
    ) -> Result<usize> {
        if let Some(id) = &fact.id {
            self.register_element_id(reader, id)?;
        }
        let index = self.report.facts.len();
        reader
            .limits()
            .check(Limit::Facts, index.saturating_add(1))?;
        self.fact_targets
            .push(reader.token_attribute(start, names::TARGET)?);
        self.report.facts.push(fact);
        self.fact_positions.push(position);
        Ok(index)
    }

    /// Registers the identifier of a fact, continuation or footnote, which must be
    /// unique among them.
    fn register_element_id(&mut self, reader: &XmlReader<'_>, id: &str) -> Result<()> {
        self.claim_id(reader, id)?;
        register(reader, &mut self.element_ids, id, Limit::Facts)
    }

    /// Claims an identifier, which must be unique among every element of the document
    /// that has one: facts, continuations, footnotes, references, contexts and units.
    fn claim_id(&mut self, reader: &XmlReader<'_>, id: &str) -> Result<()> {
        if self.ids.insert(id.to_owned()) {
            Ok(())
        } else {
            Err(Error::DuplicateId {
                id: id.to_owned(),
                position: reader.position(),
            })
        }
    }

    /// Resolves continuation chains and checks that every fact refers to a context and
    /// unit of the report, all of which may come after the facts that use them.
    fn finish(mut self) -> Result<Report> {
        self.resolve_text_facts()?;
        for (fact, &position) in self.report.facts.iter().zip(&self.fact_positions) {
            if !self.context_ids.contains(&fact.context_ref) {
                return Err(Error::UnknownContext {
                    id: fact.context_ref.clone(),
                    position,
                });
            }
            if let Some(unit_ref) = &fact.unit_ref
                && !self.unit_ids.contains(unit_ref)
            {
                return Err(Error::UnknownUnit {
                    id: unit_ref.clone(),
                    position,
                });
            }
        }
        self.report.footnotes = std::mem::take(&mut self.footnotes)
            .into_iter()
            .map(|(footnote, _)| footnote)
            .collect();
        self.check_relationships();
        self.find_absent_parts();
        self.keep_target_facts();
        self.findings.extend(validate::report(&self.report));
        self.report.findings = self.findings;
        Ok(self.report)
    }

    /// Records the parts the specification requires at least one of: a header, its
    /// resources, and references for each target document that has facts.
    fn find_absent_parts(&mut self) {
        let whole = if self.in_set {
            "the document set"
        } else {
            "the document"
        };
        if !self.has_header {
            let message = format!("{whole} has no ix:header");
            self.find(Rule::HeaderAbsent, message, None);
        }
        if self.reference_targets.is_empty() {
            let message = format!("{whole} has no ix:references");
            self.find(Rule::ReferencesAbsent, message, None);
        } else {
            let fact_targets: BTreeSet<&Option<String>> = self.fact_targets.iter().collect();
            let missing: Vec<String> = fact_targets
                .into_iter()
                .filter(|target| !self.reference_targets.contains(*target))
                .map(|target| match target {
                    Some(target) => format!("target document `{target}` has no ix:references"),
                    None => "the default target document has no ix:references".to_owned(),
                })
                .collect();
            for message in missing {
                self.find(Rule::ReferencesAbsent, message, None);
            }
        }
        if !self.has_resources {
            let message = format!("{whole} has no ix:resources");
            self.find(Rule::ResourcesAbsent, message, None);
        }
    }
}

fn is_named(
    reader: &XmlReader<'_>,
    start: &BytesStart<'_>,
    namespace: &str,
    names: &[&str],
) -> bool {
    let name = reader.element_name(start);
    name.namespace() == namespace && names.contains(&name.local_name())
}

fn register(
    reader: &XmlReader<'_>,
    ids: &mut HashSet<String>,
    id: &str,
    limit: Limit,
) -> Result<()> {
    if !ids.insert(id.to_owned()) {
        return Err(Error::DuplicateId {
            id: id.to_owned(),
            position: reader.position(),
        });
    }
    reader.limits().check(limit, ids.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::QName;

    fn read(input: &[u8]) -> Result<Report> {
        Reader::new(TransformRegistry::xbrl_international()).read(input)
    }

    fn rules(report: &Report) -> Vec<Rule> {
        report.findings.iter().map(|finding| finding.rule).collect()
    }

    const REFERENCES: &str = r#"<ix:references><link:schemaRef xlink:type="simple" xlink:href="a.xsd"/></ix:references>"#;

    fn rules_of(header: &str, body: &str) -> Vec<Rule> {
        rules(&read(document(&format!("{header}{body}")).as_bytes()).unwrap())
    }

    fn read_with_limits(input: &[u8], limits: Limits) -> Result<Report> {
        Reader::default().with_limits(limits).read(input)
    }

    fn document(header: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
            <html xmlns="http://www.w3.org/1999/xhtml"
                xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
                xmlns:xbrli="http://www.xbrl.org/2003/instance"
                xmlns:link="http://www.xbrl.org/2003/linkbase"
                xmlns:xlink="http://www.w3.org/1999/xlink"
                xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
                xmlns:dei="http://xbrl.sec.gov/dei/2025">
            <head><title>10-K</title></head>
            <body><div style="display:none">{header}</div><p>Body &#160;text</p></body>
            </html>"#
        )
    }

    const CONTEXT: &str = r#"<xbrli:context id="c-1">
        <xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">1</xbrli:identifier></xbrli:entity>
        <xbrli:period><xbrli:instant>2025-12-31</xbrli:instant></xbrli:period>
    </xbrli:context>"#;

    const UNIT: &str =
        r#"<xbrli:unit id="usd"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>"#;

    #[test]
    fn reads_references_contexts_and_units() {
        let html = document(&format!(
            r#"<ix:header>
                <ix:hidden><ix:nonNumeric name="dei:X" contextRef="c-1">x</ix:nonNumeric></ix:hidden>
                <ix:references><link:schemaRef xlink:type="simple" xlink:href="aapl-20260926.xsd"/></ix:references>
                <ix:resources>{CONTEXT}{UNIT}</ix:resources>
            </ix:header>"#
        ));
        let report = read(html.as_bytes()).unwrap();
        assert_eq!(report.schema_refs, vec!["aapl-20260926.xsd".to_owned()]);
        assert_eq!(report.contexts.len(), 1);
        assert!(report.context("c-1").is_some());
        assert!(report.unit("usd").is_some());
        assert_eq!(report.facts.len(), 1);
        assert_eq!(report.facts.first().unwrap().value.as_text(), Some("x"));
        assert_eq!(report.warnings, []);
    }

    #[test]
    fn warns_about_unsupported_header_elements() {
        let html = document(
            r#"<ix:header>
                <ix:references><link:linkbaseRef xlink:href="x.xml"/></ix:references>
                <ix:resources><link:roleRef roleURI="urn:role"/></ix:resources>
            </ix:header>"#,
        );
        let report = read(html.as_bytes()).unwrap();
        let skipped: Vec<String> = report.warnings.iter().map(ToString::to_string).collect();
        assert_eq!(
            skipped,
            [
                "unsupported element link:linkbaseRef was skipped",
                "unsupported element link:roleRef was skipped",
            ]
        );
        assert_eq!(report.findings, []);
        assert_eq!(
            report.warnings.first(),
            Some(&Warning::UnsupportedElement {
                element: QName::new("http://www.xbrl.org/2003/linkbase", "linkbaseRef")
            })
        );
    }

    #[test]
    fn valid_headers_have_no_findings() {
        let header = format!(
            r#"<ix:header>
                <ix:hidden><ix:nonNumeric name="dei:X" contextRef="c-1" xml:lang="en">x</ix:nonNumeric></ix:hidden>
                {REFERENCES}{REFERENCES}
                <ix:resources>{CONTEXT}{UNIT}</ix:resources>
            </ix:header>"#
        );
        let body = r#"<ix:nonFraction name="dei:N" contextRef="c-1" unitRef="usd" decimals="0" xsi:nil="false" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:ex="urn:ex" ex:note="kept">1</ix:nonFraction>"#;
        assert_eq!(rules_of(&header, body), []);
    }

    #[test]
    fn header_content_must_follow_the_schema_order() {
        let header = format!(
            "<ix:header><ix:resources>{CONTEXT}</ix:resources>{REFERENCES}<p/></ix:header>"
        );
        assert_eq!(
            rules_of(&header, ""),
            [Rule::UnexpectedElement, Rule::UnexpectedElement]
        );
    }

    #[test]
    fn hidden_must_hold_facts_inside_the_header() {
        let empty = format!(
            "<ix:header><ix:hidden/>{REFERENCES}<ix:resources>{CONTEXT}</ix:resources></ix:header>"
        );
        assert_eq!(rules_of(&empty, ""), [Rule::EmptyElement]);
        let nested = format!(
            r#"<ix:header><ix:hidden><ix:hidden><ix:nonNumeric name="dei:X" contextRef="c-1">x</ix:nonNumeric></ix:hidden></ix:hidden>{REFERENCES}<ix:resources>{CONTEXT}</ix:resources></ix:header>"#
        );
        let report = read(document(&nested).as_bytes()).unwrap();
        assert_eq!(rules(&report), [Rule::UnexpectedElement]);
        assert_eq!(report.facts.len(), 1);
        let outside =
            format!("<ix:header>{REFERENCES}<ix:resources>{CONTEXT}</ix:resources></ix:header>");
        assert_eq!(
            rules_of(
                &outside,
                r#"<ix:hidden><ix:nonNumeric name="dei:X" contextRef="c-1">x</ix:nonNumeric></ix:hidden>"#
            ),
            [Rule::UnexpectedElement]
        );
    }

    #[test]
    fn references_must_hold_taxonomy_references() {
        let resources = format!("<ix:resources>{CONTEXT}{UNIT}</ix:resources>");
        assert_eq!(
            rules_of(
                &format!("<ix:header><ix:references/>{resources}</ix:header>"),
                ""
            ),
            [Rule::EmptyElement]
        );
        assert_eq!(
            rules_of(
                &format!("<ix:header><ix:references>{UNIT}</ix:references>{resources}</ix:header>"),
                ""
            ),
            [Rule::UnexpectedElement]
        );
    }

    #[test]
    fn each_target_document_needs_references() {
        let header = format!(
            r#"<ix:header><ix:references target="notes"><link:schemaRef xlink:type="simple" xlink:href="a.xsd"/></ix:references><ix:resources>{CONTEXT}</ix:resources></ix:header>"#
        );
        let body = r#"<ix:nonNumeric name="dei:X" contextRef="c-1">x</ix:nonNumeric>
            <ix:nonNumeric name="dei:Y" contextRef="c-1" target="notes">y</ix:nonNumeric>"#;
        let report = read(document(&format!("{header}{body}")).as_bytes()).unwrap();
        assert_eq!(rules(&report), [Rule::ReferencesAbsent]);
        assert_eq!(
            report.findings.first().unwrap().message,
            "the default target document has no ix:references"
        );
    }

    #[test]
    fn inline_elements_must_not_be_inside_contexts() {
        let context = r#"<xbrli:context id="c-1">
            <xbrli:entity><xbrli:identifier scheme="s">1</xbrli:identifier>
                <xbrli:segment><ix:continuation id="k">x</ix:continuation></xbrli:segment>
            </xbrli:entity>
            <xbrli:period><xbrli:instant>2025-12-31</xbrli:instant></xbrli:period>
        </xbrli:context>"#;
        let header =
            format!("<ix:header>{REFERENCES}<ix:resources>{context}</ix:resources></ix:header>");
        assert_eq!(rules_of(&header, ""), [Rule::MisplacedIxElement]);
    }

    #[test]
    fn inline_elements_accept_only_their_attributes() {
        let header = format!(
            r#"<ix:header><ix:hidden xml:lang="en"><ix:nonNumeric name="dei:X" contextRef="c-1">x</ix:nonNumeric></ix:hidden>{REFERENCES}<ix:resources>{CONTEXT}</ix:resources></ix:header>"#
        );
        let body = r#"<ix:nonNumeric name="dei:Y" contextRef="c-1" bar="1" ix:bar="2" xbrli:bar="3">y</ix:nonNumeric>"#;
        let report = read(document(&format!("{header}{body}")).as_bytes()).unwrap();
        assert_eq!(
            rules(&report),
            [
                Rule::UnexpectedAttribute,
                Rule::UnexpectedAttribute,
                Rule::UnexpectedAttribute,
                Rule::InvalidAttributeContent
            ]
        );
        let messages: Vec<&str> = report
            .findings
            .iter()
            .map(|finding| finding.message.as_str())
            .collect();
        assert_eq!(
            messages,
            [
                "ix:hidden does not allow attribute xml:lang",
                "ix:nonNumeric does not allow attribute bar",
                "ix:nonNumeric does not allow attribute ix:bar",
                "ix:nonNumeric has attribute xbrli:bar of the XBRL instance namespace"
            ]
        );
    }

    #[test]
    fn identifiers_are_unique_across_every_element() {
        let header = format!(
            r#"<ix:header><ix:references id="c-1"><link:schemaRef xlink:type="simple" xlink:href="a.xsd"/></ix:references><ix:resources>{CONTEXT}</ix:resources></ix:header>"#
        );
        assert!(matches!(
            read(document(&header).as_bytes()),
            Err(Error::DuplicateId { id, .. }) if id == "c-1"
        ));
        let header =
            format!("<ix:header>{REFERENCES}<ix:resources>{CONTEXT}</ix:resources></ix:header>");
        let body = r#"<ix:nonNumeric id="c-1" name="dei:X" contextRef="c-1">x</ix:nonNumeric>"#;
        assert!(matches!(
            read(document(&format!("{header}{body}")).as_bytes()),
            Err(Error::DuplicateId { .. })
        ));
    }

    #[test]
    fn rejects_duplicate_identifiers() {
        for resources in [format!("{CONTEXT}{CONTEXT}"), format!("{UNIT}{UNIT}")] {
            let html = document(&format!(
                "<ix:header><ix:resources>{resources}</ix:resources></ix:header>"
            ));
            assert!(matches!(
                read(html.as_bytes()),
                Err(Error::DuplicateId { .. })
            ));
        }
    }

    #[test]
    fn enforces_context_and_unit_limits() {
        let html = document(&format!(
            "<ix:header><ix:resources>{CONTEXT}{UNIT}</ix:resources></ix:header>"
        ));
        for (limits, limit) in [
            (
                Limits {
                    max_contexts: 0,
                    ..Limits::default()
                },
                Limit::Contexts,
            ),
            (
                Limits {
                    max_units: 0,
                    ..Limits::default()
                },
                Limit::Units,
            ),
        ] {
            assert!(matches!(
                read_with_limits(html.as_bytes(), limits),
                Err(Error::LimitExceeded { limit: actual, .. }) if actual == limit
            ));
        }
    }

    #[test]
    fn requires_schema_ref_href() {
        let html =
            document("<ix:header><ix:references><link:schemaRef/></ix:references></ix:header>");
        assert!(matches!(
            read(html.as_bytes()),
            Err(Error::MissingAttribute {
                element: "link:schemaRef",
                attribute: "href",
                ..
            })
        ));
    }

    #[test]
    fn rejects_html_entities_that_are_not_xml() {
        let html = document("<ix:header/>").replace("&#160;", "&nbsp;");
        assert!(matches!(read(html.as_bytes()), Err(Error::Xml { .. })));
    }

    #[test]
    fn facts_record_their_source() {
        let html = document(&format!(
            r#"<ix:header><ix:resources>{CONTEXT}{UNIT}</ix:resources></ix:header>
            <p><ix:nonFraction name="dei:N" contextRef="c-1" unitRef="usd" decimals="0" scale="3">1.5</ix:nonFraction>
            <ix:nonNumeric name="dei:T" contextRef="c-1">plain</ix:nonNumeric></p>"#
        ));
        let report = read(html.as_bytes()).unwrap();
        let sources: Vec<_> = report
            .facts
            .iter()
            .map(|fact| fact.inline.clone().unwrap())
            .collect();
        for source in &sources {
            let offset = usize::try_from(source.offset).unwrap();
            assert!(html.get(offset..).unwrap().starts_with("<ix:non"));
        }
        assert_eq!(
            sources
                .iter()
                .map(|source| source.displayed.as_deref())
                .collect::<Vec<_>>(),
            [Some("1.5"), None]
        );
    }

    fn targeted_document() -> String {
        document(&format!(
            r#"<ix:header>
            <ix:references><link:schemaRef xlink:type="simple" xlink:href="main.xsd"/></ix:references>
            <ix:references target="notes"><link:schemaRef xlink:type="simple" xlink:href="notes.xsd"/></ix:references>
            <ix:resources>{CONTEXT}</ix:resources></ix:header>
            <ix:nonNumeric name="dei:A" contextRef="c-1">a</ix:nonNumeric>
            <ix:nonNumeric name="dei:B" contextRef="c-1" target=" notes ">b</ix:nonNumeric>
            <ix:nonNumeric name="dei:C" contextRef="c-1" target="notes">c</ix:nonNumeric>
            <ix:nonNumeric name="dei:D" contextRef="c-1" target="other">d</ix:nonNumeric>"#
        ))
    }

    fn local_names(report: &Report) -> Vec<&str> {
        report
            .facts
            .iter()
            .map(|fact| fact.concept.local_name())
            .collect()
    }

    #[test]
    fn reads_the_default_target_document() {
        let report = read(targeted_document().as_bytes()).unwrap();
        assert_eq!(local_names(&report), ["A"]);
        assert_eq!(report.schema_refs, ["main.xsd"]);
        assert_eq!(
            report.warnings,
            [
                Warning::OtherTarget {
                    target: Some("notes".to_owned()),
                    facts: 2
                },
                Warning::OtherTarget {
                    target: Some("other".to_owned()),
                    facts: 1
                },
            ]
        );
    }

    #[test]
    fn reads_a_named_target_document() {
        let report = Reader::default()
            .with_target("notes")
            .read(targeted_document().as_bytes())
            .unwrap();
        assert_eq!(local_names(&report), ["B", "C"]);
        assert_eq!(report.schema_refs, ["notes.xsd"]);
        assert_eq!(
            report.warnings,
            [
                Warning::OtherTarget {
                    target: None,
                    facts: 1
                },
                Warning::OtherTarget {
                    target: Some("other".to_owned()),
                    facts: 1
                },
            ]
        );
    }

    #[test]
    fn facts_of_other_targets_are_still_checked() {
        let html = document(&format!(
            r#"<ix:header><ix:resources>{CONTEXT}</ix:resources></ix:header>
            <ix:nonNumeric name="dei:A" contextRef="missing" target="notes">a</ix:nonNumeric>"#
        ));
        assert!(matches!(
            read(html.as_bytes()),
            Err(Error::UnknownContext { .. })
        ));
    }

    #[test]
    fn documents_without_header_have_no_facts_and_findings_for_each_part() {
        let report = read(document("").as_bytes()).unwrap();
        assert_eq!(report.facts, []);
        assert_eq!(
            rules(&report),
            [
                Rule::HeaderAbsent,
                Rule::ReferencesAbsent,
                Rule::ResourcesAbsent
            ]
        );
    }
}
