use quick_xml::events::BytesStart;

use super::{for_each_child, missing, unexpected};
use crate::{
    error::Result,
    model::{QName, Unit},
    xml::{
        XmlReader,
        names::{self, xbrli},
    },
};

/// Reads an `xbrli:unit` whose start tag was just read.
pub(crate) fn read_unit(reader: &mut XmlReader<'_>, start: &BytesStart<'_>) -> Result<Unit> {
    let id = reader.required_attribute(start, "xbrli:unit", names::ID)?;
    let mut numerators = Vec::new();
    let mut denominators = Vec::new();
    let mut divided = false;
    for_each_child(reader, |reader, child| {
        if reader.is(child, xbrli::MEASURE) && !divided {
            numerators.push(read_measure(reader)?);
        } else if reader.is(child, xbrli::DIVIDE) && numerators.is_empty() && !divided {
            divided = true;
            (numerators, denominators) = read_divide(reader)?;
        } else {
            return Err(unexpected(reader, "xbrli:unit", child));
        }
        Ok(())
    })?;
    if numerators.is_empty() {
        return Err(missing(reader, "xbrli:unit", "xbrli:measure"));
    }
    Ok(Unit {
        id,
        numerators,
        denominators,
    })
}

fn read_divide(reader: &mut XmlReader<'_>) -> Result<(Vec<QName>, Vec<QName>)> {
    let mut numerators = None;
    let mut denominators = None;
    for_each_child(reader, |reader, child| {
        if reader.is(child, xbrli::UNIT_NUMERATOR) && numerators.is_none() {
            numerators = Some(read_measures(reader, "xbrli:unitNumerator")?);
        } else if reader.is(child, xbrli::UNIT_DENOMINATOR) && denominators.is_none() {
            denominators = Some(read_measures(reader, "xbrli:unitDenominator")?);
        } else {
            return Err(unexpected(reader, "xbrli:divide", child));
        }
        Ok(())
    })?;
    Ok((
        numerators.ok_or_else(|| missing(reader, "xbrli:divide", "xbrli:unitNumerator"))?,
        denominators.ok_or_else(|| missing(reader, "xbrli:divide", "xbrli:unitDenominator"))?,
    ))
}

fn read_measures(reader: &mut XmlReader<'_>, element: &'static str) -> Result<Vec<QName>> {
    let mut measures = Vec::new();
    for_each_child(reader, |reader, child| {
        if reader.is(child, xbrli::MEASURE) {
            measures.push(read_measure(reader)?);
            Ok(())
        } else {
            Err(unexpected(reader, element, child))
        }
    })?;
    if measures.is_empty() {
        return Err(missing(reader, element, "xbrli:measure"));
    }
    Ok(measures)
}

fn read_measure(reader: &mut XmlReader<'_>) -> Result<QName> {
    let text = reader.read_text()?;
    reader.resolve_qname(&text)
}
