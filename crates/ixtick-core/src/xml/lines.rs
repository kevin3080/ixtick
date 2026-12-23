//! Lines and columns for the byte offsets ixtick reports in a document.

use super::encoding::{Encoding, detect};

/// A place in a document: a line and a column, both counted from one.
///
/// ```
/// use ixtick_core::{LineColumn, line_columns};
///
/// assert_eq!(line_columns(b"<a>\n<b/></a>", &[4]), [LineColumn { line: 2, column: 1 }]);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LineColumn {
    /// The line, counted from one.
    pub line: usize,
    /// The column, counted from one in characters, not bytes.
    pub column: usize,
}

/// The line and column of each of `offsets`, byte offsets in `input` such as those of
/// [`Error`](crate::Error), [`Finding`](crate::Finding) and
/// [`InlineSource`](crate::InlineSource), in the order given.
///
/// Columns count characters, not bytes, in UTF-8 and UTF-16 alike: a character outside
/// the Basic Multilingual Plane is one column, although it takes four bytes in either
/// encoding. A line ends at a line feed, a carriage return, or both together, as XML
/// ends lines. A byte order mark takes no column, and an offset past the end of the
/// input is the end of the input.
///
/// The input is walked once whatever the number of offsets, so the cost is linear in
/// the input plus `O(k log k)` for `k` offsets. Input in an encoding ixtick does not
/// read is counted as UTF-8.
///
/// ```
/// use ixtick_core::{LineColumn, line_columns};
///
/// let text = "<a>\r\nañ😀<b/></a>";
/// let mut utf16 = vec![0xFF, 0xFE];
/// utf16.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
/// let b = text.find("<b").unwrap() as u64;
/// let place = LineColumn { line: 2, column: 4 };
/// assert_eq!(line_columns(text.as_bytes(), &[b]), [place]);
/// assert_eq!(line_columns(&utf16, &[2 + 2 * 9]), [place]);
/// ```
#[must_use]
pub fn line_columns(input: &[u8], offsets: &[u64]) -> Vec<LineColumn> {
    let (units, start) = match detect(input) {
        Ok((Encoding::Utf8, _)) | Err(_) => (Units::Utf8, utf8_bom(input)),
        Ok((encoding, skip)) => (Units::Utf16(encoding), skip),
    };
    let mut order: Vec<usize> = (0..offsets.len()).collect();
    order.sort_unstable_by_key(|index| offsets.get(*index));
    let mut places = vec![LineColumn { line: 1, column: 1 }; offsets.len()];
    let mut walk = Walk {
        units,
        position: start,
        line: 1,
        characters: 0,
        after_return: false,
    };
    for index in order {
        let target = offsets
            .get(index)
            .and_then(|offset| usize::try_from(*offset).ok())
            .unwrap_or(usize::MAX);
        walk.advance(input, target);
        if let Some(place) = places.get_mut(index) {
            *place = LineColumn {
                line: walk.line,
                column: walk.characters.saturating_add(1),
            };
        }
    }
    places
}

fn utf8_bom(input: &[u8]) -> usize {
    if input.starts_with(&[0xEF, 0xBB, 0xBF]) {
        3
    } else {
        0
    }
}

#[derive(Clone, Copy)]
enum Units {
    Utf8,
    Utf16(Encoding),
}

impl Units {
    fn width(self) -> usize {
        match self {
            Self::Utf8 => 1,
            Self::Utf16(_) => 2,
        }
    }

    /// The code unit at `position`, if a whole one is there.
    fn at(self, input: &[u8], position: usize) -> Option<u16> {
        match self {
            Self::Utf8 => input.get(position).copied().map(u16::from),
            Self::Utf16(encoding) => {
                let pair = input.get(position..position.checked_add(2)?)?;
                let pair = [*pair.first()?, *pair.get(1)?];
                Some(match encoding {
                    Encoding::Utf16Be => u16::from_be_bytes(pair),
                    Encoding::Utf8 | Encoding::Utf16Le => u16::from_le_bytes(pair),
                })
            }
        }
    }

    /// Whether `unit` starts a character rather than continuing one.
    fn starts_character(self, unit: u16) -> bool {
        match self {
            Self::Utf8 => unit & 0xC0 != 0x80,
            Self::Utf16(_) => !(0xDC00..=0xDFFF).contains(&unit),
        }
    }
}

struct Walk {
    units: Units,
    position: usize,
    line: usize,
    /// The characters read since the start of the line.
    characters: usize,
    after_return: bool,
}

impl Walk {
    /// Reads the code units that end at or before `target`.
    fn advance(&mut self, input: &[u8], target: usize) {
        let width = self.units.width();
        while self.position.saturating_add(width) <= target {
            let Some(unit) = self.units.at(input, self.position) else {
                return;
            };
            self.read(unit);
            self.position = self.position.saturating_add(width);
        }
    }

    fn read(&mut self, unit: u16) {
        let starts_line = match unit {
            0x0A => !self.after_return,
            0x0D => true,
            _ => false,
        };
        if starts_line {
            self.line = self.line.saturating_add(1);
            self.characters = 0;
        } else if unit != 0x0A && self.units.starts_character(unit) {
            self.characters = self.characters.saturating_add(1);
        }
        self.after_return = unit == 0x0D;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str, big_endian: bool, bom: bool) -> Vec<u8> {
        bom.then_some(0xFEFF)
            .into_iter()
            .chain(text.encode_utf16())
            .flat_map(|unit| {
                if big_endian {
                    unit.to_be_bytes()
                } else {
                    unit.to_le_bytes()
                }
            })
            .collect()
    }

    fn place(line: usize, column: usize) -> LineColumn {
        LineColumn { line, column }
    }

    #[test]
    fn columns_count_characters_and_lines_end_as_xml_ends_them() {
        let text = "ab\ncé😀x\r\ny\rz";
        let offsets: Vec<u64> = ["b", "x", "y", "z", "\n"]
            .iter()
            .filter_map(|needle| text.find(needle))
            .map(|offset| offset as u64)
            .collect();
        assert_eq!(
            line_columns(text.as_bytes(), &offsets),
            [
                place(1, 2),
                place(2, 4),
                place(3, 1),
                place(4, 1),
                place(1, 3)
            ]
        );
    }

    /// The offset of each character of `text` written in UTF-16 after `skip` bytes.
    fn utf16_offsets(text: &str, skip: usize) -> Vec<u64> {
        let mut units = 0;
        text.chars()
            .map(|character| {
                let offset = skip + 2 * units;
                units += character.len_utf16();
                offset as u64
            })
            .collect()
    }

    #[test]
    fn utf_16_gives_the_places_utf_8_gives() {
        let text = "<?xml version='1.0'?>\n<a>é😀\r\n<b/></a>";
        let utf8: Vec<u64> = text.char_indices().map(|(at, _)| at as u64).collect();
        let expected = line_columns(text.as_bytes(), &utf8);
        for (big_endian, bom) in [(false, false), (false, true), (true, false), (true, true)] {
            let input = utf16(text, big_endian, bom);
            let offsets = utf16_offsets(text, if bom { 2 } else { 0 });
            assert_eq!(line_columns(&input, &offsets), expected);
        }
    }

    #[test]
    fn places_come_in_the_order_of_the_offsets() {
        let text = b"a\nb\nc";
        assert_eq!(
            line_columns(text, &[4, 0, 2, 4]),
            [place(3, 1), place(1, 1), place(2, 1), place(3, 1)]
        );
    }

    #[test]
    fn a_byte_order_mark_takes_no_column_and_offsets_past_the_end_stop_there() {
        let text = "\u{FEFF}ab".as_bytes();
        assert_eq!(
            line_columns(text, &[0, 3, 4, u64::MAX]),
            [place(1, 1), place(1, 1), place(1, 2), place(1, 3)]
        );
        assert_eq!(line_columns(b"", &[0, 9]), [place(1, 1), place(1, 1)]);
    }

    #[test]
    fn malformed_input_still_gives_places() {
        let mut odd = utf16("a\nb", false, true);
        odd.push(b'x');
        assert_eq!(line_columns(&odd, &[6, 99]), [place(2, 1), place(2, 2)]);
        assert_eq!(line_columns(&[0xFF, 0xFE, 0, 0, b'<'], &[5]), [place(1, 6)]);
        assert_eq!(line_columns(&[0x80, 0xC3, b'\n'], &[3]), [place(2, 1)]);
    }
}
