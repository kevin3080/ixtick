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

/// The elements of one namespace a reader tells apart, by local name. An element is
/// resolved once and then matched, since resolving a prefix scans every namespace
/// declaration in scope.
pub(crate) trait Elements: Sized {
    const NAMESPACE: &'static str;

    fn from_local_name(local_name: &str) -> Self;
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
pub(crate) const FROM_REFS: Name = unqualified("fromRefs");
pub(crate) const TO_REFS: Name = unqualified("toRefs");
pub(crate) const ARCROLE: Name = unqualified("arcrole");
pub(crate) const LINK_ROLE: Name = unqualified("linkRole");
pub(crate) const ORDER: Name = unqualified("order");
pub(crate) const FOOTNOTE_ROLE: Name = unqualified("footnoteRole");
pub(crate) const TITLE: Name = unqualified("title");

pub(crate) mod xbrli {
    use super::{Elements, XBRLI};

    /// An element of the XBRL instance namespace.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Element {
        Context,
        Entity,
        Identifier,
        Segment,
        Period,
        Instant,
        StartDate,
        EndDate,
        Forever,
        Scenario,
        Unit,
        Measure,
        Divide,
        UnitNumerator,
        UnitDenominator,
        Other,
    }

    impl Elements for Element {
        const NAMESPACE: &'static str = XBRLI;

        fn from_local_name(local_name: &str) -> Self {
            match local_name {
                "context" => Self::Context,
                "entity" => Self::Entity,
                "identifier" => Self::Identifier,
                "segment" => Self::Segment,
                "period" => Self::Period,
                "instant" => Self::Instant,
                "startDate" => Self::StartDate,
                "endDate" => Self::EndDate,
                "forever" => Self::Forever,
                "scenario" => Self::Scenario,
                "unit" => Self::Unit,
                "measure" => Self::Measure,
                "divide" => Self::Divide,
                "unitNumerator" => Self::UnitNumerator,
                "unitDenominator" => Self::UnitDenominator,
                _ => Self::Other,
            }
        }
    }
}

pub(crate) mod xbrldi {
    use super::{Elements, XBRLDI};

    /// An element of the XBRL Dimensions instance namespace.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Element {
        ExplicitMember,
        TypedMember,
        Other,
    }

    impl Elements for Element {
        const NAMESPACE: &'static str = XBRLDI;

        fn from_local_name(local_name: &str) -> Self {
            match local_name {
                "explicitMember" => Self::ExplicitMember,
                "typedMember" => Self::TypedMember,
                _ => Self::Other,
            }
        }
    }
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
    use super::{Elements, IX};

    /// An element of the Inline XBRL namespace.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Element {
        Header,
        Hidden,
        References,
        Resources,
        NonFraction,
        NonNumeric,
        Continuation,
        Exclude,
        Footnote,
        Fraction,
        Tuple,
        Relationship,
        /// Any other element of the namespace.
        Other,
    }

    impl Elements for Element {
        const NAMESPACE: &'static str = IX;

        fn from_local_name(local_name: &str) -> Self {
            match local_name {
                "header" => Self::Header,
                "hidden" => Self::Hidden,
                "references" => Self::References,
                "resources" => Self::Resources,
                "nonFraction" => Self::NonFraction,
                "nonNumeric" => Self::NonNumeric,
                "continuation" => Self::Continuation,
                "exclude" => Self::Exclude,
                "footnote" => Self::Footnote,
                "fraction" => Self::Fraction,
                "tuple" => Self::Tuple,
                "relationship" => Self::Relationship,
                _ => Self::Other,
            }
        }
    }
}

pub(crate) mod xsi {
    use super::{Name, XSI};

    pub(crate) const NIL: Name = Name {
        namespace: XSI,
        local_name: "nil",
    };
}
