//! Line and column numbers for byte offsets in a document.

use std::borrow::Cow;

/// Turns byte offsets into one-based lines and columns, counting columns in characters.
///
/// Filings often put megabytes on a single line, so counting from the start of the
/// line for every offset would be quadratic. Offsets usually come in document order,
/// so counting resumes from the previous one when it is on the same line.
///
/// Offsets refer to the document decoded as the core decodes it, so a UTF-16 document
/// is counted in its UTF-8 text.
pub(crate) struct LineIndex<'a> {
    input: Cow<'a, [u8]>,
    line_starts: Vec<usize>,
    last: Option<(usize, usize, usize)>,
}

impl<'a> LineIndex<'a> {
    pub(crate) fn new(input: &'a [u8]) -> Self {
        let input = ixtick_core::decode_document(input).unwrap_or(Cow::Borrowed(input));
        let line_starts = std::iter::once(0).chain(newline_ends(&input)).collect();
        Self {
            input,
            line_starts,
            last: None,
        }
    }

    pub(crate) fn position(&mut self, offset: u64) -> (usize, usize) {
        let offset = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(self.input.len());
        let line = self.line_starts.partition_point(|start| *start <= offset);
        let line_start = self
            .line_starts
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or(0);
        let (from, characters) = match self.last {
            Some((last_offset, last_line, last_characters))
                if last_line == line && last_offset <= offset =>
            {
                (last_offset, last_characters)
            }
            _ => (line_start, 0),
        };
        let characters =
            characters + count_characters(self.input.get(from..offset).unwrap_or_default());
        self.last = Some((offset, line, characters));
        (line, characters + 1)
    }
}

fn newline_ends(input: &[u8]) -> impl Iterator<Item = usize> + '_ {
    input
        .iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'\n')
        .map(|(index, _)| index + 1)
}

/// Counts UTF-8 characters by their first bytes, so invalid input still gets a count.
fn count_characters(bytes: &[u8]) -> usize {
    bytes.iter().filter(|byte| (**byte & 0xC0) != 0x80).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_are_one_based_and_count_characters() {
        let mut index = LineIndex::new("ab\n\u{e9}x\nlast".as_bytes());
        assert_eq!(index.position(0), (1, 1));
        assert_eq!(index.position(2), (1, 3));
        assert_eq!(index.position(3), (2, 1));
        assert_eq!(index.position(5), (2, 2));
        assert_eq!(index.position(7), (3, 1));
        assert_eq!(index.position(u64::MAX), (3, 5));
    }

    #[test]
    fn positions_of_utf_16_documents_count_their_decoded_text() {
        let mut input = vec![0xFF, 0xFE];
        input.extend("ab\n\u{e9}x".encode_utf16().flat_map(u16::to_le_bytes));
        let mut index = LineIndex::new(&input);
        assert_eq!(index.position(5), (2, 2));
    }

    #[test]
    fn offsets_out_of_order_give_the_same_positions() {
        let input = "a\u{e9}b c\u{e9}d\nx".as_bytes();
        let offsets: Vec<u64> = (0..=input.len())
            .map(|offset| u64::try_from(offset).unwrap_or(u64::MAX))
            .collect();
        let mut forward = LineIndex::new(input);
        let expected: Vec<_> = offsets
            .iter()
            .map(|offset| forward.position(*offset))
            .collect();
        let mut backward = LineIndex::new(input);
        for (offset, position) in offsets.iter().zip(&expected).rev() {
            assert_eq!(backward.position(*offset), *position);
        }
    }
}
