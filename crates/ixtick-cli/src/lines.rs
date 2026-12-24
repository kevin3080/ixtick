//! Line and column numbers for byte offsets in a document.

use std::collections::HashMap;

use ixtick_core::LineColumn;

/// The documents a report was read from, as output places its facts and findings in
/// them: their bytes, and their names when there are several, so each fact and finding
/// can say which it is in.
pub(crate) struct Documents<'a> {
    bytes: Vec<&'a [u8]>,
    names: Vec<&'a str>,
}

impl<'a> Documents<'a> {
    /// The documents `bytes`, named `names` in the same order.
    pub(crate) fn new(bytes: Vec<&'a [u8]>, names: Vec<&'a str>) -> Self {
        Self { bytes, names }
    }

    /// One document, which output does not name.
    #[cfg(test)]
    pub(crate) fn single(bytes: &'a [u8]) -> Self {
        Self::new(vec![bytes], Vec::new())
    }

    /// The places of `offsets`, each a document index and a byte offset in it.
    pub(crate) fn places(&self, offsets: impl IntoIterator<Item = (usize, u64)>) -> Places {
        Places::new(&self.bytes, offsets)
    }

    /// The name of the document at `index`, when there are several.
    pub(crate) fn name(&self, index: usize) -> Option<&'a str> {
        if self.names.len() < 2 {
            return None;
        }
        self.names.get(index).copied()
    }
}

/// The lines and columns of the offsets of the documents of a report, each document
/// read in one pass by [`ixtick_core::line_columns`] for its own offsets, since filings
/// often put megabytes on one line.
pub(crate) struct Places(HashMap<(usize, u64), LineColumn>);

impl Places {
    /// The places of `offsets`, each a document index into `documents` and a byte
    /// offset in that document.
    pub(crate) fn new(
        documents: &[&[u8]],
        offsets: impl IntoIterator<Item = (usize, u64)>,
    ) -> Self {
        let mut by_document: Vec<Vec<u64>> = documents.iter().map(|_| Vec::new()).collect();
        for (document, offset) in offsets {
            if let Some(found) = by_document.get_mut(document) {
                found.push(offset);
            }
        }
        let mut places = HashMap::new();
        for (document, (input, offsets)) in documents.iter().zip(by_document).enumerate() {
            let found = ixtick_core::line_columns(input, &offsets);
            places.extend(
                offsets
                    .into_iter()
                    .map(|offset| (document, offset))
                    .zip(found),
            );
        }
        Self(places)
    }

    /// The one-based line and column of `offset` in `document`, which must be one of
    /// the offsets the places were found for.
    pub(crate) fn of(&self, document: usize, offset: u64) -> (usize, usize) {
        self.0
            .get(&(document, offset))
            .map_or((1, 1), |place| (place.line, place.column))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_one_based_and_count_characters() {
        let offsets = [0, 2, 3, 5, 7, u64::MAX];
        let places = Places::new(
            &["ab\n\u{e9}x\nlast".as_bytes()],
            offsets.map(|offset| (0, offset)),
        );
        let found: Vec<_> = offsets.iter().map(|offset| places.of(0, *offset)).collect();
        assert_eq!(found, [(1, 1), (1, 3), (2, 1), (2, 2), (3, 1), (3, 5)]);
    }

    #[test]
    fn places_of_utf_16_documents_count_characters_of_the_input() {
        let mut input = vec![0xFF, 0xFE];
        input.extend("ab\n\u{e9}x".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(Places::new(&[&input], [(0, 10)]).of(0, 10), (2, 2));
    }

    #[test]
    fn places_of_a_document_set_are_found_in_their_own_document() {
        let documents: [&[u8]; 2] = [b"a\nb", b"\n\nxyz"];
        let places = Places::new(&documents, [(0, 2), (1, 4), (7, 0)]);
        assert_eq!(places.of(0, 2), (2, 1));
        assert_eq!(places.of(1, 4), (3, 3));
        assert_eq!(places.of(7, 0), (1, 1));
    }
}
