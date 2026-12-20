//! Namespaces and names of the XBRL elements and attributes the readers recognize.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Name {
    pub(crate) namespace: &'static str,
    pub(crate) local_name: &'static str,
}

const fn unqualified(local_name: &'static str) -> Name {
    Name {
        namespace: "",
        local_name,
    }
}

pub(crate) const XBRLI: &str = "http://www.xbrl.org/2003/instance";
pub(crate) const XBRLDI: &str = "http://xbrl.org/2006/xbrldi";
pub(crate) const LINK: &str = "http://www.xbrl.org/2003/linkbase";
pub(crate) const XLINK: &str = "http://www.w3.org/1999/xlink";
pub(crate) const IX: &str = "http://www.xbrl.org/2013/inlineXBRL";
pub(crate) const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

pub(crate) const ID: Name = unqualified("id");
pub(crate) const SCHEME: Name = unqualified("scheme");
pub(crate) const DIMENSION: Name = unqualified("dimension");
pub(crate) const NAME: Name = unqualified("name");
pub(crate) const CONTEXT_REF: Name = unqualified("contextRef");
pub(crate) const UNIT_REF: Name = unqualified("unitRef");
pub(crate) const DECIMALS: Name = unqualified("decimals");
pub(crate) const PRECISION: Name = unqualified("precision");
pub(crate) const FORMAT: Name = unqualified("format");
pub(crate) const SCALE: Name = unqualified("scale");
pub(crate) const SIGN: Name = unqualified("sign");
pub(crate) const ESCAPE: Name = unqualified("escape");
pub(crate) const CONTINUED_AT: Name = unqualified("continuedAt");
pub(crate) const TARGET: Name = unqualified("target");

pub(crate) mod xbrli {
    use super::{Name, XBRLI};

    const fn name(local_name: &'static str) -> Name {
        Name {
            namespace: XBRLI,
            local_name,
        }
    }

    pub(crate) const CONTEXT: Name = name("context");
    pub(crate) const ENTITY: Name = name("entity");
    pub(crate) const IDENTIFIER: Name = name("identifier");
    pub(crate) const SEGMENT: Name = name("segment");
    pub(crate) const PERIOD: Name = name("period");
    pub(crate) const INSTANT: Name = name("instant");
    pub(crate) const START_DATE: Name = name("startDate");
    pub(crate) const END_DATE: Name = name("endDate");
    pub(crate) const FOREVER: Name = name("forever");
    pub(crate) const SCENARIO: Name = name("scenario");
    pub(crate) const UNIT: Name = name("unit");
    pub(crate) const MEASURE: Name = name("measure");
    pub(crate) const DIVIDE: Name = name("divide");
    pub(crate) const UNIT_NUMERATOR: Name = name("unitNumerator");
    pub(crate) const UNIT_DENOMINATOR: Name = name("unitDenominator");
}

pub(crate) mod xbrldi {
    use super::{Name, XBRLDI};

    pub(crate) const EXPLICIT_MEMBER: Name = Name {
        namespace: XBRLDI,
        local_name: "explicitMember",
    };
    pub(crate) const TYPED_MEMBER: Name = Name {
        namespace: XBRLDI,
        local_name: "typedMember",
    };
}

pub(crate) mod link {
    use super::{LINK, Name};

    pub(crate) const SCHEMA_REF: Name = Name {
        namespace: LINK,
        local_name: "schemaRef",
    };
}

pub(crate) mod xlink {
    use super::{Name, XLINK};

    pub(crate) const HREF: Name = Name {
        namespace: XLINK,
        local_name: "href",
    };
}

pub(crate) mod ix {
    use super::{IX, Name};

    const fn name(local_name: &'static str) -> Name {
        Name {
            namespace: IX,
            local_name,
        }
    }

    pub(crate) const HEADER: Name = name("header");
    pub(crate) const HIDDEN: Name = name("hidden");
    pub(crate) const REFERENCES: Name = name("references");
    pub(crate) const RESOURCES: Name = name("resources");
    pub(crate) const NON_FRACTION: Name = name("nonFraction");
    pub(crate) const NON_NUMERIC: Name = name("nonNumeric");
    pub(crate) const CONTINUATION: Name = name("continuation");
    pub(crate) const EXCLUDE: Name = name("exclude");
    pub(crate) const FOOTNOTE: Name = name("footnote");
    pub(crate) const FRACTION: Name = name("fraction");
    pub(crate) const TUPLE: Name = name("tuple");
}

pub(crate) mod xsi {
    use super::{Name, XSI};

    pub(crate) const NIL: Name = Name {
        namespace: XSI,
        local_name: "nil",
    };
}
