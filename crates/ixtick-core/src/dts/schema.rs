//! Reads taxonomy schemas: the concepts they declare, the roles they define, the
//! documents they refer to and the linkbases they embed.

use std::sync::Arc;

use quick_xml::events::{BytesStart, Event};
use url::Url;

use super::{
    linkbase::{self, Linkbase},
    references::{References, split},
};
use crate::{
    error::Result,
    limits::Limits,
    model::{Balance, Concept, PeriodType, QName, RoleType, TypeDefinition},
    xml::{
        XmlReader,
        names::{self, link, xlink, xs},
    },
};

/// What a schema holds.
#[derive(Debug, Default)]
pub(super) struct Schema {
    pub(super) concepts: Vec<Concept>,
    pub(super) types: Vec<TypeDefinition>,
    pub(super) role_types: Vec<RoleType>,
    pub(super) arcrole_types: Vec<RoleType>,
    /// The namespace of each imported schema, by its absolute URL.
    pub(super) imports: Vec<(Arc<str>, Arc<str>)>,
    /// Documents the schema refers to, which belong to the taxonomy.
    pub(super) references: References,
    /// The linkbases embedded in the schema.
    pub(super) linkbase: Linkbase,
}

impl Schema {
    fn refer(&mut self, base: &Url, location: &str, limits: &Limits) -> Result<Option<Arc<str>>> {
        self.references.refer(base, split(location).0, limits)
    }
}

/// Reads the `xs:schema` whose start tag was just read, up to its end tag.
pub(super) fn read_schema(
    reader: &mut XmlReader<'_>,
    start: &BytesStart<'_>,
    base: &Url,
) -> Result<Schema> {
    let namespace: Arc<str> = reader
        .attribute(start, names::TARGET_NAMESPACE)?
        .unwrap_or_default()
        .into();
    let mut schema = Schema::default();
    let depth = reader.depth();
    loop {
        match reader.next()? {
            Event::Start(child) => match reader.element::<xs::Element>(&child) {
                Some(xs::Element::Import) => {
                    let imported = reader.attribute(&child, names::NAMESPACE)?;
                    if let Some(location) = reader.attribute(&child, names::SCHEMA_LOCATION)?
                        && let Some(document) = schema.refer(base, &location, reader.limits())?
                        && let Some(imported) = imported
                    {
                        schema.imports.push((document, imported.trim().into()));
                    }
                    reader.skip()?;
                }
                Some(xs::Element::Include) => {
                    if let Some(location) = reader.attribute(&child, names::SCHEMA_LOCATION)? {
                        schema.refer(base, &location, reader.limits())?;
                    }
                    reader.skip()?;
                }
                Some(xs::Element::Declaration) => {
                    schema
                        .concepts
                        .push(read_concept(reader, &child, &namespace)?);
                    reader.skip()?;
                }
                Some(xs::Element::SimpleType | xs::Element::ComplexType) => {
                    if let Some(name) = reader.attribute(&child, names::NAME)? {
                        let name = QName::new(Arc::clone(&namespace), name.trim());
                        let base = read_type_base(reader)?;
                        schema.types.push(TypeDefinition { name, base });
                    } else {
                        reader.skip()?;
                    }
                }
                Some(xs::Element::Annotation) => read_annotation(reader, base, &mut schema)?,
                _ => reader.skip()?,
            },
            Event::End(_) if reader.depth() < depth => return Ok(schema),
            Event::Eof => return Err(reader.unexpected_eof()),
            _ => {}
        }
    }
}

fn read_concept(
    reader: &XmlReader<'_>,
    start: &BytesStart<'_>,
    namespace: &Arc<str>,
) -> Result<Concept> {
    let name = reader.required_token(start, "xs:element", names::NAME)?;
    let qname = |attribute| -> Result<Option<QName>> {
        reader
            .attribute(start, attribute)?
            .map(|value| reader.resolve_qname(&value))
            .transpose()
    };
    let flag = |attribute| -> Result<bool> {
        Ok(matches!(
            reader.token_attribute(start, attribute)?.as_deref(),
            Some("true" | "1")
        ))
    };
    let period_type = match reader
        .token_attribute(start, names::PERIOD_TYPE)?
        .as_deref()
    {
        Some("instant") => Some(PeriodType::Instant),
        Some("duration") => Some(PeriodType::Duration),
        _ => None,
    };
    let balance = match reader.token_attribute(start, names::BALANCE)?.as_deref() {
        Some("debit") => Some(Balance::Debit),
        Some("credit") => Some(Balance::Credit),
        _ => None,
    };
    Ok(Concept {
        name: QName::new(Arc::clone(namespace), name),
        id: reader.token_attribute(start, names::ID)?,
        data_type: qname(names::TYPE)?,
        substitution_group: qname(names::SUBSTITUTION_GROUP)?,
        period_type,
        balance,
        is_abstract: flag(names::ABSTRACT)?,
        nillable: flag(names::NILLABLE)?,
        typed_domain_ref: reader
            .attribute(start, names::TYPED_DOMAIN_REF)?
            .map(|value| value.trim().to_owned()),
        typed_domain: None,
    })
}

/// Reads a type definition whose start tag was just read, up to its end tag, for
/// the type it restricts or extends. That is named by an `xs:restriction` or
/// `xs:extension` directly inside it, or inside its `xs:simpleContent` or
/// `xs:complexContent`; deeper ones belong to anonymous types within.
fn read_type_base(reader: &mut XmlReader<'_>) -> Result<Option<QName>> {
    let depth = reader.depth();
    let mut base = None;
    loop {
        match reader.next()? {
            Event::Start(child)
                if base.is_none()
                    && reader.depth() <= depth.saturating_add(2)
                    && matches!(
                        reader.element::<xs::Element>(&child),
                        Some(xs::Element::Restriction | xs::Element::Extension)
                    ) =>
            {
                base = reader
                    .attribute(&child, names::BASE)?
                    .map(|value| reader.resolve_qname(&value))
                    .transpose()?;
            }
            Event::End(_) if reader.depth() < depth => return Ok(base),
            Event::Eof => return Err(reader.unexpected_eof()),
            _ => {}
        }
    }
}

/// Reads an `xs:annotation`, whose `xs:appinfo` holds linkbase references, role
/// definitions and embedded linkbases.
fn read_annotation(reader: &mut XmlReader<'_>, base: &Url, schema: &mut Schema) -> Result<()> {
    let depth = reader.depth();
    loop {
        match reader.next()? {
            Event::Start(child)
                if reader.element::<xs::Element>(&child) == Some(xs::Element::Appinfo) => {}
            Event::Start(child) => read_appinfo_child(reader, &child, base, schema)?,
            Event::End(_) if reader.depth() < depth => return Ok(()),
            Event::Eof => return Err(reader.unexpected_eof()),
            _ => {}
        }
    }
}

fn read_appinfo_child(
    reader: &mut XmlReader<'_>,
    start: &BytesStart<'_>,
    base: &Url,
    schema: &mut Schema,
) -> Result<()> {
    match reader.element::<link::Element>(start) {
        Some(link::Element::LinkbaseRef) => {
            if let Some(href) = reader.attribute(start, xlink::HREF)? {
                schema.refer(base, &href, reader.limits())?;
            }
            reader.skip()
        }
        Some(link::Element::RoleType) => {
            let uri = reader.required_attribute(start, "link:roleType", names::ROLE_URI)?;
            let role_type = read_role_type(reader, &uri)?;
            schema.role_types.push(role_type);
            Ok(())
        }
        Some(link::Element::ArcroleType) => {
            let uri = reader.required_attribute(start, "link:arcroleType", names::ARCROLE_URI)?;
            let arcrole_type = read_role_type(reader, &uri)?;
            schema.arcrole_types.push(arcrole_type);
            Ok(())
        }
        Some(link::Element::Linkbase) => {
            linkbase::read_linkbase(reader, base, &mut schema.linkbase)
        }
        _ => reader.skip(),
    }
}

fn read_role_type(reader: &mut XmlReader<'_>, uri: &str) -> Result<RoleType> {
    let mut role_type = RoleType {
        uri: uri.trim().to_owned(),
        definition: None,
        used_on: Vec::new(),
    };
    let depth = reader.depth();
    loop {
        match reader.next()? {
            Event::Start(child) => match reader.element::<link::Element>(&child) {
                Some(link::Element::Definition) => {
                    role_type.definition = Some(reader.read_text()?.trim().to_owned());
                }
                Some(link::Element::UsedOn) => {
                    let text = reader.read_text()?;
                    role_type.used_on.push(reader.resolve_qname(&text)?);
                }
                _ => reader.skip()?,
            },
            Event::End(_) if reader.depth() < depth => return Ok(role_type),
            Event::Eof => return Err(reader.unexpected_eof()),
            _ => {}
        }
    }
}
