//! Line and column numbers for byte offsets in a document.

use std::collections::HashMap;

use ixtick_core::LineColumn;

/// The lines and columns of the offsets of one document, all found in one pass over it
/// by [`ixtick_core::line_columns`], since filings often put megabytes on one line.
pub(crate) struct Places(HashMap<u64, LineColumn>);

impl Places {
    pub(crate) fn new(input: &[u8], offsets: impl IntoIterator<Item = u64>) -> Self {
        let offsets: Vec<u64> = offsets.into_iter().collect();
        let places = ixtick_core::line_columns(input, &offsets);
        Self(offsets.into_iter().zip(places).collect())
    }

    /// The one-based line and column of `offset`, which must be one of the offsets
    /// the places were found for.
    pub(crate) fn of(&self, offset: u64) -> (usize, usize) {
        self.0
            .get(&offset)
            .map_or((1, 1), |place| (place.line, place.column))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_one_based_and_count_characters() {
        let offsets = [0, 2, 3, 5, 7, u64::MAX];
        let places = Places::new("ab\n\u{e9}x\nlast".as_bytes(), offsets);
        let found: Vec<_> = offsets.iter().map(|offset| places.of(*offset)).collect();
        assert_eq!(found, [(1, 1), (1, 3), (2, 1), (2, 2), (3, 1), (3, 5)]);
    }

    #[test]
    fn places_of_utf_16_documents_count_characters_of_the_input() {
        let mut input = vec![0xFF, 0xFE];
        input.extend("ab\n\u{e9}x".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(Places::new(&input, [10]).of(10), (2, 2));
    }
}
