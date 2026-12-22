//! Reads linkbases, standalone or embedded in a schema, into arcs and labels whose
//! locators are resolved once every schema of the taxonomy is known.

use std::collections::{BTreeSet, HashMap, HashSet};

use quick_xml::events::{BytesStart, Event};
use rust_decimal::Decimal;
use url::Url;

use crate::{
    error::{Error, Result},
    model::{ContextElement, DimensionalAttributes, Finding, Label, Rule},
    xml::{
        XmlReader,
        names::{self, link, xlink},
    },
};

/// Where a locator points: a document, as an absolute URL, and an element in it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Target {
    pub(super) document: String,
    pub(super) fragment: String,
}

/// An arc between two locators, before they are resolved to concepts.
#[derive(Debug)]
pub(super) struct PendingArc {
    pub(super) link_role: String,
    pub(super) arcrole: String,
    pub(super) from: Target,
    pub(super) to: Target,
    pub(super) order: Decimal,
    pub(super) weight: Option<Decimal>,
    pub(super) priority: i32,
    pub(super) prohibited: bool,
    pub(super) preferred_label: Option<String>,
    pub(super) dimensional: DimensionalAttributes,
}

/// A label, before the locator of its concept is resolved.
#[derive(Debug)]
pub(super) struct PendingLabel {
    pub(super) concept: Target,
    pub(super) role: String,
    pub(super) language: Option<String>,
    pub(super) text: String,
}

/// What a linkbase holds.
#[derive(Debug, Default)]
pub(super) struct Linkbase {
    /// Documents the linkbase refers to, which belong to the taxonomy.
    pub(super) references: Vec<Url>,
    pub(super) arcs: Vec<PendingArc>,
    pub(super) labels: Vec<PendingLabel>,
    pub(super) findings: Vec<Finding>,
    /// The absolute URL of each document part of an `href` resolved so far: the
    /// locators of a linkbase point to a few documents thousands of times.
    resolved: HashMap<String, Url>,
}

impl Linkbase {
    /// Records a reference to another document, resolved against `base`.
    fn refer(&mut self, base: &Url, href: &str) -> Option<Target> {
        let (document, fragment) = split(href);
        let resolved = match self.resolved.get(document) {
            Some(resolved) => Some(resolved.clone()),
            None => document_url(base, document).inspect(|resolved| {
                self.resolved.insert(document.to_owned(), resolved.clone());
                if !self.references.contains(resolved) {
                    self.references.push(resolved.clone());
                }
            }),
        };
        if resolved.is_none() {
            let message = format!("{base}: `{href}` is not a valid reference");
            self.findings
                .push(Finding::new(Rule::UnresolvedLocator, message, None));
        }
        resolved.map(|document| Target {
            document: document.into(),
            fragment: fragment.to_owned(),
        })
    }
}

/// The document and the fragment an `href` points to, resolved against `base`.
pub(super) fn target(base: &Url, href: &str) -> Option<Target> {
    let (document, fragment) = split(href);
    document_url(base, document).map(|document| Target {
        document: document.into(),
        fragment: fragment.to_owned(),
    })
}

/// The URL of the document an `href` points to, resolved against `base`.
pub(super) fn document(base: &Url, href: &str) -> Option<Url> {
    document_url(base, split(href).0)
}

/// The document part and the fragment of an `href`.
fn split(href: &str) -> (&str, &str) {
    let href = href.trim();
    href.split_once('#').unwrap_or((href, ""))
}

/// The absolute URL of a document part of an `href`, resolved against `base`. The
/// query is dropped too: the folders and packages that supply documents ignore it,
/// so URLs that differ only in their query name one document, read once.
fn document_url(base: &Url, document: &str) -> Option<Url> {
    let mut url = base.join(document).ok()?;
    url.set_query(None);
    url.set_fragment(None);
    Some(url)
}

/// A node of an extended link, named by its `xlink:label`.
enum Node {
    Locator(Target),
    Label {
        role: String,
        language: Option<String>,
        text: String,
    },
    Other,
}

struct ArcAttributes {
    from: String,
    to: String,
    arcrole: String,
    order: Decimal,
    weight: Option<Decimal>,
    priority: i32,
    prohibited: bool,
    preferred_label: Option<String>,
    dimensional: DimensionalAttributes,
}

/// Reads the linkbase whose start tag was just read, up to its end tag.
pub(super) fn read_linkbase(
    reader: &mut XmlReader<'_>,
    base: &Url,
    linkbase: &mut Linkbase,
) -> Result<()> {
    let depth = reader.depth();
    let first_arc = linkbase.arcs.len();
    let mut role_refs = HashSet::new();
    loop {
        match reader.next()? {
            Event::Start(start) => match reader.attribute(&start, xlink::TYPE)?.as_deref() {
                Some("simple") => {
                    if let Some(href) = reader.attribute(&start, xlink::HREF)? {
                        linkbase.refer(base, &href);
                    }
                    if reader.element::<link::Element>(&start) == Some(link::Element::RoleRef) {
                        role_refs.extend(reader.attribute(&start, names::ROLE_URI)?);
                    }
                    reader.skip()?;
                }
                Some("extended") => read_extended(reader, &start, base, linkbase)?,
                _ => reader.skip()?,
            },
            Event::End(_) if reader.depth() < depth => break,
            Event::Eof => return Err(reader.unexpected_eof()),
            _ => {}
        }
    }
    let unresolved: BTreeSet<&str> = linkbase
        .arcs
        .iter()
        .skip(first_arc)
        .filter_map(|arc| arc.dimensional.target_role.as_deref())
        .filter(|role| !role.starts_with(STANDARD_ROLES) && !role_refs.contains(*role))
        .collect();
    let findings = unresolved.into_iter().map(|role| {
        let message = format!("{base}: target role {role} has no roleRef in its linkbase");
        Finding::new(Rule::TargetRoleNotResolved, message, None)
    });
    let findings: Vec<Finding> = findings.collect();
    linkbase.findings.extend(findings);
    Ok(())
}

/// Where the roles XBRL 2.1 defines are, which need no `link:roleRef`.
const STANDARD_ROLES: &str = "http://www.xbrl.org/2003/role/";

/// Reads an extended link whose start tag was just read: its locators, label
/// resources and arcs, then joins every node of an arc's `from` label to every node
/// of its `to` label, as `XLink` defines.
fn read_extended(
    reader: &mut XmlReader<'_>,
    start: &BytesStart<'_>,
    base: &Url,
    linkbase: &mut Linkbase,
) -> Result<()> {
    let link_role = reader
        .attribute(start, xlink::ROLE)?
        .unwrap_or_default()
        .trim()
        .to_owned();
    let mut link = ExtendedLink::default();
    let depth = reader.depth();
    loop {
        match reader.next()? {
            Event::Start(child) => link.read_child(reader, &child, base, linkbase)?,
            Event::End(_) if reader.depth() < depth => break,
            Event::Eof => return Err(reader.unexpected_eof()),
            _ => {}
        }
    }
    for arc in &link.arcs {
        connect(&link_role, arc, &link.nodes, linkbase);
    }
    Ok(())
}

/// The nodes and arcs of an extended link, read before any arc is followed since an
/// arc may name nodes that come after it.
#[derive(Default)]
struct ExtendedLink {
    nodes: HashMap<String, Vec<Node>>,
    arcs: Vec<ArcAttributes>,
}

impl ExtendedLink {
    fn read_child(
        &mut self,
        reader: &mut XmlReader<'_>,
        child: &BytesStart<'_>,
        base: &Url,
        linkbase: &mut Linkbase,
    ) -> Result<()> {
        let kind = reader.attribute(child, xlink::TYPE)?;
        let node = match kind.as_deref() {
            Some("locator") => {
                let href = reader.attribute(child, xlink::HREF)?.unwrap_or_default();
                linkbase
                    .refer(base, &href)
                    .map_or(Node::Other, Node::Locator)
            }
            Some("resource") => {
                let label = reader.attribute(child, xlink::LABEL)?.unwrap_or_default();
                let node = read_resource(reader, child)?;
                self.nodes.entry(label).or_default().push(node);
                return Ok(());
            }
            Some("arc") => {
                self.arcs.push(read_arc(reader, child)?);
                return reader.skip();
            }
            _ => return reader.skip(),
        };
        let label = reader.attribute(child, xlink::LABEL)?.unwrap_or_default();
        self.nodes.entry(label).or_default().push(node);
        reader.skip()
    }
}

/// Reads a resource whose start tag was just read; only labels are kept.
fn read_resource(reader: &mut XmlReader<'_>, start: &BytesStart<'_>) -> Result<Node> {
    if reader.element::<link::Element>(start) != Some(link::Element::Label) {
        reader.skip()?;
        return Ok(Node::Other);
    }
    let role = reader.attribute(start, xlink::ROLE)?.map_or_else(
        || Label::STANDARD_ROLE.to_owned(),
        |role| role.trim().to_owned(),
    );
    let language = reader.language().map(str::to_owned);
    let text = reader.read_text()?;
    Ok(Node::Label {
        role,
        language,
        text,
    })
}

fn read_arc(reader: &XmlReader<'_>, start: &BytesStart<'_>) -> Result<ArcAttributes> {
    let text = |name| -> Result<Option<String>> {
        Ok(reader
            .attribute(start, name)?
            .map(|value| value.trim().to_owned()))
    };
    let number = |name: names::Name| -> Result<Option<Decimal>> {
        text(name)?
            .map(|value| {
                value
                    .parse::<Decimal>()
                    .map_err(|_unparsable| Error::InvalidAttribute {
                        element: "arc",
                        attribute: name.local_name,
                        value,
                        position: reader.event_start(),
                    })
            })
            .transpose()
    };
    let priority = text(names::PRIORITY)?
        .map(|value| {
            value
                .parse::<i32>()
                .map_err(|_unparsable| Error::InvalidAttribute {
                    element: "arc",
                    attribute: "priority",
                    value,
                    position: reader.event_start(),
                })
        })
        .transpose()?;
    // Like Arelle, a value other than true or 1 reads as false: the schema of the
    // attribute, not this reader, rejects it.
    let flag = |name| -> Result<Option<bool>> {
        Ok(text(name)?.map(|value| matches!(value.as_str(), "true" | "1")))
    };
    let context_element = match text(names::CONTEXT_ELEMENT)?.as_deref() {
        Some("segment") => Some(ContextElement::Segment),
        Some("scenario") => Some(ContextElement::Scenario),
        _ => None,
    };
    Ok(ArcAttributes {
        from: text(xlink::FROM)?.unwrap_or_default(),
        to: text(xlink::TO)?.unwrap_or_default(),
        arcrole: text(xlink::ARCROLE)?.unwrap_or_default(),
        order: number(names::ORDER)?.unwrap_or(Decimal::ONE),
        weight: number(names::WEIGHT)?,
        priority: priority.unwrap_or(0),
        prohibited: text(names::USE)?.as_deref() == Some("prohibited"),
        preferred_label: text(names::PREFERRED_LABEL)?,
        dimensional: DimensionalAttributes {
            target_role: text(names::TARGET_ROLE)?,
            closed: flag(names::CLOSED)?,
            context_element,
            usable: flag(names::USABLE)?,
        },
    })
}

/// Adds the arcs and labels an arc makes between the nodes it names. Arcs to other
/// resources, such as references, carry nothing the taxonomy keeps.
fn connect(
    link_role: &str,
    arc: &ArcAttributes,
    nodes: &HashMap<String, Vec<Node>>,
    linkbase: &mut Linkbase,
) {
    let named = |label: &str| nodes.get(label).map_or(&[][..], Vec::as_slice);
    let sources = named(&arc.from).iter().filter_map(|node| match node {
        Node::Locator(target) => Some(target),
        Node::Label { .. } | Node::Other => None,
    });
    for from in sources {
        for to in named(&arc.to) {
            match to {
                Node::Locator(to) => linkbase.arcs.push(PendingArc {
                    link_role: link_role.to_owned(),
                    arcrole: arc.arcrole.clone(),
                    from: from.clone(),
                    to: to.clone(),
                    order: arc.order,
                    weight: arc.weight,
                    priority: arc.priority,
                    prohibited: arc.prohibited,
                    preferred_label: arc.preferred_label.clone(),
                    dimensional: arc.dimensional.clone(),
                }),
                Node::Label {
                    role,
                    language,
                    text,
                } => linkbase.labels.push(PendingLabel {
                    concept: from.clone(),
                    role: role.clone(),
                    language: language.clone(),
                    text: text.clone(),
                }),
                Node::Other => {}
            }
        }
    }
}
