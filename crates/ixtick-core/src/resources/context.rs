use jiff::civil;
use quick_xml::events::BytesStart;

use super::{OtherContent, for_each_child, missing, skip_noting, unexpected};
use crate::{
    error::{Error, Result},
    model::{Context, Dimension, Entity, Period, PeriodDate},
    xml::{
        XmlReader,
        names::{self, xbrldi, xbrli::Element},
    },
};

/// Reads an `xbrli:context` whose start tag was just read, adding to `other` the
/// segment and scenario content it skips.
pub(crate) fn read_context(
    reader: &mut XmlReader<'_>,
    start: &BytesStart<'_>,
    other: &mut Vec<OtherContent>,
) -> Result<Context> {
    let id = reader.required_token(start, "xbrli:context", names::ID)?;
    let mut entity = None;
    let mut period = None;
    let mut scenario = Vec::new();
    for_each_child(reader, |reader, child| {
        match reader.element(child) {
            Some(Element::Entity) => entity = Some(read_entity(reader, other)?),
            Some(Element::Period) => period = Some(read_period(reader)?),
            Some(Element::Scenario) => scenario = read_dimensions(reader, other)?,
            _ => return Err(unexpected(reader, "xbrli:context", child)),
        }
        Ok(())
    })?;
    Ok(Context {
        id,
        entity: entity.ok_or_else(|| missing(reader, "xbrli:context", "xbrli:entity"))?,
        period: period.ok_or_else(|| missing(reader, "xbrli:context", "xbrli:period"))?,
        scenario,
    })
}

fn read_entity(reader: &mut XmlReader<'_>, other: &mut Vec<OtherContent>) -> Result<Entity> {
    let mut identifier = None;
    let mut segment = Vec::new();
    for_each_child(reader, |reader, child| {
        match reader.element(child) {
            Some(Element::Identifier) => {
                let scheme = reader.required_attribute(child, "xbrli:identifier", names::SCHEME)?;
                let value = reader.read_text()?.trim().to_owned();
                identifier = Some((scheme, value));
            }
            Some(Element::Segment) => segment = read_dimensions(reader, other)?,
            _ => return Err(unexpected(reader, "xbrli:entity", child)),
        }
        Ok(())
    })?;
    let (scheme, identifier) =
        identifier.ok_or_else(|| missing(reader, "xbrli:entity", "xbrli:identifier"))?;
    Ok(Entity {
        scheme,
        identifier,
        segment,
    })
}

fn read_period(reader: &mut XmlReader<'_>) -> Result<Period> {
    let mut instant = None;
    let mut start = None;
    let mut end = None;
    let mut forever = false;
    for_each_child(reader, |reader, child| {
        match reader.element(child) {
            Some(Element::Instant) => instant = Some(read_date(reader)?),
            Some(Element::StartDate) => start = Some(read_date(reader)?),
            Some(Element::EndDate) => end = Some(read_date(reader)?),
            Some(Element::Forever) => {
                forever = true;
                reader.skip()?;
            }
            _ => return Err(unexpected(reader, "xbrli:period", child)),
        }
        Ok(())
    })?;
    match (instant, start, end, forever) {
        (Some(date), None, None, false) => Ok(Period::Instant(date)),
        (None, Some(start), Some(end), false) => Ok(Period::Duration { start, end }),
        (None, None, None, true) => Ok(Period::Forever),
        (None, Some(_), None, false) => Err(missing(reader, "xbrli:period", "xbrli:endDate")),
        (None, None, Some(_), false) => Err(missing(reader, "xbrli:period", "xbrli:startDate")),
        _ => Err(Error::Xml {
            message: "xbrli:period must hold exactly one of instant, startDate and endDate, \
                      or forever"
                .to_owned(),
            position: reader.position(),
        }),
    }
}

fn read_date(reader: &mut XmlReader<'_>) -> Result<PeriodDate> {
    let text = reader.read_text()?;
    let value = text.trim();
    let parsed = if value.contains('T') {
        value
            .parse::<civil::DateTime>()
            .ok()
            .map(PeriodDate::DateTime)
    } else {
        value.parse::<civil::Date>().ok().map(PeriodDate::Date)
    };
    parsed.ok_or_else(|| Error::InvalidDate {
        value: value.to_owned(),
        position: reader.position(),
    })
}

/// Reads the dimension members of a segment or scenario. Other content, which XBRL
/// 2.1 allows there, has no dimensional meaning: it is skipped and noted in `other`.
fn read_dimensions(
    reader: &mut XmlReader<'_>,
    other: &mut Vec<OtherContent>,
) -> Result<Vec<Dimension>> {
    let mut dimensions = Vec::new();
    for_each_child(reader, |reader, child| {
        match reader.element(child) {
            Some(xbrldi::Element::ExplicitMember) => {
                let dimension = dimension_of(reader, child, "xbrldi:explicitMember")?;
                let member = reader.read_text()?;
                dimensions.push(Dimension::Explicit {
                    dimension,
                    member: reader.resolve_qname(&member)?,
                });
            }
            Some(xbrldi::Element::TypedMember) => {
                let dimension = dimension_of(reader, child, "xbrldi:typedMember")?;
                let value = reader.read_text()?.trim().to_owned();
                dimensions.push(Dimension::Typed { dimension, value });
            }
            _ => skip_noting(reader, child, other)?,
        }
        Ok(())
    })?;
    Ok(dimensions)
}

fn dimension_of(
    reader: &XmlReader<'_>,
    member: &BytesStart<'_>,
    element: &'static str,
) -> Result<crate::model::QName> {
    let dimension = reader.required_attribute(member, element, names::DIMENSION)?;
    reader.resolve_qname(&dimension)
}
