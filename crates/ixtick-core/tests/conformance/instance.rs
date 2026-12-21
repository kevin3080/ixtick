//! Reads the facts and footnote relationships of an expected XBRL instance, and
//! compares them in a form that does not depend on how each side writes them:
//! context, unit and fact identifiers, prefixes, number formatting and namespace
//! declarations are left out.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    fmt::Write as _,
    str::FromStr,
};

use quick_xml::{
    NsReader, XmlVersion,
    escape::resolve_predefined_entity,
    events::{BytesStart, Event},
    name::{Namespace, QName, ResolveResult},
};
use rust_decimal::Decimal;

const XBRLI: &str = "http://www.xbrl.org/2003/instance";
const XBRLDI: &str = "http://xbrl.org/2006/xbrldi";
const LINK: &str = "http://www.xbrl.org/2003/linkbase";
const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const XML: &str = "http://www.w3.org/XML/1998/namespace";

/// One fact with its context and unit resolved, ready to compare.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fact {
    pub concept: String,
    pub entity: String,
    pub period: String,
    pub dimensions: String,
    pub unit: String,
    pub decimals: String,
    pub value: String,
}

impl fmt::Display for Fact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} [{}] {} {{{}}} {} decimals={} = {:?}",
            self.concept,
            self.entity,
            self.period,
            self.dimensions,
            self.unit,
            self.decimals,
            self.value
        )
    }
}

/// `{namespace}local`, the prefix-free form of a name.
pub fn clark(namespace: &str, local_name: &str) -> String {
    format!("{{{namespace}}}{local_name}")
}

/// The comparable form of a value: numbers by their exact decimal value, markup by
/// its elements, attributes and text, and other text as it is. Whitespace in text is
/// collapsed: the suite writes its expected values without the line breaks of the
/// source documents, which a processor keeps.
pub fn value(raw: Option<&str>, numeric: bool) -> String {
    match raw {
        None => "(nil)".to_owned(),
        Some(raw) if numeric => Decimal::from_str(raw.trim())
            .map_or_else(|_| raw.to_owned(), |number| number.normalize().to_string()),
        Some(raw) => collapse(&markup(raw).unwrap_or_else(|| raw.to_owned())),
    }
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Elements, sorted attributes and text of an XHTML fragment, without prefixes or
/// namespace declarations, which each processor writes differently; `None` when the
/// text is not markup.
fn markup(text: &str) -> Option<String> {
    if !text.contains('<') {
        return None;
    }
    let wrapped = format!("<fragment>{text}</fragment>");
    let mut reader = quick_xml::Reader::from_reader(wrapped.as_bytes());
    reader.config_mut().expand_empty_elements = true;
    let mut tokens = String::new();
    loop {
        match reader.read_event().ok()? {
            Event::Start(start) => {
                let mut attributes: Vec<String> = start
                    .attributes()
                    .map(Result::ok)
                    .collect::<Option<Vec<_>>>()?
                    .into_iter()
                    .filter(|attribute| {
                        let key = attribute.key.as_ref();
                        key != "xmlns" && !key.starts_with("xmlns:")
                    })
                    .map(|attribute| {
                        let value = attribute.normalized_value(XmlVersion::Implicit1_0).ok()?;
                        Some(format!("{}={value:?}", attribute.key.local_name().as_ref()))
                    })
                    .collect::<Option<_>>()?;
                attributes.sort();
                let name = start.local_name().as_ref().to_owned();
                write!(tokens, "<{name} {}>", attributes.join(" ")).ok()?;
            }
            Event::End(end) => {
                write!(tokens, "</{}>", end.local_name().as_ref()).ok()?;
            }
            Event::Text(content) => tokens.push_str(&content.xml10_content()),
            Event::CData(content) => tokens.push_str(&content.xml10_content()),
            Event::GeneralRef(reference) => match reference.resolve_char_ref().ok()? {
                Some(character) => tokens.push(character),
                None => tokens.push_str(resolve_predefined_entity(&reference.xml10_content())?),
            },
            Event::Eof => return Some(tokens),
            _ => {}
        }
    }
}

#[derive(Default)]
struct Context {
    entity: String,
    period: Vec<(String, String)>,
    dimensions: BTreeMap<String, String>,
}

impl Context {
    fn period(&self) -> String {
        match self.period.as_slice() {
            [(kind, date)] if kind == "instant" => date.clone(),
            [(start_kind, start), (end_kind, end)]
                if start_kind == "startDate" && end_kind == "endDate" =>
            {
                format!("{start}/{end}")
            }
            _ => "forever".to_owned(),
        }
    }
}

struct RawFact {
    id: Option<String>,
    concept: String,
    context: String,
    unit: Option<String>,
    decimals: Option<String>,
    nil: bool,
    text: String,
}

/// The facts of an XBRL instance and its footnote relationships.
pub struct Instance {
    pub facts: Vec<Fact>,
    pub relationships: BTreeSet<String>,
}

/// One end of a footnote arc as written in a `link:footnoteLink`.
enum Resource {
    Fact(String),
    Footnote(String),
}

#[derive(Default)]
struct FootnoteLink {
    role: String,
    resources: Vec<(String, Resource)>,
    arcs: Vec<(String, String, String, String)>,
}

/// The facts and relationships of the XBRL instance `xml`, with tuples left out.
pub fn read(xml: &[u8]) -> Instance {
    let mut reader = NsReader::from_reader(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut contexts = BTreeMap::new();
    let mut units = BTreeMap::new();
    let mut raw_facts = Vec::new();
    let mut links = Vec::new();
    let mut depth = 0;
    loop {
        match reader.read_event().unwrap() {
            Event::Start(start) => {
                depth += 1;
                if depth != 2 {
                    continue;
                }
                let (namespace, local_name) = element(&reader, &start);
                match (namespace.as_str(), local_name.as_str()) {
                    (XBRLI, "context") => {
                        let id = attribute(&reader, &start, "", "id").unwrap();
                        contexts.insert(id, context(&mut reader));
                    }
                    (XBRLI, "unit") => {
                        let id = attribute(&reader, &start, "", "id").unwrap();
                        units.insert(id, unit(&mut reader));
                    }
                    (LINK, "footnoteLink") => {
                        let role = attribute(&reader, &start, XLINK, "role").unwrap_or_default();
                        links.push(footnote_link(&mut reader, xml, role));
                    }
                    (LINK, _) => skip(&mut reader),
                    _ => raw_facts.push(RawFact {
                        id: attribute(&reader, &start, "", "id"),
                        concept: clark(&namespace, &local_name),
                        context: attribute(&reader, &start, "", "contextRef").unwrap_or_default(),
                        unit: attribute(&reader, &start, "", "unitRef"),
                        decimals: attribute(&reader, &start, "", "decimals"),
                        nil: matches!(
                            attribute(&reader, &start, XSI, "nil")
                                .as_deref()
                                .map(str::trim),
                            Some("true" | "1")
                        ),
                        text: text(&mut reader),
                    }),
                }
                depth -= 1;
            }
            Event::End(_) => depth -= 1,
            Event::Eof => break,
            _ => {}
        }
    }
    let mut by_id = BTreeMap::new();
    let facts = raw_facts
        .into_iter()
        .filter_map(|fact| {
            let context = contexts.get(&fact.context)?;
            let numeric = fact.unit.is_some();
            let id = fact.id;
            let fact = Fact {
                concept: fact.concept,
                entity: context.entity.clone(),
                period: context.period(),
                dimensions: dimensions(&context.dimensions),
                unit: fact
                    .unit
                    .map_or_else(String::new, |id| units.get(&id).cloned().unwrap_or(id)),
                decimals: fact.decimals.unwrap_or_default(),
                value: value((!fact.nil).then_some(fact.text.as_str()), numeric),
            };
            if let Some(id) = id {
                by_id.insert(id, fact.to_string());
            }
            Some(fact)
        })
        .collect();
    let relationships = links
        .iter()
        .flat_map(|link| link_relationships(link, &by_id))
        .collect();
    Instance {
        facts,
        relationships,
    }
}

/// The comparable form of one relationship from a fact to a footnote or a fact.
pub fn relationship(link_role: &str, arcrole: &str, order: &str, from: &str, to: &str) -> String {
    let order = Decimal::from_str(order.trim()).map_or_else(
        |_| order.trim().to_owned(),
        |order| order.normalize().to_string(),
    );
    format!("{link_role} {arcrole} order={order}: {from} -> {to}")
}

/// The comparable form of a footnote as the end of a relationship.
pub fn footnote(role: &str, language: &str, title: &str, content: &str) -> String {
    format!(
        "footnote {role} lang={} title={title:?} {:?}",
        language.to_lowercase(),
        value(Some(content), false)
    )
}

fn link_relationships(link: &FootnoteLink, facts: &BTreeMap<String, String>) -> Vec<String> {
    let ends = |label: &str| -> Vec<String> {
        link.resources
            .iter()
            .filter(|(resource_label, _)| resource_label == label)
            .map(|(_, resource)| match resource {
                Resource::Fact(id) => facts.get(id).map_or_else(|| format!("#{id}"), Clone::clone),
                Resource::Footnote(footnote) => footnote.clone(),
            })
            .collect()
    };
    let mut relationships = Vec::new();
    for (from, to, arcrole, order) in &link.arcs {
        for source in ends(from) {
            for destination in ends(to) {
                relationships.push(relationship(
                    &link.role,
                    arcrole,
                    order,
                    &source,
                    &destination,
                ));
            }
        }
    }
    relationships
}

fn footnote_link(reader: &mut NsReader<&[u8]>, xml: &[u8], role: String) -> FootnoteLink {
    let mut link = FootnoteLink {
        role,
        ..FootnoteLink::default()
    };
    loop {
        match reader.read_event().unwrap() {
            Event::Start(start) => {
                let (namespace, local_name) = element(reader, &start);
                let xlink = |name| attribute(reader, &start, XLINK, name).unwrap_or_default();
                let label = xlink("label");
                match (namespace.as_str(), local_name.as_str()) {
                    (LINK, "loc") => {
                        let href = xlink("href");
                        let id = href.rsplit('#').next().unwrap_or_default().to_owned();
                        link.resources.push((label, Resource::Fact(id)));
                        skip(reader);
                    }
                    (LINK, "footnoteArc") => {
                        let order = attribute(reader, &start, "", "order").unwrap_or_default();
                        link.arcs
                            .push((xlink("from"), xlink("to"), xlink("arcrole"), order));
                        skip(reader);
                    }
                    (LINK, "footnote") => {
                        let role = xlink("role");
                        let title = xlink("title");
                        let language = attribute(reader, &start, XML, "lang").unwrap_or_default();
                        let content = inner_xml(reader, xml);
                        let footnote = footnote(&role, &language, &title, &content);
                        link.resources.push((label, Resource::Footnote(footnote)));
                    }
                    _ => skip(reader),
                }
            }
            Event::End(_) | Event::Eof => return link,
            _ => {}
        }
    }
}

/// The content of the element whose start tag was just read, as written, and the
/// reader moved past its end tag.
fn inner_xml(reader: &mut NsReader<&[u8]>, xml: &[u8]) -> String {
    let start = usize::try_from(reader.buffer_position()).unwrap();
    let mut end = start;
    let mut depth = 1;
    while depth > 0 {
        end = usize::try_from(reader.buffer_position()).unwrap();
        match reader.read_event().unwrap() {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            Event::Eof => break,
            _ => {}
        }
    }
    String::from_utf8_lossy(&xml[start..end]).into_owned()
}

pub fn dimensions(dimensions: &BTreeMap<String, String>) -> String {
    dimensions
        .iter()
        .map(|(dimension, member)| format!("{dimension}={member}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `numerators/denominators`, each sorted and joined with `*`.
pub fn unit_text(mut numerators: Vec<String>, mut denominators: Vec<String>) -> String {
    numerators.sort();
    denominators.sort();
    if denominators.is_empty() {
        numerators.join("*")
    } else {
        format!("{}/{}", numerators.join("*"), denominators.join("*"))
    }
}

fn context(reader: &mut NsReader<&[u8]>) -> Context {
    let mut context = Context::default();
    let mut depth = 1;
    while depth > 0 {
        match reader.read_event().unwrap() {
            Event::Start(start) => {
                depth += 1;
                let (namespace, local_name) = element(reader, &start);
                match (namespace.as_str(), local_name.as_str()) {
                    (XBRLI, "identifier") => {
                        let scheme = attribute(reader, &start, "", "scheme").unwrap_or_default();
                        context.entity = format!("{scheme} {}", text(reader).trim());
                        depth -= 1;
                    }
                    (XBRLI, kind @ ("instant" | "startDate" | "endDate" | "forever")) => {
                        context
                            .period
                            .push((kind.to_owned(), text(reader).trim().to_owned()));
                        depth -= 1;
                    }
                    (XBRLDI, "explicitMember") => {
                        let dimension = attribute_name(reader, &start, "dimension");
                        let member = text(reader);
                        let member = resolve(reader, member.trim());
                        context.dimensions.insert(dimension, member);
                        depth -= 1;
                    }
                    (XBRLDI, "typedMember") => {
                        let dimension = attribute_name(reader, &start, "dimension");
                        context
                            .dimensions
                            .insert(dimension, text(reader).trim().to_owned());
                        depth -= 1;
                    }
                    _ => {}
                }
            }
            Event::End(_) => depth -= 1,
            Event::Eof => break,
            _ => {}
        }
    }
    context
}

fn unit(reader: &mut NsReader<&[u8]>) -> String {
    let mut measures = Vec::new();
    let mut in_denominator = false;
    let mut depth = 1;
    while depth > 0 {
        match reader.read_event().unwrap() {
            Event::Start(start) => {
                depth += 1;
                match element(reader, &start).1.as_str() {
                    "unitDenominator" => in_denominator = true,
                    "measure" => {
                        let measure = text(reader);
                        measures.push((in_denominator, resolve(reader, measure.trim())));
                        depth -= 1;
                    }
                    _ => {}
                }
            }
            Event::End(_) => depth -= 1,
            Event::Eof => break,
            _ => {}
        }
    }
    let (denominators, numerators) = measures
        .into_iter()
        .partition(|(denominator, _)| *denominator);
    unit_text(strip(numerators), strip(denominators))
}

fn strip(measures: Vec<(bool, String)>) -> Vec<String> {
    measures.into_iter().map(|(_, measure)| measure).collect()
}

/// The text of the element whose start tag was just read, consuming its end tag.
fn text(reader: &mut NsReader<&[u8]>) -> String {
    let mut text = String::new();
    let mut depth = 1;
    while depth > 0 {
        match reader.read_event().unwrap() {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            Event::Text(content) => text.push_str(&content.xml10_content()),
            Event::CData(content) => text.push_str(&content.xml10_content()),
            Event::GeneralRef(reference) => match reference.resolve_char_ref().unwrap() {
                Some(character) => text.push(character),
                None => {
                    text.push_str(resolve_predefined_entity(&reference.xml10_content()).unwrap());
                }
            },
            Event::Eof => break,
            _ => {}
        }
    }
    text
}

fn skip(reader: &mut NsReader<&[u8]>) {
    text(reader);
}

fn element(reader: &NsReader<&[u8]>, start: &BytesStart<'_>) -> (String, String) {
    let (namespace, local_name) = reader.resolver().resolve_element(start.name());
    (bound(&namespace), local_name.as_ref().to_owned())
}

fn bound(namespace: &ResolveResult<'_>) -> String {
    match namespace {
        ResolveResult::Bound(Namespace(uri)) => (*uri).to_owned(),
        _ => String::new(),
    }
}

fn attribute(
    reader: &NsReader<&[u8]>,
    start: &BytesStart<'_>,
    namespace: &str,
    local_name: &str,
) -> Option<String> {
    start
        .attributes()
        .map(Result::unwrap)
        .find_map(|attribute| {
            let (attribute_namespace, attribute_name) =
                reader.resolver().resolve_attribute(attribute.key);
            (bound(&attribute_namespace) == namespace && attribute_name.as_ref() == local_name)
                .then(|| {
                    attribute
                        .normalized_value(XmlVersion::Implicit1_0)
                        .unwrap()
                        .into_owned()
                })
        })
}

fn attribute_name(reader: &NsReader<&[u8]>, start: &BytesStart<'_>, local_name: &str) -> String {
    let value = attribute(reader, start, "", local_name).unwrap_or_default();
    resolve(reader, value.trim())
}

/// Resolves a prefixed name written as text, such as a measure or a dimension member.
fn resolve(reader: &NsReader<&[u8]>, lexical: &str) -> String {
    let (namespace, local_name) = reader.resolver().resolve_element(QName(lexical));
    clark(&bound(&namespace), local_name.as_ref())
}
