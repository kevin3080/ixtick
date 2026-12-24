//! Loads the taxonomy of a report: the schemas and linkbases it discovers from the
//! report's schema references, as XBRL 2.1 §3 defines discovery.
//!
//! The core never reads files or the network. Documents come from a
//! [`DocumentSource`], which decides what it supplies: a folder with a filing, a
//! [`TaxonomyPackage`], or documents held in memory; a slice of sources asks each in
//! turn. A document no source supplies is listed as missing, so a filing can be
//! checked against its own files while the standard taxonomies it imports are left
//! out.

mod json;
mod linkbase;
mod package;
mod references;
mod report_package;
mod rewrites;
mod schema;

use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    rc::Rc,
    sync::Arc,
};

use quick_xml::events::Event;
use rust_decimal::Decimal;
use url::Url;

use crate::{
    error::{Error, Result},
    limits::{Limit, Limits},
    model::{ConceptArc, Finding, Label, QName, Rule, Taxonomy},
    xml::{
        Document as XmlDocument, XmlReader,
        names::{link, xs},
    },
};
use linkbase::{
    LabelArc, LabelResource, Linkbase, PendingArc, PendingLabel, Resource, Target, shorthand,
};
pub use package::{EntryPoint, Layout, Metadata, TaxonomyPackage};
use references::{References, split};
pub use report_package::{PackagedReport, ReportFormat, ReportPackage, ReportPackageKind};
use schema::Schema;

/// The URL of the document `href` names, resolved against `base` and normalized as
/// the loader normalizes every URL it reads: without its query or fragment.
pub(crate) fn document_url(base: &Url, href: &str) -> Option<Url> {
    references::document_url(base, split(href).0)
}

/// `url`, an absolute URL, normalized as [`document_url`] normalizes the URLs it
/// resolves.
pub(crate) fn normalized_url(url: &str) -> Option<Url> {
    document_url(&Url::parse(url).ok()?, "")
}

/// Schemas of XBRL International specifications that a complete taxonomy may leave
/// out, as no taxonomy package holds them and they declare no concept a fact can
/// report. Each URL is compared exactly, with `http://` and `https://` listed apart.
///
/// Provisional: once ixtick includes the base schemas of XBRL International, these
/// are read like any other document and the list goes away.
const XBRL_INTERNATIONAL_SCHEMAS: [&str; 32] = [
    "http://www.xbrl.org/dtr/type/nonNumeric-2009-12-16.xsd",
    "https://www.xbrl.org/dtr/type/nonNumeric-2009-12-16.xsd",
    "http://www.xbrl.org/dtr/type/numeric-2009-12-16.xsd",
    "https://www.xbrl.org/dtr/type/numeric-2009-12-16.xsd",
    "http://www.xbrl.org/lrr/arcrole/factExplanatory-2009-12-16.xsd",
    "https://www.xbrl.org/lrr/arcrole/factExplanatory-2009-12-16.xsd",
    "http://www.xbrl.org/2003/xbrl-instance-2003-12-31.xsd",
    "https://www.xbrl.org/2003/xbrl-instance-2003-12-31.xsd",
    "http://www.xbrl.org/2003/xbrl-linkbase-2003-12-31.xsd",
    "https://www.xbrl.org/2003/xbrl-linkbase-2003-12-31.xsd",
    "http://www.xbrl.org/2003/xl-2003-12-31.xsd",
    "https://www.xbrl.org/2003/xl-2003-12-31.xsd",
    "http://www.xbrl.org/2003/xlink-2003-12-31.xsd",
    "https://www.xbrl.org/2003/xlink-2003-12-31.xsd",
    "http://www.xbrl.org/2005/xbrldt-2005.xsd",
    "https://www.xbrl.org/2005/xbrldt-2005.xsd",
    "http://www.xbrl.org/2006/xbrldi-2006.xsd",
    "https://www.xbrl.org/2006/xbrldi-2006.xsd",
    "http://www.xbrl.org/2006/ref-2006-02-27.xsd",
    "https://www.xbrl.org/2006/ref-2006-02-27.xsd",
    "http://www.xbrl.org/2020/extensible-enumerations-2.0.xsd",
    "https://www.xbrl.org/2020/extensible-enumerations-2.0.xsd",
    "http://www.xbrl.org/2023/calculation-1.1.xsd",
    "https://www.xbrl.org/2023/calculation-1.1.xsd",
    "http://www.xbrl.org/dtr/type/2024-01-31/types.xsd",
    "https://www.xbrl.org/dtr/type/2024-01-31/types.xsd",
    "http://www.xbrl.org/lrr/arcrole/esma-arcrole-2018-11-21.xsd",
    "https://www.xbrl.org/lrr/arcrole/esma-arcrole-2018-11-21.xsd",
    "http://www.xbrl.org/lrr/role/negated-2009-12-16.xsd",
    "https://www.xbrl.org/lrr/role/negated-2009-12-16.xsd",
    "http://www.xbrl.org/lrr/role/net-2009-12-16.xsd",
    "https://www.xbrl.org/lrr/role/net-2009-12-16.xsd",
];

/// Supplies the documents of a taxonomy, by absolute URL.
///
/// A map from URL to bytes is a source, which suits documents held in memory:
///
/// ```
/// use std::collections::HashMap;
/// use ixtick_core::DocumentSource;
///
/// let source = HashMap::from([("file:///f/a.xsd".to_owned(), b"<schema/>".to_vec())]);
/// assert!(source.document("file:///f/a.xsd").unwrap().is_some());
/// assert!(source.document("https://example.com/b.xsd").unwrap().is_none());
/// ```
pub trait DocumentSource {
    /// The bytes of the document at `url`, or `None` when this source does not
    /// supply it, such as a standard taxonomy on the web.
    ///
    /// # Errors
    ///
    /// Returns a [`SourceError`] when the source should supply the document but
    /// cannot, such as a file of the filing that does not exist.
    fn document(&self, url: &str) -> std::result::Result<Option<Vec<u8>>, SourceError>;
}

impl<S: std::hash::BuildHasher> DocumentSource for HashMap<String, Vec<u8>, S> {
    fn document(&self, url: &str) -> std::result::Result<Option<Vec<u8>>, SourceError> {
        Ok(self.get(url).cloned())
    }
}

/// Sources tried in order: the first that supplies a document, or fails to, answers.
/// A filing's folder goes first, so that its own documents win over packages.
///
/// ```
/// use std::collections::HashMap;
/// use ixtick_core::DocumentSource;
///
/// let filing = HashMap::from([("file:///f/a.xsd".to_owned(), b"filing".to_vec())]);
/// let standard = HashMap::from([
///     ("file:///f/a.xsd".to_owned(), b"other".to_vec()),
///     ("https://example.com/s.xsd".to_owned(), b"standard".to_vec()),
/// ]);
/// let sources: [&dyn DocumentSource; 2] = [&filing, &standard];
/// assert_eq!(sources.document("file:///f/a.xsd").unwrap(), Some(b"filing".to_vec()));
/// assert_eq!(sources.document("https://example.com/s.xsd").unwrap(), Some(b"standard".to_vec()));
/// ```
impl DocumentSource for [&dyn DocumentSource] {
    fn document(&self, url: &str) -> std::result::Result<Option<Vec<u8>>, SourceError> {
        for source in self {
            if let Some(document) = source.document(url)? {
                return Ok(Some(document));
            }
        }
        Ok(None)
    }
}

impl<const N: usize> DocumentSource for [&dyn DocumentSource; N] {
    fn document(&self, url: &str) -> std::result::Result<Option<Vec<u8>>, SourceError> {
        self.as_slice().document(url)
    }
}

/// Why a [`DocumentSource`] cannot supply a document it should.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct SourceError {
    message: String,
}

impl SourceError {
    /// A source error with the given explanation.
    ///
    /// ```
    /// use ixtick_core::SourceError;
    ///
    /// assert_eq!(SourceError::new("not found").to_string(), "not found");
    /// ```
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// Loads taxonomies from a [`DocumentSource`] within [`Limits`].
///
/// ```
/// use std::collections::HashMap;
/// use ixtick_core::TaxonomyLoader;
///
/// let schema = br#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
///     targetNamespace="http://example.com">
///   <xs:element name="Assets" id="ex_Assets"/>
/// </xs:schema>"#;
/// let source = HashMap::from([("file:///f/ex.xsd".to_owned(), schema.to_vec())]);
/// let taxonomy = TaxonomyLoader::new(&source).load(&["ex.xsd".to_owned()], "file:///f/r.htm")?;
/// assert_eq!(taxonomy.concepts[0].name.local_name(), "Assets");
/// # Ok::<(), ixtick_core::Error>(())
/// ```
pub struct TaxonomyLoader<'s, S: ?Sized> {
    source: &'s S,
    limits: Limits,
    complete: bool,
}

impl<'s, S: DocumentSource + ?Sized> TaxonomyLoader<'s, S> {
    /// A loader reading from `source` with the default [`Limits`].
    pub fn new(source: &'s S) -> Self {
        Self {
            source,
            limits: Limits::default(),
            complete: false,
        }
    }

    /// Uses `limits` instead of the defaults.
    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Requires the whole taxonomy, as when the user supplies its packages: each
    /// document the source does not supply is an error finding, but for a few schemas
    /// of XBRL International specifications no package holds. No namespace is then
    /// left out of [`Taxonomy::missing_namespaces`], so every fact whose concept no
    /// schema declares is an error.
    ///
    /// Without it, a document that is not supplied is only listed in
    /// [`Taxonomy::missing`], and the facts of the namespaces such documents may
    /// declare are left unchecked, with a warning: enough to explore a filing, but
    /// not to prove that its concepts exist.
    ///
    /// ```
    /// use std::collections::HashMap;
    /// use ixtick_core::{Rule, TaxonomyLoader};
    ///
    /// let source: HashMap<String, Vec<u8>> = HashMap::new();
    /// let refs = ["ex.xsd".to_owned()];
    /// let taxonomy = TaxonomyLoader::new(&source).complete().load(&refs, "file:///f/r.htm")?;
    /// assert_eq!(taxonomy.findings[0].rule, Rule::TaxonomyDocumentUnreadable);
    /// # Ok::<(), ixtick_core::Error>(())
    /// ```
    #[must_use]
    pub fn complete(mut self) -> Self {
        self.complete = true;
        self
    }

    /// Discovers and reads the taxonomy that `schema_refs` start from, resolved
    /// against `base`, the URL of the report. Documents that cannot be read are
    /// reported as findings and the rest are still read.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidUrl`] when `base` is not an absolute URL, and
    /// [`Error::LimitExceeded`] when the taxonomy or one of its documents exceeds
    /// the limits.
    pub fn load(&self, schema_refs: &[String], base: &str) -> Result<Taxonomy> {
        let base = Url::parse(base).map_err(|_invalid| Error::InvalidUrl {
            url: base.to_owned(),
        })?;
        let mut discovery = Discovery::default();
        for schema_ref in schema_refs {
            if let Some(document) = document_url(&base, schema_ref) {
                discovery.enqueue(document);
            } else {
                let message = format!("{base}: `{schema_ref}` is not a valid reference");
                discovery.find(Rule::TaxonomyDocumentUnreadable, message);
            }
        }
        while let Some(url) = discovery.queue.pop_front() {
            self.limits
                .check(Limit::TaxonomyDocuments, discovery.seen.len())?;
            self.read(&url, &mut discovery)?;
        }
        let mut taxonomy = discovery.finish(&self.limits)?;
        if self.complete {
            require_complete(&mut taxonomy);
        }
        Ok(taxonomy)
    }

    fn read(&self, url: &Url, discovery: &mut Discovery) -> Result<()> {
        let bytes = match self.source.document(url.as_str()) {
            Ok(Some(bytes)) => {
                discovery.bytes = discovery.bytes.saturating_add(bytes.len());
                self.limits.check(Limit::TaxonomyBytes, discovery.bytes)?;
                bytes
            }
            Ok(None) => {
                discovery.taxonomy.missing.push(url.as_str().to_owned());
                return Ok(());
            }
            Err(error) => {
                discovery.find(Rule::TaxonomyDocumentUnreadable, format!("{url}: {error}"));
                return Ok(());
            }
        };
        let document = match XmlDocument::decode(&bytes, &self.limits) {
            Ok(document) => document,
            Err(error @ Error::LimitExceeded { .. }) => return Err(error),
            Err(error) => {
                discovery.find(Rule::TaxonomyDocumentUnreadable, format!("{url}: {error}"));
                return Ok(());
            }
        };
        // A decoded document can be half as large again as its bytes, so the budget is
        // spent on whichever is larger.
        let growth = document.text().len().saturating_sub(bytes.len());
        discovery.bytes = discovery.bytes.saturating_add(growth);
        self.limits.check(Limit::TaxonomyBytes, discovery.bytes)?;
        match self.parse(url, &document) {
            Ok(document) => {
                discovery.taxonomy.documents.push(url.as_str().to_owned());
                discovery.add(url, document, &self.limits)
            }
            Err(error @ Error::LimitExceeded { .. }) => Err(error),
            Err(error) => {
                let error = document.locate(error);
                discovery.find(Rule::TaxonomyDocumentUnreadable, format!("{url}: {error}"));
                Ok(())
            }
        }
    }

    fn parse(&self, base: &Url, document: &XmlDocument<'_>) -> Result<Document> {
        let mut reader = XmlReader::new(document, self.limits)?;
        loop {
            match reader.next()? {
                Event::Start(start) => return read_root(&mut reader, &start, base),
                Event::Eof => return Err(reader.unexpected_eof()),
                _ => {}
            }
        }
    }
}

enum Document {
    Schema(Box<Schema>),
    Linkbase(Box<Linkbase>),
}

fn read_root(
    reader: &mut XmlReader<'_>,
    start: &quick_xml::events::BytesStart<'_>,
    base: &Url,
) -> Result<Document> {
    if reader.element::<xs::Element>(start) == Some(xs::Element::Schema) {
        let schema = schema::read_schema(reader, start, base)?;
        return Ok(Document::Schema(Box::new(schema)));
    }
    if reader.element::<link::Element>(start) == Some(link::Element::Linkbase) {
        let mut linkbase = Linkbase::default();
        linkbase::read_linkbase(reader, base, &mut linkbase)?;
        return Ok(Document::Linkbase(Box::new(linkbase)));
    }
    Err(Error::Xml {
        message: "the document is neither a schema nor a linkbase".to_owned(),
        position: reader.event_start(),
    })
}

/// Turns each document a complete taxonomy lacks into an error finding, and leaves no
/// namespace whose facts go unchecked.
fn require_complete(taxonomy: &mut Taxonomy) {
    let findings = taxonomy
        .missing
        .iter()
        .filter(|url| !XBRL_INTERNATIONAL_SCHEMAS.contains(&url.as_str()))
        .map(|url| {
            let message =
                format!("{url} was not supplied: pass the taxonomy package that holds it");
            Finding::new(Rule::TaxonomyDocumentUnreadable, message, None)
        })
        .collect::<Vec<_>>();
    taxonomy.findings.extend(findings);
    taxonomy.missing_namespaces.clear();
}

#[derive(Default)]
struct Discovery {
    queue: VecDeque<Url>,
    seen: HashSet<String>,
    taxonomy: Taxonomy,
    /// The concept each identifier names, by schema URL.
    ids: HashMap<String, HashMap<String, QName>>,
    /// The namespace of each imported schema, by its URL.
    namespaces: HashMap<Arc<str>, Arc<str>>,
    linkbases: Vec<Linkbase>,
    /// The labels of every linkbase.
    label_resources: Vec<LabelResource>,
    /// The resources with an identifier of each document read, by its URL.
    identified: HashMap<String, HashMap<String, Resource>>,
    relationships: usize,
    /// The bytes of all the documents the source has handed out.
    bytes: usize,
    /// The bytes of what the documents multiply: the relationships of the arcs that make
    /// several, and the URLs of short references.
    multiplied: usize,
    /// Where the `typedDomainRef` of each typed dimension points, by its index in
    /// the concepts of the taxonomy.
    typed_domains: Vec<(usize, Target)>,
}

impl Discovery {
    fn enqueue(&mut self, url: Url) {
        if self.seen.insert(url.as_str().to_owned()) {
            self.queue.push_back(url);
        }
    }

    fn follow(&mut self, references: References, limits: &Limits) -> Result<()> {
        self.multiply(references.multiplied(), limits)?;
        for document in references.into_documents() {
            self.enqueue(document);
        }
        Ok(())
    }

    fn multiply(&mut self, bytes: usize, limits: &Limits) -> Result<()> {
        self.multiplied = self.multiplied.saturating_add(bytes);
        limits.check(Limit::MultipliedBytes, self.multiplied)
    }

    fn find(&mut self, rule: Rule, message: String) {
        self.taxonomy
            .findings
            .push(Finding::new(rule, message, None));
    }

    fn add(&mut self, url: &Url, document: Document, limits: &Limits) -> Result<()> {
        let mut linkbase = match document {
            Document::Schema(schema) => self.add_schema(url, *schema, limits)?,
            Document::Linkbase(linkbase) => *linkbase,
        };
        self.multiply(linkbase.multiplied, limits)?;
        let first = self.label_resources.len();
        self.label_resources.append(&mut linkbase.label_resources);
        for label in &mut linkbase.labels {
            label.resource = label.resource.saturating_add(first);
        }
        let identified = std::mem::take(&mut linkbase.identified).into_iter().map(
            |(id, resource)| match resource {
                Resource::Label(index) => (id, Resource::Label(index.saturating_add(first))),
                Resource::Other => (id, Resource::Other),
            },
        );
        self.identified
            .insert(url.as_str().to_owned(), identified.collect());
        self.relationships = self
            .relationships
            .saturating_add(linkbase.arcs.len())
            .saturating_add(linkbase.labels.len());
        limits.check(Limit::Relationships, self.relationships)?;
        self.follow(std::mem::take(&mut linkbase.references), limits)?;
        self.linkbases.push(linkbase);
        Ok(())
    }

    /// Adds what a schema declares, and returns the linkbases it embeds.
    fn add_schema(&mut self, base: &Url, schema: Schema, limits: &Limits) -> Result<Linkbase> {
        let ids = self.ids.entry(base.as_str().to_owned()).or_default();
        for concept in &schema.concepts {
            if let Some(id) = &concept.id {
                ids.insert(id.clone(), concept.name.clone());
            }
        }
        let first = self.taxonomy.concepts.len();
        self.taxonomy.concepts.extend(schema.concepts);
        let mut documents = References::default();
        for (index, concept) in self.taxonomy.concepts.iter().enumerate().skip(first) {
            let Some(href) = concept.typed_domain_ref.as_deref() else {
                continue;
            };
            let (document, fragment) = split(href);
            if let Some(document) = documents.refer(base, document, limits)? {
                let fragment = fragment.to_owned();
                self.typed_domains
                    .push((index, Target { document, fragment }));
            }
        }
        self.multiply(documents.multiplied(), limits)?;
        self.taxonomy.types.extend(schema.types);
        limits.check(Limit::Concepts, self.taxonomy.concepts.len())?;
        self.taxonomy.role_types.extend(schema.role_types);
        self.taxonomy.arcrole_types.extend(schema.arcrole_types);
        for (document, namespace) in schema.imports {
            self.namespaces.entry(document).or_insert(namespace);
        }
        self.follow(schema.references, limits)?;
        Ok(schema.linkbase)
    }

    /// Resolves the locators of every arc and label, now that every schema is known.
    fn finish(mut self, limits: &Limits) -> Result<Taxonomy> {
        for (index, target) in std::mem::take(&mut self.typed_domains) {
            let element = shorthand(&target.fragment)
                .zip(self.ids.get(&*target.document))
                .and_then(|(id, ids)| ids.get(id))
                .cloned();
            if let Some(concept) = self.taxonomy.concepts.get_mut(index) {
                concept.typed_domain = element;
            }
        }
        let mut resolver = Resolver {
            ids: &self.ids,
            identified: &self.identified,
            namespaces: &self.namespaces,
            by_convention: BTreeSet::new(),
            outside: BTreeSet::new(),
            unresolved: Vec::new(),
            noted_unresolved: HashSet::new(),
        };
        let mut labels = Vec::new();
        for linkbase in std::mem::take(&mut self.linkbases) {
            self.taxonomy.findings.extend(linkbase.findings);
            let mut locators = Locators::new(&linkbase.targets);
            let of_linkbase = linkbase.labels.into_iter();
            labels.extend(
                of_linkbase.filter_map(|label| resolver.concept_label(label, &mut locators)),
            );
            let of_linkbase = linkbase.arcs.into_iter();
            let relationships =
                of_linkbase.filter_map(|arc| resolver.relationship(arc, &mut locators));
            for relationship in relationships {
                match relationship {
                    Relationship::Concepts(arc) => self.taxonomy.arcs.push(*arc),
                    Relationship::Label(label) => labels.push(label),
                }
            }
        }
        self.taxonomy.labels =
            labels_in_effect(&labels, &self.label_resources, self.multiplied, limits)?;
        let findings = resolver.findings();
        self.taxonomy.findings.extend(findings);
        // The listed schemas of XBRL International declare no concept a fact reports
        // and import no other taxonomy, so no fact is left unchecked for them.
        let missing = self
            .taxonomy
            .missing
            .iter()
            .filter(|document| !XBRL_INTERNATIONAL_SCHEMAS.contains(&document.as_str()));
        for document in missing {
            if let Some(namespace) = self.namespaces.get(document.as_str()) {
                self.taxonomy
                    .missing_namespaces
                    .insert(document.clone(), namespace.to_string());
            }
        }
        Ok(self.taxonomy)
    }
}

/// What an arc relates.
enum Relationship {
    Concepts(Box<ConceptArc>),
    Label(ConceptLabel),
}

/// A relationship between a concept and a label.
struct ConceptLabel {
    concept: QName,
    /// The index of the label among all those of the taxonomy.
    resource: usize,
    arc: Rc<LabelArc>,
}

impl ConceptLabel {
    /// What makes two relationships equivalent, so that one can prohibit the other: every
    /// attribute but `use` and `priority` (XBRL 2.1 §3.5.3.9.7.4).
    fn equivalence(&self) -> (&QName, usize, &str, &str, Decimal) {
        let arc = &self.arc;
        (
            &self.concept,
            self.resource,
            &arc.link_role,
            &arc.arcrole,
            arc.order,
        )
    }
}

/// The labels no arc of the same or a higher priority prohibits. One label may be the
/// label of many concepts: each copy of it but the first adds to `multiplied`, the bytes
/// multiplied so far.
fn labels_in_effect(
    labels: &[ConceptLabel],
    resources: &[LabelResource],
    mut multiplied: usize,
    limits: &Limits,
) -> Result<Vec<Label>> {
    let mut prohibited: HashMap<_, i32> = HashMap::new();
    for label in labels.iter().filter(|label| label.arc.prohibited) {
        let priority = prohibited
            .entry(label.equivalence())
            .or_insert(label.arc.priority);
        *priority = label.arc.priority.max(*priority);
    }
    let mut copied = HashSet::new();
    let mut in_effect = Vec::new();
    for label in labels.iter().filter(|label| !label.arc.prohibited) {
        let wins = prohibited
            .get(&label.equivalence())
            .is_none_or(|priority| label.arc.priority > *priority);
        let Some(resource) = resources.get(label.resource).filter(|_| wins) else {
            continue;
        };
        if !copied.insert(label.resource) {
            multiplied = multiplied
                .saturating_add(resource.text.len())
                .saturating_add(resource.role.len());
            limits.check(Limit::MultipliedBytes, multiplied)?;
        }
        in_effect.push(Label {
            concept: label.concept.clone(),
            role: resource.role.clone(),
            language: resource.language.clone(),
            text: resource.text.clone(),
        });
    }
    Ok(in_effect)
}

/// The locators of a linkbase, with the names of the concepts resolved so far.
struct Locators<'l> {
    targets: &'l [Target],
    names: HashMap<usize, Option<QName>>,
}

impl<'l> Locators<'l> {
    fn new(targets: &'l [Target]) -> Self {
        Self {
            targets,
            names: HashMap::new(),
        }
    }
}

/// Resolves locators to concept names: by the identifiers of a schema that was read,
/// or, for a schema that was not supplied, by the `prefix_name` convention of
/// concept identifiers that the major taxonomies follow, with its namespace taken
/// from the import that refers to it.
struct Resolver<'d> {
    ids: &'d HashMap<String, HashMap<String, QName>>,
    identified: &'d HashMap<String, HashMap<String, Resource>>,
    namespaces: &'d HashMap<Arc<str>, Arc<str>>,
    by_convention: BTreeSet<Arc<str>>,
    outside: BTreeSet<Arc<str>>,
    unresolved: Vec<Target>,
    noted_unresolved: HashSet<Target>,
}

impl Resolver<'_> {
    /// The resource with an identifier `target` points to, if it points to one.
    fn resource(&self, target: &Target) -> Option<Resource> {
        let identified = self.identified.get(&*target.document)?;
        identified.get(shorthand(&target.fragment)?).copied()
    }

    /// The concept a locator points to, resolved once: thousands of arcs may name one.
    fn resolve_locator(&mut self, locator: usize, locators: &mut Locators<'_>) -> Option<QName> {
        let target = locators.targets.get(locator)?;
        let name = locators.names.entry(locator);
        name.or_insert_with(|| self.resolve(target)).clone()
    }

    fn concept_label(
        &mut self,
        label: PendingLabel,
        locators: &mut Locators<'_>,
    ) -> Option<ConceptLabel> {
        Some(ConceptLabel {
            concept: self.resolve_locator(label.concept, locators)?,
            resource: label.resource,
            arc: label.arc,
        })
    }

    /// What an arc between two locators relates, once both are resolved.
    fn relationship(
        &mut self,
        arc: PendingArc,
        locators: &mut Locators<'_>,
    ) -> Option<Relationship> {
        let from = self.resolve_locator(arc.from, locators)?;
        if let Some(Resource::Label(resource)) = self.resource(locators.targets.get(arc.to)?) {
            return Some(Relationship::Label(ConceptLabel {
                concept: from,
                resource,
                arc: Rc::new(LabelArc {
                    link_role: arc.link_role,
                    arcrole: arc.arcrole,
                    order: arc.order,
                    priority: arc.priority,
                    prohibited: arc.prohibited,
                }),
            }));
        }
        Some(Relationship::Concepts(Box::new(ConceptArc {
            from,
            to: self.resolve_locator(arc.to, locators)?,
            link_role: arc.link_role,
            arcrole: arc.arcrole,
            order: arc.order,
            weight: arc.weight,
            priority: arc.priority,
            prohibited: arc.prohibited,
            preferred_label: arc.preferred_label,
            dimensional: arc.dimensional,
        })))
    }

    fn resolve(&mut self, target: &Target) -> Option<QName> {
        if self.resource(target).is_some() {
            return None;
        }
        let id = shorthand(&target.fragment);
        if let Some(ids) = self.ids.get(&*target.document) {
            let name = id.and_then(|id| ids.get(id)).cloned();
            if name.is_none() && self.noted_unresolved.insert(target.clone()) {
                self.unresolved.push(target.clone());
            }
            return name;
        }
        let by_convention = self
            .namespaces
            .get(&target.document)
            .zip(id.and_then(|id| id.split_once('_')))
            .map(|(namespace, (prefix, local_name))| {
                QName::new(Arc::clone(namespace), local_name).with_prefix(prefix)
            });
        let noted = if by_convention.is_some() {
            &mut self.by_convention
        } else {
            &mut self.outside
        };
        if !noted.contains(&target.document) {
            noted.insert(target.document.clone());
        }
        by_convention
    }

    fn findings(self) -> Vec<Finding> {
        let identified = self.identified;
        let unresolved = self.unresolved.into_iter().map(|target| {
            let message = format!(
                "{}#{} does not point to an element of the schema",
                target.document, target.fragment
            );
            Finding::new(Rule::UnresolvedLocator, message, None)
        });
        let by_convention = self.by_convention.into_iter().map(|document| {
            let message = format!(
                "{document} was not supplied: its concepts were identified by the \
                 prefix_name convention of their identifiers"
            );
            Finding::new(Rule::ConceptsResolvedByConvention, message, None)
        });
        let outside = self.outside.into_iter().map(|document| {
            let message = if identified.contains_key(&*document) {
                format!("{document} is a linkbase without some of the elements locators point to")
            } else {
                format!(
                    "{document} was not supplied and no schema imports it: its concepts are unknown"
                )
            };
            Finding::new(Rule::LocatorOutsideTaxonomy, message, None)
        });
        unresolved.chain(by_convention).chain(outside).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use rust_decimal::Decimal;

    use super::*;
    use crate::model::{Balance, ContextElement, DimensionalAttributes, PeriodType, Severity};

    const BASE: &str = "file:///filing/r.htm";
    const EX: &str = "http://example.com/ex";
    const GAAP_XSD: &str = "https://xbrl.fasb.org/us-gaap/2026/elts/us-gaap-2026.xsd";

    fn schema(body: &str) -> String {
        format!(
            r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
                xmlns:link="http://www.xbrl.org/2003/linkbase"
                xmlns:xlink="http://www.w3.org/1999/xlink"
                xmlns:xbrli="http://www.xbrl.org/2003/instance"
                xmlns:ex="{EX}" targetNamespace="{EX}">
              <xs:import namespace="http://fasb.org/us-gaap/2026" schemaLocation="{GAAP_XSD}"/>
              {body}
            </xs:schema>"#
        )
    }

    fn linkbase(body: &str) -> String {
        format!(
            r#"<link:linkbase xmlns:link="http://www.xbrl.org/2003/linkbase"
                xmlns:xlink="http://www.w3.org/1999/xlink"
                xmlns:xml="http://www.w3.org/XML/1998/namespace">{body}</link:linkbase>"#
        )
    }

    fn appinfo(content: &str) -> String {
        format!("<xs:annotation><xs:appinfo>{content}</xs:appinfo></xs:annotation>")
    }

    fn linkbase_ref(href: &str) -> String {
        format!(r#"<link:linkbaseRef xlink:type="simple" xlink:href="{href}"/>"#)
    }

    const CONCEPTS: &str = r#"
        <xs:element name="Assets" id="ex_Assets" type="xbrli:monetaryItemType"
            substitutionGroup="xbrli:item" xbrli:periodType="instant" xbrli:balance="debit"
            nillable="true"/>
        <xs:element name="Cash" id="ex_Cash" abstract="1" xbrli:periodType="duration"
            xbrli:balance="credit"/>
        <xs:element name="Odd" xbrli:periodType="sometimes" xbrli:balance="none"/>"#;

    fn source(documents: &[(&str, &str)]) -> HashMap<String, Vec<u8>> {
        documents
            .iter()
            .map(|(name, content)| {
                (
                    format!("file:///filing/{name}"),
                    content.as_bytes().to_vec(),
                )
            })
            .collect()
    }

    fn load(documents: &[(&str, &str)]) -> Taxonomy {
        load_with(documents, Limits::default()).unwrap()
    }

    fn load_with(documents: &[(&str, &str)], limits: Limits) -> Result<Taxonomy> {
        TaxonomyLoader::new(&source(documents))
            .with_limits(limits)
            .load(&["ex.xsd".to_owned()], BASE)
    }

    fn rules(taxonomy: &Taxonomy) -> Vec<Rule> {
        taxonomy
            .findings
            .iter()
            .map(|finding| finding.rule)
            .collect()
    }

    fn ex(local_name: &str) -> QName {
        QName::new(EX, local_name)
    }

    fn gaap(local_name: &str) -> QName {
        QName::new("http://fasb.org/us-gaap/2026", local_name)
    }

    fn calculation(arcs: &str) -> String {
        linkbase(&format!(
            r#"<link:roleRef roleURI="urn:r" xlink:type="simple" xlink:href="ex.xsd#r"/>
            <link:calculationLink xlink:type="extended" xlink:role="urn:r">
              <link:loc xlink:type="locator" xlink:href="ex.xsd#ex_Assets" xlink:label="assets"/>
              <link:loc xlink:type="locator" xlink:href="ex.xsd#element(ex_Cash)" xlink:label="cash"/>
              <link:loc xlink:type="locator" xlink:href="{GAAP_XSD}#us-gaap_Liabilities" xlink:label="liabilities"/>
              {arcs}
            </link:calculationLink>"#
        ))
    }

    #[test]
    fn schemas_declare_concepts_and_roles() {
        let roles = appinfo(
            r#"<link:roleType roleURI=" urn:r " id="r">
                 <link:definition> Balance sheet </link:definition>
                 <link:usedOn>link:calculationLink</link:usedOn>
               </link:roleType>
               <link:arcroleType arcroleURI="urn:a" cyclesAllowed="none"/>
               <link:other/>"#,
        );
        let taxonomy = load(&[(
            "ex.xsd",
            &schema(&format!("{CONCEPTS}{roles}<xs:complexType/>")),
        )]);
        assert_eq!(taxonomy.findings, []);
        assert_eq!(taxonomy.documents, ["file:///filing/ex.xsd"]);
        assert_eq!(taxonomy.missing, [GAAP_XSD]);
        assert_eq!(
            taxonomy.missing_namespaces,
            BTreeMap::from([(
                GAAP_XSD.to_owned(),
                "http://fasb.org/us-gaap/2026".to_owned()
            )])
        );
        let assets = taxonomy.concept(&ex("Assets")).unwrap();
        assert_eq!(assets.id.as_deref(), Some("ex_Assets"));
        assert_eq!(
            assets.data_type,
            Some(QName::new(
                "http://www.xbrl.org/2003/instance",
                "monetaryItemType"
            ))
        );
        assert_eq!(
            assets.substitution_group,
            Some(QName::new("http://www.xbrl.org/2003/instance", "item"))
        );
        assert_eq!(
            (
                assets.period_type,
                assets.balance,
                assets.is_abstract,
                assets.nillable
            ),
            (Some(PeriodType::Instant), Some(Balance::Debit), false, true)
        );
        let cash = taxonomy.concept(&ex("Cash")).unwrap();
        assert_eq!(
            (
                cash.period_type,
                cash.balance,
                cash.is_abstract,
                cash.nillable
            ),
            (
                Some(PeriodType::Duration),
                Some(Balance::Credit),
                true,
                false
            )
        );
        let odd = taxonomy.concept(&ex("Odd")).unwrap();
        assert_eq!(
            (odd.period_type, odd.balance, odd.data_type.as_ref()),
            (None, None, None)
        );
        let role = taxonomy.role_types.first().unwrap();
        assert_eq!(role.uri, "urn:r");
        assert_eq!(role.definition.as_deref(), Some("Balance sheet"));
        assert_eq!(
            role.used_on,
            [QName::new(
                "http://www.xbrl.org/2003/linkbase",
                "calculationLink"
            )]
        );
        assert_eq!(taxonomy.arcrole_types.first().unwrap().uri, "urn:a");
    }

    #[test]
    fn schemas_define_types_from_the_base_of_their_derivation() {
        let types = r#"
            <xs:simpleType name="Code"><xs:restriction base="xs:token"/></xs:simpleType>
            <xs:complexType name="Money">
              <xs:simpleContent><xs:restriction base="xbrli:monetaryItemType">
                <xs:attribute name="note"><xs:simpleType>
                  <xs:restriction base="xs:string"/>
                </xs:simpleType></xs:attribute>
              </xs:restriction></xs:simpleContent>
            </xs:complexType>
            <xs:complexType name="Wide"><xs:complexContent>
              <xs:extension base="ex:Money"/>
            </xs:complexContent></xs:complexType>
            <xs:simpleType name="Codes"><xs:list>
              <xs:simpleType><xs:restriction base="xs:token"/></xs:simpleType>
            </xs:list></xs:simpleType>
            <xs:complexType><xs:simpleContent><xs:restriction base="xs:string"/></xs:simpleContent></xs:complexType>"#;
        let taxonomy = load(&[("ex.xsd", &schema(types))]);
        let types: Vec<(&QName, Option<&QName>)> = taxonomy
            .types
            .iter()
            .map(|definition| (&definition.name, definition.base.as_ref()))
            .collect();
        let token = QName::new("http://www.w3.org/2001/XMLSchema", "token");
        let monetary = QName::new("http://www.xbrl.org/2003/instance", "monetaryItemType");
        let expected = [
            (&ex("Code"), Some(&token)),
            (&ex("Money"), Some(&monetary)),
            (&ex("Wide"), Some(&ex("Money"))),
            (&ex("Codes"), None),
        ];
        assert_eq!(types, expected);
        let derivations = taxonomy.derivations();
        assert!(derivations.of(&ex("Wide")).unwrap().is_monetary());
        assert!(!derivations.of(&ex("Code")).unwrap().is_numeric());
    }

    #[test]
    fn arcs_join_concepts_from_read_and_imported_schemas() {
        let arcs = r#"
            <link:calculationArc xlink:type="arc" xlink:arcrole="http://www.xbrl.org/2003/arcrole/summation-item"
                xlink:from="assets" xlink:to="cash" order="2" weight="-1.0" priority="3" use="prohibited"/>
            <link:calculationArc xlink:type="arc" xlink:arcrole="urn:a" xlink:from="assets" xlink:to="liabilities"
                preferredLabel="urn:l"/>
            <link:calculationArc xlink:type="arc" xlink:arcrole="urn:a" xlink:from="nothing" xlink:to="cash"/>
            <link:documentation xlink:type="title"/>"#;
        let taxonomy = load(&[
            (
                "ex.xsd",
                &schema(&format!(
                    "{CONCEPTS}{}",
                    appinfo(&linkbase_ref("ex_cal.xml"))
                )),
            ),
            ("ex_cal.xml", &calculation(arcs)),
        ]);
        assert_eq!(rules(&taxonomy), [Rule::ConceptsResolvedByConvention]);
        let message = &taxonomy.findings.first().unwrap().message;
        assert!(message.starts_with(GAAP_XSD), "{message}");
        let first = taxonomy.arcs.first().unwrap();
        assert_eq!(&*first.link_role, "urn:r");
        assert_eq!(first.arcrole, ConceptArc::SUMMATION_ITEM);
        assert_eq!((&first.from, &first.to), (&ex("Assets"), &ex("Cash")));
        assert_eq!(
            (first.order, first.weight, first.priority, first.prohibited),
            (Decimal::TWO, Some(Decimal::NEGATIVE_ONE), 3, true)
        );
        let second = taxonomy.arcs.get(1).unwrap();
        assert_eq!(second.to, gaap("Liabilities"));
        assert_eq!(second.to.prefix(), Some("us-gaap"));
        assert_eq!(
            (
                second.order,
                second.weight,
                second.priority,
                second.prohibited
            ),
            (Decimal::ONE, None, 0, false)
        );
        assert_eq!(second.preferred_label.as_deref(), Some("urn:l"));
        assert_eq!(taxonomy.arcs.len(), 2);
    }

    #[test]
    fn labels_attach_text_to_concepts() {
        let labels = linkbase(&format!(
            r#"<link:labelLink xlink:type="extended" xlink:role="http://www.xbrl.org/2003/role/link">
              <link:loc xlink:type="locator" xlink:href="ex.xsd#ex_Assets" xlink:label="a"/>
              <link:loc xlink:type="locator" xlink:href="{GAAP_XSD}#us-gaap_Liabilities" xlink:label="l"/>
              <link:label xlink:type="resource" xlink:label="a_lbl" xml:lang="en-US">Total <b>assets</b></link:label>
              <link:label xlink:type="resource" xlink:label="a_lbl" xml:lang="es" xlink:role="urn:terse">Activos</link:label>
              <link:label xlink:type="resource" xlink:label="l_lbl">Liabilities</link:label>
              <link:reference xlink:type="resource" xlink:label="a_ref"><x>1</x></link:reference>
              <link:labelArc xlink:type="arc" xlink:from="a" xlink:to="a_lbl"/>
              <link:labelArc xlink:type="arc" xlink:from="l" xlink:to="l_lbl"/>
              <link:referenceArc xlink:type="arc" xlink:from="a" xlink:to="a_ref"/>
              <link:labelArc xlink:type="arc" xlink:from="a_lbl" xlink:to="l"/>
            </link:labelLink>"#
        ));
        let taxonomy = load(&[
            (
                "ex.xsd",
                &schema(&format!(
                    "{CONCEPTS}{}",
                    appinfo(&linkbase_ref("ex_lab.xml"))
                )),
            ),
            ("ex_lab.xml", &labels),
        ]);
        let assets = ex("Assets");
        let texts: Vec<(&str, Option<&str>, &str)> = taxonomy
            .labels_of(&assets)
            .map(|label| {
                (
                    label.role.as_str(),
                    label.language.as_deref(),
                    label.text.as_str(),
                )
            })
            .collect();
        assert_eq!(
            texts,
            [
                (Label::STANDARD_ROLE, Some("en-US"), "Total assets"),
                ("urn:terse", Some("es"), "Activos"),
            ]
        );
        let liabilities = gaap("Liabilities");
        assert_eq!(taxonomy.labels_of(&liabilities).count(), 1);
        assert_eq!(taxonomy.labels.len(), 3);
    }

    #[test]
    fn linkbases_embedded_in_a_schema_are_read() {
        let embedded = appinfo(&calculation(
            r#"<link:calculationArc xlink:type="arc" xlink:arcrole="urn:a" xlink:from="assets" xlink:to="cash"/>"#,
        ));
        let taxonomy = load(&[("ex.xsd", &schema(&format!("{CONCEPTS}{embedded}")))]);
        assert_eq!(taxonomy.arcs.len(), 1);
        assert_eq!(taxonomy.documents.len(), 1);
    }

    #[test]
    fn definition_arcs_keep_their_dimensional_attributes() {
        let arcs = r#"
            <link:calculationArc xlink:type="arc" xlink:arcrole="http://xbrl.org/int/dim/arcrole/all"
              xlink:from="assets" xlink:to="cash" xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
              xbrldt:closed="1" xbrldt:contextElement="scenario" xbrldt:targetRole=" urn:t "/>
            <link:calculationArc xlink:type="arc" xlink:arcrole="urn:a" xlink:from="cash"
              xlink:to="assets" xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
              xbrldt:usable="no" xbrldt:closed="false" xbrldt:contextElement="entity"/>"#;
        let axis = r#"<xs:element name="Axis" xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
            xbrldt:typedDomainRef="ex.xsd#Id"/>"#;
        let embedded = appinfo(&calculation(arcs));
        let taxonomy = load(&[("ex.xsd", &schema(&format!("{CONCEPTS}{axis}{embedded}")))]);
        let attributes: Vec<&DimensionalAttributes> =
            taxonomy.arcs.iter().map(|arc| &arc.dimensional).collect();
        let all = DimensionalAttributes {
            target_role: Some("urn:t".to_owned()),
            closed: Some(true),
            context_element: Some(ContextElement::Scenario),
            usable: None,
        };
        let other = DimensionalAttributes {
            target_role: None,
            closed: Some(false),
            context_element: None,
            usable: Some(false),
        };
        assert_eq!(attributes, [&all, &other]);
        let axis = taxonomy.concept(&ex("Axis")).unwrap();
        assert_eq!(axis.typed_domain_ref.as_deref(), Some("ex.xsd#Id"));
    }

    #[test]
    fn typed_domains_point_to_the_element_their_reference_names() {
        let axes = r##"
            <xs:element name="ProductId" id="ex_ProductId"/>
            <xs:element name="Axis" xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
                xbrldt:typedDomainRef="#ex_ProductId"/>
            <xs:element name="Outside" xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
                xbrldt:typedDomainRef="other.xsd#ex_ProductId"/>"##;
        let taxonomy = load(&[("ex.xsd", &schema(axes))]);
        let typed_domain = |name| taxonomy.concept(&ex(name)).unwrap().typed_domain.clone();
        assert_eq!(typed_domain("Axis"), Some(ex("ProductId")));
        assert_eq!(typed_domain("Outside"), None);
        assert_eq!(typed_domain("ProductId"), None);
    }

    #[test]
    fn target_roles_other_than_the_standard_ones_need_a_role_ref() {
        let arcs = r#"
            <link:calculationArc xlink:type="arc" xlink:arcrole="urn:a" xlink:from="assets"
              xlink:to="cash" xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
              xbrldt:targetRole="urn:r"/>
            <link:calculationArc xlink:type="arc" xlink:arcrole="urn:b" xlink:from="assets"
              xlink:to="cash" xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
              xbrldt:targetRole="http://www.xbrl.org/2003/role/link"/>
            <link:calculationArc xlink:type="arc" xlink:arcrole="urn:c" xlink:from="assets"
              xlink:to="cash" xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
              xbrldt:targetRole="urn:unreferenced"/>
            <link:calculationArc xlink:type="arc" xlink:arcrole="urn:d" xlink:from="cash"
              xlink:to="assets" xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
              xbrldt:targetRole="urn:unreferenced"/>"#;
        let embedded = appinfo(&calculation(arcs));
        let taxonomy = load(&[("ex.xsd", &schema(&format!("{CONCEPTS}{embedded}")))]);
        assert_eq!(rules(&taxonomy), [Rule::TargetRoleNotResolved]);
        assert!(
            taxonomy
                .findings
                .first()
                .unwrap()
                .message
                .contains("urn:unreferenced")
        );
    }

    #[test]
    fn discovery_follows_includes_and_references_once() {
        let main = schema(&format!(
            r#"<xs:include schemaLocation="part.xsd"/>{}"#,
            appinfo(&format!(
                "{}{}{}",
                linkbase_ref("ex_cal.xml"),
                linkbase_ref("ex_cal.xml"),
                linkbase_ref("ex_cal.xml?v=2")
            ))
        ));
        let part = schema(CONCEPTS);
        let cal = calculation(
            r#"<link:calculationArc xlink:type="arc" xlink:arcrole="urn:a" xlink:from="assets" xlink:to="cash"/>"#,
        )
        .replace("ex.xsd#", "part.xsd?v=2#");
        let taxonomy = load(&[("ex.xsd", &main), ("part.xsd", &part), ("ex_cal.xml", &cal)]);
        assert_eq!(
            taxonomy.documents,
            [
                "file:///filing/ex.xsd",
                "file:///filing/part.xsd",
                "file:///filing/ex_cal.xml"
            ]
        );
        assert_eq!(taxonomy.arcs.len(), 1);
        assert_eq!(taxonomy.missing, [GAAP_XSD]);
    }

    #[test]
    fn unreadable_documents_are_findings() {
        let broken = load(&[("ex.xsd", "<xs:schema")]);
        assert_eq!(rules(&broken), [Rule::TaxonomyDocumentUnreadable]);
        assert_eq!(broken.documents, Vec::<String>::new());
        let other = load(&[("ex.xsd", "<html/>")]);
        assert_eq!(rules(&other), [Rule::TaxonomyDocumentUnreadable]);
        let empty = load(&[("ex.xsd", "<?xml version=\"1.0\"?>")]);
        assert_eq!(rules(&empty), [Rule::TaxonomyDocumentUnreadable]);
        let bad_order = calculation(
            r#"<link:calculationArc xlink:type="arc" xlink:from="assets" xlink:to="cash" order="x"/>"#,
        );
        let bad_priority = bad_order.replace(r#"order="x""#, r#"priority="x""#);
        for linkbase in [bad_order, bad_priority] {
            let taxonomy = load(&[
                ("ex.xsd", &schema(&appinfo(&linkbase_ref("ex_cal.xml")))),
                ("ex_cal.xml", &linkbase),
            ]);
            assert_eq!(rules(&taxonomy), [Rule::TaxonomyDocumentUnreadable]);
        }
        let truncated = schema(&appinfo(&linkbase_ref("ex_cal.xml")));
        let taxonomy = load(&[
            ("ex.xsd", &truncated),
            (
                "ex_cal.xml",
                "<link:linkbase xmlns:link=\"http://www.xbrl.org/2003/linkbase\">",
            ),
        ]);
        assert_eq!(rules(&taxonomy), [Rule::TaxonomyDocumentUnreadable]);
    }

    #[test]
    fn incomplete_references_are_skipped() {
        let main = schema(&format!(
            r#"<xs:import namespace="urn:no-location"/>
               <xs:import schemaLocation="no-namespace.xsd"/>
               <xs:include/>
               {CONCEPTS}
               {}"#,
            appinfo(
                r#"<link:linkbaseRef xlink:type="simple"/>
                   <link:roleType roleURI="urn:r"><link:other/></link:roleType>
                   <link:linkbaseRef xlink:type="simple" xlink:href="ex_cal.xml"/>"#
            )
        ));
        let cal = calculation(
            r#"<link:loc xlink:type="locator" xlink:href="./ex.xsd#ex_Cash" xlink:label="cash"/>
               <link:calculationArc xlink:type="arc" xlink:from="assets" xlink:to="cash"/>"#,
        )
        .replace(
            "<link:roleRef",
            r#"<link:arcroleRef xlink:type="simple"/><link:other/><link:roleRef"#,
        );
        let taxonomy = load(&[("ex.xsd", &main), ("ex_cal.xml", &cal)]);
        assert_eq!(taxonomy.findings, []);
        // Both locators named `cash` point to one concept, so they make one relationship.
        assert_eq!(taxonomy.arcs.len(), 1);
        assert_eq!(
            taxonomy.missing,
            [GAAP_XSD, "file:///filing/no-namespace.xsd"]
        );
    }

    #[test]
    fn truncated_documents_are_findings() {
        let unfinished = [
            schema("").replace("</xs:schema>", ""),
            schema("<xs:annotation><xs:appinfo>").replace("</xs:schema>", ""),
            schema(r#"<xs:annotation><xs:appinfo><link:roleType roleURI="urn:r">"#)
                .replace("</xs:schema>", ""),
        ];
        for document in &unfinished {
            assert_eq!(
                rules(&load(&[("ex.xsd", document)])),
                [Rule::TaxonomyDocumentUnreadable]
            );
        }
        let open_link = calculation("").replace("</link:calculationLink></link:linkbase>", "");
        let taxonomy = load(&[
            ("ex.xsd", &schema(&appinfo(&linkbase_ref("ex_cal.xml")))),
            ("ex_cal.xml", &open_link),
        ]);
        assert_eq!(rules(&taxonomy), [Rule::TaxonomyDocumentUnreadable]);
    }

    struct Failing;

    impl DocumentSource for Failing {
        fn document(&self, url: &str) -> std::result::Result<Option<Vec<u8>>, SourceError> {
            Err(SourceError::new(format!("cannot read {url}")))
        }
    }

    #[test]
    fn source_errors_are_findings() {
        let taxonomy = TaxonomyLoader::new(&Failing)
            .load(&["ex.xsd".to_owned()], BASE)
            .unwrap();
        assert_eq!(rules(&taxonomy), [Rule::TaxonomyDocumentUnreadable]);
        assert_eq!(
            taxonomy.findings.first().unwrap().severity(),
            Severity::Error
        );
    }

    #[test]
    fn locators_that_lead_nowhere_are_findings() {
        let arcs = r#"
            <link:loc xlink:type="locator" xlink:href="ex.xsd#ex_Missing" xlink:label="missing"/>
            <link:loc xlink:type="locator" xlink:href="ex.xsd#ex_Missing" xlink:label="missing"/>
            <link:loc xlink:type="locator" xlink:href="ex.xsd" xlink:label="whole"/>
            <link:loc xlink:type="locator" xlink:href="other.xsd#ex_Assets" xlink:label="other"/>
            <link:loc xlink:type="locator" xlink:href="other.xsd#ex_Cash" xlink:label="other"/>
            <link:loc xlink:type="locator" xlink:href="{GAAP_XSD}#Liabilities" xlink:label="plain"/>
            <link:loc xlink:type="locator" xlink:href="http://[bad" xlink:label="bad"/>
            <link:calculationArc xlink:type="arc" xlink:from="assets" xlink:to="missing"/>
            <link:calculationArc xlink:type="arc" xlink:from="assets" xlink:to="whole"/>
            <link:calculationArc xlink:type="arc" xlink:from="assets" xlink:to="other"/>
            <link:calculationArc xlink:type="arc" xlink:from="assets" xlink:to="plain"/>
            <link:calculationArc xlink:type="arc" xlink:from="assets" xlink:to="bad"/>"#
            .replace("{GAAP_XSD}", GAAP_XSD);
        let taxonomy = load(&[
            (
                "ex.xsd",
                &schema(&format!(
                    "{CONCEPTS}{}",
                    appinfo(&linkbase_ref("ex_cal.xml"))
                )),
            ),
            ("ex_cal.xml", &calculation(&arcs)),
        ]);
        assert_eq!(
            rules(&taxonomy),
            [
                Rule::UnresolvedLocator,
                Rule::UnresolvedLocator,
                Rule::UnresolvedLocator,
                Rule::LocatorOutsideTaxonomy,
                Rule::LocatorOutsideTaxonomy,
            ]
        );
        assert_eq!(taxonomy.arcs, []);
        assert_eq!(Rule::LocatorOutsideTaxonomy.severity(), Severity::Warning);
    }

    const STANDARD_LAB: &str = "https://std.example.com/2025/lab.xml";

    /// A label linkbase of the taxonomy `ex.xsd` extends, with an identified label for
    /// `ex_Assets` and an identified reference.
    fn standard_labels() -> String {
        linkbase(
            r#"<link:labelLink xlink:type="extended" xlink:role="urn:link">
              <link:loc xlink:type="locator" xlink:href="file:///filing/ex.xsd#ex_Assets" xlink:label="a"/>
              <link:label xlink:type="resource" xlink:label="l" id="assets_label" xml:lang="en">Standard</link:label>
              <link:reference xlink:type="resource" xlink:label="r" id="assets_ref"/>
              <link:labelArc xlink:type="arc" xlink:arcrole="urn:label" xlink:from="a" xlink:to="l" order="1.0"/>
            </link:labelLink>"#,
        )
    }

    /// The taxonomy `ex.xsd` with a linkbase of its own, whose extended link holds
    /// `links` and a locator to `ex_Assets` as `a`, and `standard_labels` from a package
    /// that says no more than the specification asks of it.
    fn load_extending(links: &str) -> Taxonomy {
        let own = linkbase(&format!(
            r#"<link:labelLink xlink:type="extended" xlink:role="urn:link">
              <link:loc xlink:type="locator" xlink:href="ex.xsd#ex_Assets" xlink:label="a"/>
              <link:loc xlink:type="locator" xlink:href="ex.xsd#ex_Cash" xlink:label="c"/>
              {links}
            </link:labelLink>"#
        ));
        let references = format!("{}{}", linkbase_ref(STANDARD_LAB), linkbase_ref("lab.xml"));
        let filing = source(&[
            (
                "ex.xsd",
                &schema(&format!("{CONCEPTS}{}", appinfo(&references))),
            ),
            ("lab.xml", &own),
        ]);
        let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let files = [
            (
                "p/META-INF/taxonomyPackage.xml",
                r#"<tp:taxonomyPackage xmlns:tp="http://xbrl.org/2016/taxonomy-package">
                  <tp:identifier>urn:std</tp:identifier></tp:taxonomyPackage>"#
                    .to_owned(),
            ),
            (
                "p/META-INF/catalog.xml",
                r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
                  <rewriteURI uriStartString="https://std.example.com/" rewritePrefix="../std/"/>
                </catalog>"#
                    .to_owned(),
            ),
            ("p/std/2025/lab.xml", standard_labels()),
        ];
        for (name, content) in files {
            let options = zip::write::SimpleFileOptions::default();
            archive.start_file(name, options).unwrap();
            std::io::Write::write_all(&mut archive, content.as_bytes()).unwrap();
        }
        let package = TaxonomyPackage::read(archive.finish().unwrap().into_inner()).unwrap();
        let sources: [&dyn DocumentSource; 2] = [&filing, &package];
        TaxonomyLoader::new(&sources)
            .load(&["ex.xsd".to_owned()], BASE)
            .unwrap()
    }

    fn label_texts(taxonomy: &Taxonomy) -> Vec<(&str, &str)> {
        taxonomy
            .labels
            .iter()
            .map(|label| (label.concept.local_name(), label.text.as_str()))
            .collect()
    }

    fn to_standard_label(from: &str, attributes: &str) -> String {
        format!(
            r#"<link:loc xlink:type="locator" xlink:href="{STANDARD_LAB}#assets_label" xlink:label="s"/>
            <link:labelArc xlink:type="arc" xlink:arcrole="urn:label" xlink:from="{from}" xlink:to="s" {attributes}/>"#
        )
    }

    #[test]
    fn a_taxonomy_replaces_the_labels_of_the_one_it_extends() {
        let own = r#"
            <link:label xlink:type="resource" xlink:label="own" xml:lang="en">Own</link:label>
            <link:labelArc xlink:type="arc" xlink:arcrole="urn:label" xlink:from="a" xlink:to="own"/>"#;
        let prohibits = to_standard_label("a", r#"use="prohibited" priority="1""#);
        let taxonomy = load_extending(&format!("{prohibits}{own}"));
        assert_eq!(rules(&taxonomy), []);
        assert_eq!(label_texts(&taxonomy), [("Assets", "Own")]);
    }

    #[test]
    fn labels_are_prohibited_by_equivalent_arcs_of_their_priority_or_higher() {
        let labels = |attributes: &str| {
            let taxonomy = load_extending(&to_standard_label("a", attributes));
            assert_eq!(rules(&taxonomy), []);
            taxonomy.labels.len()
        };
        assert_eq!(labels(r#"use="prohibited""#), 0);
        assert_eq!(labels(r#"use="prohibited" priority="-1""#), 1);
        assert_eq!(labels(r#"use="prohibited" priority="1" order="2""#), 1);
    }

    #[test]
    fn a_label_of_another_linkbase_can_label_a_concept() {
        let taxonomy = load_extending(&to_standard_label("c", ""));
        assert_eq!(rules(&taxonomy), []);
        assert_eq!(
            label_texts(&taxonomy),
            [("Assets", "Standard"), ("Cash", "Standard")]
        );
    }

    #[test]
    fn locators_into_a_linkbase_that_was_read_never_say_it_is_missing() {
        let to = |fragment: &str| {
            load_extending(&format!(
                r#"<link:loc xlink:type="locator" xlink:href="{STANDARD_LAB}#{fragment}" xlink:label="s"/>
                <link:labelArc xlink:type="arc" xlink:from="a" xlink:to="s"/>"#
            ))
        };
        assert_eq!(rules(&to("assets_ref")), []);
        let taxonomy = to("nothing");
        assert_eq!(rules(&taxonomy), [Rule::LocatorOutsideTaxonomy]);
        let message = &taxonomy.findings.first().unwrap().message;
        assert!(!message.contains("not supplied"), "{message}");
    }

    #[test]
    fn schema_references_must_be_valid() {
        let taxonomy = TaxonomyLoader::new(&source(&[]))
            .load(&["http://[bad".to_owned()], BASE)
            .unwrap();
        assert_eq!(rules(&taxonomy), [Rule::TaxonomyDocumentUnreadable]);
        assert!(matches!(
            TaxonomyLoader::new(&source(&[])).load(&[], "relative/r.htm"),
            Err(Error::InvalidUrl { .. })
        ));
    }

    #[test]
    fn taxonomies_stay_within_the_limits() {
        let cal = calculation(
            r#"<link:calculationArc xlink:type="arc" xlink:from="assets" xlink:to="cash"/>"#,
        );
        let main = schema(&format!(
            "{CONCEPTS}{}",
            appinfo(&linkbase_ref("ex_cal.xml"))
        ));
        let documents = [("ex.xsd", main.as_str()), ("ex_cal.xml", cal.as_str())];
        let limited = |limits| load_with(&documents, limits);
        assert!(matches!(
            limited(Limits {
                max_taxonomy_documents: 1,
                ..Limits::default()
            }),
            Err(Error::LimitExceeded {
                limit: Limit::TaxonomyDocuments,
                ..
            })
        ));
        assert!(matches!(
            limited(Limits {
                max_concepts: 2,
                ..Limits::default()
            }),
            Err(Error::LimitExceeded {
                limit: Limit::Concepts,
                ..
            })
        ));
        assert!(matches!(
            limited(Limits {
                max_relationships: 0,
                ..Limits::default()
            }),
            Err(Error::LimitExceeded {
                limit: Limit::Relationships,
                ..
            })
        ));
        assert!(matches!(
            limited(Limits {
                max_taxonomy_bytes: main.len(),
                ..Limits::default()
            }),
            Err(Error::LimitExceeded {
                limit: Limit::TaxonomyBytes,
                ..
            })
        ));
        assert!(
            limited(Limits {
                max_taxonomy_bytes: main.len() + cal.len(),
                ..Limits::default()
            })
            .is_ok()
        );
        assert!(matches!(
            limited(Limits {
                max_document_bytes: 10,
                ..Limits::default()
            }),
            Err(Error::LimitExceeded {
                limit: Limit::DocumentBytes,
                ..
            })
        ));
    }
}
