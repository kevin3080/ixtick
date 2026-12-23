use std::collections::{HashMap, HashSet};

use super::{QName, Taxonomy};

const XBRLI: &str = "http://www.xbrl.org/2003/instance";
const XS: &str = "http://www.w3.org/2001/XMLSchema";

/// A named data type a schema defines (`xs:simpleType` or `xs:complexType`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct TypeDefinition {
    /// The type name, in the schema's target namespace.
    pub name: QName,
    /// The type it restricts or extends, if it names one: a list or union has none.
    pub base: Option<QName>,
}

impl TypeDefinition {
    /// The type `name`, restricting or extending `base` when it names one.
    ///
    /// ```
    /// use ixtick_core::{QName, TypeDefinition};
    ///
    /// let base = QName::new("http://www.xbrl.org/2003/instance", "decimalItemType");
    /// let per_share = TypeDefinition::new(QName::new("urn:t", "perShareItemType"), Some(base));
    /// assert!(per_share.base.is_some());
    /// ```
    #[must_use]
    pub fn new(name: QName, base: Option<QName>) -> Self {
        Self { name, base }
    }
}

/// Where a data type comes from: the XBRL item type and the XML Schema built-in
/// type it derives from, which say what its facts are.
///
/// ```
/// use ixtick_core::{QName, Taxonomy, TypeDefinition};
///
/// let xbrli = |local: &str| QName::new("http://www.xbrl.org/2003/instance", local);
/// let per_share = QName::new("urn:types", "perShareItemType");
/// let mut taxonomy = Taxonomy::default();
/// taxonomy.types = vec![TypeDefinition::new(per_share.clone(), Some(xbrli("decimalItemType")))];
/// let derivations = taxonomy.derivations();
/// let derivation = derivations.of(&per_share).unwrap();
/// assert!(derivation.is_decimal() && !derivation.is_monetary());
/// assert!(derivations.of(&xbrli("monetaryItemType")).unwrap().is_monetary());
/// assert!(derivations.of(&QName::new("urn:unknown", "T")).is_none());
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Derivation {
    /// The first XBRL item type on the way, such as `monetaryItemType`; none for a
    /// type that derives from an XML Schema type directly.
    pub item_type: Option<&'static str>,
    /// The XML Schema built-in type at the root, such as `decimal`; `fraction` for
    /// `xbrli:fractionItemType`, whose content is not a simple value.
    pub xsd_type: String,
}

impl Derivation {
    /// Whether facts of the type are numbers: decimals, floats, doubles and their
    /// subtypes, though not fractions.
    #[must_use]
    pub fn is_numeric(&self) -> bool {
        self.is_decimal() || matches!(self.xsd_type.as_str(), "float" | "double")
    }

    /// Whether facts of the type are decimal numbers: `xs:decimal` and the integer
    /// types derived from it.
    #[must_use]
    pub fn is_decimal(&self) -> bool {
        DECIMAL_TYPES.contains(&self.xsd_type.as_str())
    }

    /// Whether the type derives from `xbrli:monetaryItemType`.
    #[must_use]
    pub fn is_monetary(&self) -> bool {
        self.item_type == Some("monetaryItemType")
    }

    /// Whether the type derives from `xbrli:sharesItemType`.
    #[must_use]
    pub fn is_shares(&self) -> bool {
        self.item_type == Some("sharesItemType")
    }
}

const DECIMAL_TYPES: [&str; 14] = [
    "decimal",
    "integer",
    "nonPositiveInteger",
    "negativeInteger",
    "long",
    "int",
    "short",
    "byte",
    "nonNegativeInteger",
    "unsignedLong",
    "unsignedInt",
    "unsignedShort",
    "unsignedByte",
    "positiveInteger",
];

/// The item types of XBRL 2.1 (§5.1.1.3) and the XML Schema type each restricts.
/// Nobody publishes the XBRL instance schema in a taxonomy package, so they are
/// known here rather than read.
const ITEM_TYPES: [(&str, &str); 42] = [
    ("decimalItemType", "decimal"),
    ("floatItemType", "float"),
    ("doubleItemType", "double"),
    ("monetaryItemType", "decimal"),
    ("sharesItemType", "decimal"),
    ("pureItemType", "decimal"),
    ("fractionItemType", "fraction"),
    ("integerItemType", "integer"),
    ("nonPositiveIntegerItemType", "nonPositiveInteger"),
    ("negativeIntegerItemType", "negativeInteger"),
    ("longItemType", "long"),
    ("intItemType", "int"),
    ("shortItemType", "short"),
    ("byteItemType", "byte"),
    ("nonNegativeIntegerItemType", "nonNegativeInteger"),
    ("unsignedLongItemType", "unsignedLong"),
    ("unsignedIntItemType", "unsignedInt"),
    ("unsignedShortItemType", "unsignedShort"),
    ("unsignedByteItemType", "unsignedByte"),
    ("positiveIntegerItemType", "positiveInteger"),
    ("stringItemType", "string"),
    ("booleanItemType", "boolean"),
    ("hexBinaryItemType", "hexBinary"),
    ("base64BinaryItemType", "base64Binary"),
    ("anyURIItemType", "anyURI"),
    ("QNameItemType", "QName"),
    ("durationItemType", "duration"),
    ("dateTimeItemType", "dateTime"),
    ("timeItemType", "time"),
    ("dateItemType", "date"),
    ("gYearMonthItemType", "gYearMonth"),
    ("gYearItemType", "gYear"),
    ("gMonthDayItemType", "gMonthDay"),
    ("gDayItemType", "gDay"),
    ("gMonthItemType", "gMonth"),
    ("normalizedStringItemType", "normalizedString"),
    ("tokenItemType", "token"),
    ("languageItemType", "language"),
    ("NameItemType", "Name"),
    ("NCNameItemType", "NCName"),
    ("NOTATIONItemType", "NOTATION"),
    ("ENTITYItemType", "ENTITY"),
];

impl Taxonomy {
    /// Where each data type derives from, worked out once for every type the
    /// taxonomy defines.
    #[must_use]
    pub fn derivations(&self) -> Derivations {
        let bases: HashMap<&QName, Option<&QName>> = self
            .types
            .iter()
            .map(|definition| (&definition.name, definition.base.as_ref()))
            .collect();
        let mut known = HashMap::new();
        for definition in &self.types {
            let (chain, found) = trace(&definition.name, &bases, &known);
            for name in chain {
                known.insert(name.clone(), found.clone());
            }
        }
        Derivations { known }
    }
}

/// Follows the bases from `name` until a type whose derivation is known: the types
/// on the way, and where they derive from.
fn trace<'t>(
    name: &'t QName,
    bases: &HashMap<&'t QName, Option<&'t QName>>,
    known: &HashMap<QName, Option<Derivation>>,
) -> (Vec<&'t QName>, Option<Derivation>) {
    let mut chain = Vec::new();
    let mut seen = HashSet::new();
    let mut current = name;
    loop {
        if let Some(found) = known.get(current) {
            return (chain, found.clone());
        }
        if is_builtin(current) {
            return (chain, builtin(current));
        }
        // A type met twice on the way is a loop, which derives from nothing.
        if !seen.insert(current) {
            return (chain, None);
        }
        chain.push(current);
        match bases.get(current) {
            Some(Some(base)) => current = base,
            _ => return (chain, None),
        }
    }
}

/// Where the data types of a taxonomy derive from, made by
/// [`Taxonomy::derivations`].
#[derive(Debug, Clone, Default)]
pub struct Derivations {
    known: HashMap<QName, Option<Derivation>>,
}

impl Derivations {
    /// Where `data_type` derives from; `None` when the way leaves the schemas
    /// loaded, or loops.
    #[must_use]
    pub fn of(&self, data_type: &QName) -> Option<Derivation> {
        if is_builtin(data_type) {
            builtin(data_type)
        } else {
            self.known.get(data_type).cloned().flatten()
        }
    }
}

/// Whether `name` is in a namespace whose types no taxonomy defines: XML Schema's
/// and XBRL's.
fn is_builtin(name: &QName) -> bool {
    matches!(name.namespace(), XS | XBRLI)
}

/// The derivation of an XML Schema built-in type or an XBRL item type.
fn builtin(name: &QName) -> Option<Derivation> {
    if name.namespace() == XS {
        return Some(Derivation {
            item_type: None,
            xsd_type: name.local_name().to_owned(),
        });
    }
    ITEM_TYPES
        .iter()
        .find(|(item_type, _)| *item_type == name.local_name())
        .map(|(item_type, xsd_type)| Derivation {
            item_type: Some(item_type),
            xsd_type: (*xsd_type).to_owned(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_type_definitions_keep_their_base() {
        let name = QName::new("urn:t", "T");
        let base = Some(QName::new(XBRLI, "decimalItemType"));
        let definition = TypeDefinition::new(name.clone(), base.clone());
        assert_eq!((definition.name, definition.base), (name, base));
    }

    fn name(local: &str) -> QName {
        QName::new("urn:t", local)
    }

    fn taxonomy(types: &[(&str, QName)]) -> Taxonomy {
        Taxonomy {
            types: types
                .iter()
                .map(|(local, base)| TypeDefinition {
                    name: name(local),
                    base: Some(base.clone()),
                })
                .collect(),
            ..Taxonomy::default()
        }
    }

    #[test]
    fn chains_reach_the_item_type_and_the_xml_schema_type() {
        let xbrli = |local: &str| QName::new(XBRLI, local);
        let taxonomy = taxonomy(&[
            ("Money", xbrli("monetaryItemType")),
            ("NoDecimals", name("Money")),
            ("Ratio", xbrli("floatItemType")),
            ("Code", QName::new(XS, "token")),
            ("Loop", name("Loop")),
            ("Fraction", xbrli("fractionItemType")),
        ]);
        let taxonomy = taxonomy.derivations();
        let money = taxonomy.of(&name("NoDecimals")).unwrap();
        assert_eq!(money.item_type, Some("monetaryItemType"));
        assert!(money.is_monetary() && money.is_decimal() && money.is_numeric());
        assert!(!money.is_shares());
        let ratio = taxonomy.of(&name("Ratio")).unwrap();
        assert!(ratio.is_numeric() && !ratio.is_decimal());
        let code = taxonomy.of(&name("Code")).unwrap();
        assert_eq!((code.item_type, code.xsd_type.as_str()), (None, "token"));
        assert!(!code.is_numeric());
        let fraction = taxonomy.of(&name("Fraction")).unwrap();
        assert!(!fraction.is_numeric());
        assert!(taxonomy.of(&xbrli("sharesItemType")).unwrap().is_shares());
        assert_eq!(taxonomy.of(&name("Loop")), None);
        assert_eq!(taxonomy.of(&xbrli("tupleType")), None);
        assert_eq!(taxonomy.of(&name("Unknown")), None);
    }
}
