//! What each concept of a taxonomy is to XBRL Dimensions 1.0, by the head of its
//! substitution group.

use std::collections::{HashMap, HashSet};

use crate::model::{Concept, QName};

const XBRLI: &str = "http://www.xbrl.org/2003/instance";
const XBRLDT: &str = "http://xbrl.org/2005/xbrldt";

/// What a concept is, by the substitution group it ends up in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// An item that is neither a hypercube nor a dimension: a primary item or a
    /// domain member.
    Item,
    /// In the group of `xbrldt:hypercubeItem`.
    Hypercube,
    /// In the group of `xbrldt:dimensionItem`.
    Dimension,
    /// A tuple, or a concept whose group leads to no known head.
    Other,
}

/// The [`Kind`] of every concept of a taxonomy.
pub(super) struct Kinds<'t>(HashMap<&'t QName, Kind>);

impl<'t> Kinds<'t> {
    pub(super) fn of(concepts: &HashMap<&'t QName, &'t Concept>) -> Self {
        let mut kinds: HashMap<&QName, Kind> = HashMap::new();
        for name in concepts.keys() {
            let (kind, chain) = walk(name, concepts, &kinds);
            kinds.extend(chain.into_iter().map(|name| (name, kind)));
        }
        Self(kinds)
    }

    /// The kind of the concept named `name`, or `None` when it is not declared.
    pub(super) fn of_concept(&self, name: &QName) -> Option<Kind> {
        self.0.get(name).copied()
    }
}

/// The kind of the concept named `name` and the concepts met on the way to the head
/// of its group, which have the same kind.
fn walk<'t>(
    name: &'t QName,
    concepts: &HashMap<&'t QName, &'t Concept>,
    kinds: &HashMap<&QName, Kind>,
) -> (Kind, Vec<&'t QName>) {
    let mut chain = Vec::new();
    let mut seen = HashSet::new();
    let mut current = name;
    loop {
        if let Some(kind) = kinds.get(current) {
            return (*kind, chain);
        }
        // A concept met twice on the way is a loop, which leads to no head.
        if !seen.insert(current) {
            return (Kind::Other, chain);
        }
        chain.push(current);
        let Some(group) = concepts
            .get(current)
            .and_then(|concept| concept.substitution_group.as_ref())
        else {
            return (Kind::Other, chain);
        };
        if let Some(kind) = head(group) {
            return (kind, chain);
        }
        current = group;
    }
}

fn head(group: &QName) -> Option<Kind> {
    match (group.namespace(), group.local_name()) {
        (XBRLI, "item") => Some(Kind::Item),
        (XBRLDT, "hypercubeItem") => Some(Kind::Hypercube),
        (XBRLDT, "dimensionItem") => Some(Kind::Dimension),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn concept(name: &str, group: QName) -> Concept {
        Concept {
            name: QName::new("urn:ex", name),
            id: None,
            data_type: None,
            substitution_group: Some(group),
            period_type: None,
            balance: None,
            is_abstract: true,
            nillable: false,
            typed_domain_ref: None,
            typed_domain: None,
        }
    }

    #[test]
    fn concepts_take_the_kind_of_the_head_of_their_group() {
        let concepts = [
            concept("Hypercube", QName::new(XBRLDT, "hypercubeItem")),
            concept("Axis", QName::new(XBRLDT, "dimensionItem")),
            concept("CustomAxis", QName::new("urn:ex", "Axis")),
            concept("Revenue", QName::new(XBRLI, "item")),
            concept("Note", QName::new(XBRLI, "tuple")),
            concept("Loop", QName::new("urn:ex", "Loop")),
        ];
        let by_name = concepts.iter().map(|c| (&c.name, c)).collect();
        let kinds = Kinds::of(&by_name);
        let kind = |name| kinds.of_concept(&QName::new("urn:ex", name));
        assert_eq!(kind("Hypercube"), Some(Kind::Hypercube));
        assert_eq!(kind("CustomAxis"), Some(Kind::Dimension));
        assert_eq!(kind("Revenue"), Some(Kind::Item));
        assert_eq!(kind("Note"), Some(Kind::Other));
        assert_eq!(kind("Loop"), Some(Kind::Other));
        assert_eq!(kind("Undeclared"), None);
    }
}
