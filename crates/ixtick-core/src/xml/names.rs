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

pub(crate) const XS: &str = "http://www.w3.org/2001/XMLSchema";

pub(crate) const TARGET_NAMESPACE: Name = unqualified("targetNamespace");
pub(crate) const SCHEMA_LOCATION: Name = unqualified("schemaLocation");
pub(crate) const NAMESPACE: Name = unqualified("namespace");
pub(crate) const TYPE: Name = unqualified("type");
pub(crate) const SUBSTITUTION_GROUP: Name = unqualified("substitutionGroup");
pub(crate) const ABSTRACT: Name = unqualified("abstract");
pub(crate) const NILLABLE: Name = unqualified("nillable");
pub(crate) const BASE: Name = unqualified("base");
pub(crate) const ROLE_URI: Name = unqualified("roleURI");
pub(crate) const ARCROLE_URI: Name = unqualified("arcroleURI");
pub(crate) const WEIGHT: Name = unqualified("weight");
pub(crate) const PRIORITY: Name = unqualified("priority");
pub(crate) const USE: Name = unqualified("use");
pub(crate) const PREFERRED_LABEL: Name = unqualified("preferredLabel");
pub(crate) const XBRLDT: &str = "http://xbrl.org/2005/xbrldt";

const fn xbrldt(local_name: &'static str) -> Name {
    Name {
        namespace: XBRLDT,
        local_name,
    }
}

pub(crate) const TARGET_ROLE: Name = xbrldt("targetRole");
pub(crate) const CLOSED: Name = xbrldt("closed");
pub(crate) const CONTEXT_ELEMENT: Name = xbrldt("contextElement");
pub(crate) const USABLE: Name = xbrldt("usable");
pub(crate) const TYPED_DOMAIN_REF: Name = xbrldt("typedDomainRef");
pub(crate) const PERIOD_TYPE: Name = Name {
    namespace: XBRLI,
    local_name: "periodType",
};
pub(crate) const BALANCE: Name = Name {
    namespace: XBRLI,
    local_name: "balance",
};

/// The `XLink` attributes that give linkbase elements their meaning.
pub(crate) mod xlink {
    use super::{Name, XLINK};

    const fn xlink(local_name: &'static str) -> Name {
        Name {
            namespace: XLINK,
            local_name,
        }
    }

    pub(crate) const TYPE: Name = xlink("type");
    pub(crate) const HREF: Name = xlink("href");
    pub(crate) const LABEL: Name = xlink("label");
    pub(crate) const FROM: Name = xlink("from");
    pub(crate) const TO: Name = xlink("to");
    pub(crate) const ARCROLE: Name = xlink("arcrole");
    pub(crate) const ROLE: Name = xlink("role");
}

pub(crate) mod xs {
    use super::{Elements, XS};

    /// An element of the XML Schema namespace.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Element {
        Schema,
        Import,
        Include,
        Declaration,
        Annotation,
        Appinfo,
        SimpleType,
        ComplexType,
        Restriction,
        Extension,
        Other,
    }

    impl Elements for Element {
        const NAMESPACE: &'static str = XS;

        fn from_local_name(local_name: &str) -> Self {
            match local_name {
                "schema" => Self::Schema,
                "import" => Self::Import,
                "include" => Self::Include,
                "element" => Self::Declaration,
                "annotation" => Self::Annotation,
                "appinfo" => Self::Appinfo,
                "simpleType" => Self::SimpleType,
                "complexType" => Self::ComplexType,
                "restriction" => Self::Restriction,
                "extension" => Self::Extension,
                _ => Self::Other,
            }
        }
    }
}

pub(crate) mod link {
    use super::{Elements, LINK, Name};

    pub(crate) const SCHEMA_REF: Name = Name {
        namespace: LINK,
        local_name: "schemaRef",
    };

    /// An element of the XBRL linkbase namespace.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Element {
        Linkbase,
        LinkbaseRef,
        RoleType,
        ArcroleType,
        Definition,
        UsedOn,
        Label,
        RoleRef,
        Other,
    }

    impl Elements for Element {
        const NAMESPACE: &'static str = LINK;

        fn from_local_name(local_name: &str) -> Self {
            match local_name {
                "linkbase" => Self::Linkbase,
                "linkbaseRef" => Self::LinkbaseRef,
                "roleType" => Self::RoleType,
                "arcroleType" => Self::ArcroleType,
                "definition" => Self::Definition,
                "usedOn" => Self::UsedOn,
                "label" => Self::Label,
                "roleRef" => Self::RoleRef,
                _ => Self::Other,
            }
        }
    }
}

pub(crate) const HREF: Name = unqualified("href");
pub(crate) const URI_START_STRING: Name = unqualified("uriStartString");
pub(crate) const SYSTEM_ID_START_STRING: Name = unqualified("systemIdStartString");
pub(crate) const REWRITE_PREFIX: Name = unqualified("rewritePrefix");

/// Elements of the metadata file of a taxonomy package (Taxonomy Packages 1.0).
pub(crate) mod tp {
    use super::Elements;

    /// An element of the taxonomy package namespace.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Element {
        TaxonomyPackage,
        Identifier,
        Name,
        Version,
        EntryPoints,
        EntryPoint,
        EntryPointDocument,
        Other,
    }

    impl Elements for Element {
        const NAMESPACE: &'static str = "http://xbrl.org/2016/taxonomy-package";

        fn from_local_name(local_name: &str) -> Self {
            match local_name {
                "taxonomyPackage" => Self::TaxonomyPackage,
                "identifier" => Self::Identifier,
                "name" => Self::Name,
                "version" => Self::Version,
                "entryPoints" => Self::EntryPoints,
                "entryPoint" => Self::EntryPoint,
                "entryPointDocument" => Self::EntryPointDocument,
                _ => Self::Other,
            }
        }
    }
}

/// Elements of an OASIS XML catalog, as a taxonomy package uses it.
pub(crate) mod catalog {
    use super::Elements;

    /// An element of the XML catalog namespace.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Element {
        Catalog,
        RewriteUri,
        RewriteSystem,
        Other,
    }

    impl Elements for Element {
        const NAMESPACE: &'static str = "urn:oasis:names:tc:entity:xmlns:xml:catalog";

        fn from_local_name(local_name: &str) -> Self {
            match local_name {
                "catalog" => Self::Catalog,
                "rewriteURI" => Self::RewriteUri,
                "rewriteSystem" => Self::RewriteSystem,
                _ => Self::Other,
            }
        }
    }
}
