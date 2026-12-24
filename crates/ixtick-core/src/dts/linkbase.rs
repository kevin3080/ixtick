//! Reads linkbases, standalone or embedded in a schema, into arcs and labels whose
//! locators are resolved once every schema of the taxonomy is known.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use quick_xml::events::{BytesStart, Event};
use rust_decimal::Decimal;
use url::Url;

use super::references::{References, split};
use crate::{
    error::{Error, Result},
    limits::{Limit, Limits},
    model::{ConceptArc, ContextElement, DimensionalAttributes, Finding, Label, Rule},
    xml::{
        XmlReader,
        names::{self, link, xlink},
    },
};

/// Where a locator points: a document, as an absolute URL, and an element in it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Target {
    pub(super) document: Arc<str>,
    pub(super) fragment: String,
}

/// An arc between two locators, before they are resolved to concepts.
#[derive(Debug)]
pub(super) struct PendingArc {
    pub(super) link_role: Arc<str>,
    pub(super) arcrole: String,
    /// The index of a [`Target`] of the linkbase, as every end of a relationship.
    pub(super) from: usize,
    pub(super) to: usize,
    pub(super) order: Decimal,
    pub(super) weight: Option<Decimal>,
    pub(super) priority: i32,
    pub(super) prohibited: bool,
    pub(super) preferred_label: Option<String>,
    pub(super) dimensional: DimensionalAttributes,
}

/// A label of a concept, before the locator of the concept is resolved.
#[derive(Debug)]
pub(super) struct PendingLabel {
    pub(super) concept: usize,
    /// The index of its [`LabelResource`].
    pub(super) resource: usize,
    pub(super) arc: Rc<LabelArc>,
}

/// What tells apart the relationships between one concept and one label, and which of
/// them is in effect.
#[derive(Debug)]
pub(super) struct LabelArc {
    pub(super) link_role: Arc<str>,
    pub(super) arcrole: String,
    pub(super) order: Decimal,
    pub(super) priority: i32,
    pub(super) prohibited: bool,
}

/// A `link:label`, which the arcs of any linkbase may lead to: those of its own by its
/// `xlink:label`, and those of others by a locator to its identifier, as a taxonomy
/// does to prohibit a label of the one it extends.
#[derive(Debug)]
pub(super) struct LabelResource {
    pub(super) role: String,
    pub(super) language: Option<Arc<str>>,
    pub(super) text: String,
}

/// A resource a locator may point to.
#[derive(Debug, Clone, Copy)]
pub(super) enum Resource {
    /// A label, by the index of its [`LabelResource`].
    Label(usize),
    /// A resource the taxonomy keeps nothing of, such as a reference.
    Other,
}

/// What a linkbase holds.
#[derive(Debug, Default)]
pub(super) struct Linkbase {
    /// Documents the linkbase refers to, which belong to the taxonomy.
    pub(super) references: References,
    /// Where each locator points.
    pub(super) targets: Vec<Target>,
    pub(super) arcs: Vec<PendingArc>,
    pub(super) labels: Vec<PendingLabel>,
    pub(super) label_resources: Vec<LabelResource>,
    /// The resources with an identifier.
    pub(super) identified: HashMap<String, Resource>,
    /// The bytes of the relationships of the arcs that make several.
    pub(super) multiplied: usize,
    pub(super) findings: Vec<Finding>,
}

impl Linkbase {
    /// Records a reference to another document, resolved against `base`.
    fn refer(&mut self, base: &Url, href: &str, limits: &Limits) -> Result<Option<Target>> {
        let (document, fragment) = split(href);
        let Some(document) = self.references.refer(base, document, limits)? else {
            let message = format!("{base}: `{href}` is not a valid reference");
            self.findings
                .push(Finding::new(Rule::UnresolvedLocator, message, None));
            return Ok(None);
        };
        Ok(Some(Target {
            document,
            fragment: fragment.to_owned(),
        }))
    }

    /// Makes sure the relationships of an arc fit in the limits before any is made.
    fn admit(&mut self, relationships: usize, bytes: usize, limits: &Limits) -> Result<()> {
        let known = self.arcs.len().saturating_add(self.labels.len());
        limits.check(Limit::Relationships, known.saturating_add(relationships))?;
        self.multiplied = self.multiplied.saturating_add(bytes);
        limits.check(Limit::MultipliedBytes, self.multiplied)
    }
}

/// The identifier a fragment names: a bare name, or an `element(id)` pointer.
pub(super) fn shorthand(fragment: &str) -> Option<&str> {
    let id = fragment
        .strip_prefix("element(")
        .and_then(|pointer| pointer.strip_suffix(')'))
        .unwrap_or(fragment);
    (!id.is_empty() && !id.contains('/')).then_some(id)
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
                        linkbase.refer(base, &href, reader.limits())?;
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
    let link_role = reader.attribute(start, xlink::ROLE)?.unwrap_or_default();
    let link_role = Arc::from(link_role.trim());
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
    for locators in link.locators.values_mut() {
        keep_distinct(locators, &linkbase.targets);
    }
    for arc in &link.arcs {
        connect(&link_role, arc, &link, reader.limits(), linkbase)?;
    }
    Ok(())
}

/// Leaves one of the locators that point to the same element, in their order: the
/// relationships of the others would repeat its own.
fn keep_distinct(locators: &mut Vec<usize>, targets: &[Target]) {
    if locators.len() < 2 {
        return;
    }
    let mut seen = HashSet::new();
    locators.retain(|locator| {
        targets.get(*locator).is_some_and(|target| {
            let element = shorthand(&target.fragment).unwrap_or(&target.fragment);
            seen.insert((&target.document, element))
        })
    });
}

/// The nodes and arcs of an extended link, read before any arc is followed since an
/// arc may name nodes that come after it. Nodes go by their `xlink:label`, which many
/// may share; the ones no relationship is kept of are left out, so that following an
/// arc does not go through them.
#[derive(Default)]
struct ExtendedLink {
    /// The index of each [`Target`].
    locators: HashMap<String, Vec<usize>>,
    /// The index of each [`LabelResource`].
    labels: HashMap<String, Vec<usize>>,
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
        match reader.attribute(child, xlink::TYPE)?.as_deref() {
            Some("locator") => {
                let href = reader.attribute(child, xlink::HREF)?.unwrap_or_default();
                if let Some(target) = linkbase.refer(base, &href, reader.limits())? {
                    let label = reader.attribute(child, xlink::LABEL)?.unwrap_or_default();
                    let locator = linkbase.targets.len();
                    linkbase.targets.push(target);
                    self.locators.entry(label).or_default().push(locator);
                }
                reader.skip()
            }
            Some("resource") => {
                let label = reader.attribute(child, xlink::LABEL)?.unwrap_or_default();
                if let Some(index) = read_resource(reader, child, linkbase)? {
                    self.labels.entry(label).or_default().push(index);
                }
                Ok(())
            }
            Some("arc") => {
                self.arcs.push(read_arc(reader, child)?);
                reader.skip()
            }
            _ => reader.skip(),
        }
    }
}

/// Reads a resource whose start tag was just read, and returns the index of the
/// [`LabelResource`] it adds; of the resources that are not labels only the identifier
/// is kept.
fn read_resource(
    reader: &mut XmlReader<'_>,
    start: &BytesStart<'_>,
    linkbase: &mut Linkbase,
) -> Result<Option<usize>> {
    let is_label = reader.element::<link::Element>(start) == Some(link::Element::Label);
    let index = is_label.then_some(linkbase.label_resources.len());
    if let Some(id) = reader.attribute(start, names::ID)? {
        let id = id.trim().to_owned();
        let resource = index.map_or(Resource::Other, Resource::Label);
        linkbase.identified.entry(id).or_insert(resource);
    }
    if !is_label {
        reader.skip()?;
        return Ok(None);
    }
    let role = reader.attribute(start, xlink::ROLE)?.map_or_else(
        || Label::STANDARD_ROLE.to_owned(),
        |role| role.trim().to_owned(),
    );
    let language = reader.language();
    let text = reader.read_text()?;
    linkbase.label_resources.push(LabelResource {
        role,
        language,
        text,
    });
    Ok(index)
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

/// The bytes the relationships of an arc take: none for a single one, which is no larger
/// than the arc.
fn multiplied_bytes(arc: &ArcAttributes, sources: usize, locators: usize, labels: usize) -> usize {
    if sources.saturating_mul(locators.saturating_add(labels)) < 2 {
        return 0;
    }
    let optional = |text: &Option<String>| text.as_ref().map_or(0, String::len);
    let concept_arc = size_of::<PendingArc>()
        .saturating_add(size_of::<ConceptArc>())
        .saturating_add(arc.arcrole.len())
        .saturating_add(optional(&arc.preferred_label))
        .saturating_add(optional(&arc.dimensional.target_role));
    // Each label relationship is held twice too, once resolved, besides its label.
    let label = size_of::<PendingLabel>()
        .saturating_mul(2)
        .saturating_add(size_of::<Label>());
    concept_arc
        .saturating_mul(locators)
        .saturating_add(label.saturating_mul(labels))
        .saturating_mul(sources)
}

/// Adds the arcs and labels an arc makes between the nodes it names. Arcs to other
/// resources, such as references, carry nothing the taxonomy keeps.
fn connect(
    link_role: &Arc<str>,
    arc: &ArcAttributes,
    link: &ExtendedLink,
    limits: &Limits,
    linkbase: &mut Linkbase,
) -> Result<()> {
    let sources = link.locators.get(&arc.from).map_or(&[][..], Vec::as_slice);
    let locators = link.locators.get(&arc.to).map_or(&[][..], Vec::as_slice);
    let labels = link.labels.get(&arc.to).map_or(&[][..], Vec::as_slice);
    if locators.is_empty() && labels.is_empty() {
        return Ok(());
    }
    let relationships = sources
        .len()
        .saturating_mul(locators.len().saturating_add(labels.len()));
    let bytes = multiplied_bytes(arc, sources.len(), locators.len(), labels.len());
    linkbase.admit(relationships, bytes, limits)?;
    let label_arc = Rc::new(LabelArc {
        link_role: Arc::clone(link_role),
        arcrole: arc.arcrole.clone(),
        order: arc.order,
        priority: arc.priority,
        prohibited: arc.prohibited,
    });
    for from in sources {
        let arcs = locators.iter().map(|to| PendingArc {
            link_role: Arc::clone(link_role),
            arcrole: arc.arcrole.clone(),
            from: *from,
            to: *to,
            order: arc.order,
            weight: arc.weight,
            priority: arc.priority,
            prohibited: arc.prohibited,
            preferred_label: arc.preferred_label.clone(),
            dimensional: arc.dimensional.clone(),
        });
        linkbase.arcs.extend(arcs);
        let labels = labels.iter().map(|resource| PendingLabel {
            concept: *from,
            resource: *resource,
            arc: Rc::clone(&label_arc),
        });
        linkbase.labels.extend(labels);
    }
    Ok(())
}
