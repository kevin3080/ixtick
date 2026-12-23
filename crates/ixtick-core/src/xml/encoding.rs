//! The encoding of an XML document: detected from its first bytes, decoded to UTF-8
//! before parsing, and checked against the encoding its declaration names.
//!
//! ixtick reads UTF-8 and UTF-16. A declaration of US-ASCII, ISO-8859-1 or
//! windows-1252 is accepted only for a document whose bytes are all ASCII, where every
//! one of them means the same as in UTF-8: no other encoding is ever decoded.

use std::borrow::Cow;

use crate::{
    error::{Error, Result},
    limits::{Limit, Limits},
};

/// The most characters of a declared encoding name an error shows.
const SHOWN_NAME: usize = 64;

/// The encodings ixtick decodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Encoding {
    Utf8,
    Utf16Le,
    Utf16Be,
}

impl Encoding {
    fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf16Be => "UTF-16BE",
        }
    }
}

/// A document decoded to UTF-8, with the encoding it was detected in. The text of a
/// UTF-8 document is the input itself; that of a UTF-16 one is decoded without its
/// byte order mark, so the readers find positions in the decoded text and
/// [`Document::translate`] turns them into byte offsets in the input.
#[derive(Debug)]
pub(crate) struct Document<'i> {
    text: Cow<'i, [u8]>,
    encoding: Encoding,
    /// The length of the byte order mark the decoded text leaves out.
    skip: usize,
}

impl<'i> Document<'i> {
    /// Detects the encoding of `input` and decodes it, failing when the input or the
    /// decoded text is larger than [`Limits::max_document_bytes`].
    pub(crate) fn decode(input: &'i [u8], limits: &Limits) -> Result<Self> {
        limits.check(Limit::DocumentBytes, input.len())?;
        let (encoding, skip) = detect(input)?;
        let text = match encoding {
            Encoding::Utf8 => Cow::Borrowed(input),
            Encoding::Utf16Le | Encoding::Utf16Be => {
                Cow::Owned(decode_utf16(input, skip, encoding, limits)?.into_bytes())
            }
        };
        Ok(Self {
            text,
            encoding,
            skip,
        })
    }

    /// Turns `positions`, byte offsets in the decoded text, into byte offsets in the
    /// input, in one pass over the text whatever their number: they are sorted, and
    /// the text is walked once from each to the next. A position past the end of the
    /// text becomes the length of the input.
    pub(crate) fn translate<'p>(&self, positions: impl IntoIterator<Item = &'p mut u64>) {
        if self.encoding == Encoding::Utf8 {
            return;
        }
        let mut positions: Vec<&mut u64> = positions.into_iter().collect();
        positions.sort_unstable_by_key(|position| **position);
        let (mut from, mut units) = (0_usize, 0_usize);
        for position in positions {
            let to = usize::try_from(*position)
                .unwrap_or(usize::MAX)
                .min(self.text.len());
            units = units.saturating_add(utf16_units(self.text.get(from..to).unwrap_or_default()));
            from = to;
            *position = offset(self.skip.saturating_add(units.saturating_mul(2)));
        }
    }

    /// `error` with its position, if it has one, turned into a byte offset in the
    /// input.
    pub(crate) fn locate(&self, mut error: Error) -> Error {
        self.translate(error.position_mut());
        error
    }

    /// The document as UTF-8.
    pub(crate) fn text(&self) -> &[u8] {
        &self.text
    }

    /// Converts the document into its UTF-8 text.
    pub(crate) fn into_text(self) -> Cow<'i, [u8]> {
        self.text
    }

    /// Checks the encoding a document declares, `declared`, against the one it was
    /// detected in. The error names the declared encoding only when it is a valid
    /// encoding name, so that it never carries other text from the document, and cut
    /// to [`SHOWN_NAME`] characters, so that a long one cannot make it large.
    pub(crate) fn check_declared(&self, declared: &str, position: u64) -> Result<()> {
        let error = |message: String| Error::Xml { message, position };
        let shown = match declared.get(..SHOWN_NAME) {
            _ if !is_encoding_name(declared) => Cow::Borrowed("with an invalid name"),
            Some(start) if start.len() < declared.len() => Cow::Owned(format!("{start}…")),
            _ => Cow::Borrowed(declared),
        };
        let detected = self.encoding;
        let matches = match declared.to_ascii_uppercase().as_str() {
            "UTF-8" => detected == Encoding::Utf8,
            "UTF-16" => detected != Encoding::Utf8,
            "UTF-16LE" => detected == Encoding::Utf16Le,
            "UTF-16BE" => detected == Encoding::Utf16Be,
            "US-ASCII" | "ASCII" | "ISO-8859-1" | "WINDOWS-1252" => {
                if detected == Encoding::Utf8 && !is_ascii(self.text()) {
                    return Err(error(format!(
                        "the document declares the encoding {shown} and holds bytes outside \
                         ASCII, which ixtick does not decode: it reads UTF-8 and UTF-16"
                    )));
                }
                detected == Encoding::Utf8
            }
            _ => {
                return Err(error(format!(
                    "documents in the encoding {shown} are not supported: ixtick reads UTF-8 \
                     and UTF-16"
                )));
            }
        };
        if matches {
            Ok(())
        } else {
            Err(error(format!(
                "the document declares the encoding {shown} but is in {}",
                detected.name()
            )))
        }
    }
}

/// The encoding of `input` and the length of its byte order mark, if any.
pub(super) fn detect(input: &[u8]) -> Result<(Encoding, usize)> {
    let unsupported = |message: &str| Error::Xml {
        message: message.to_owned(),
        position: 0,
    };
    match input {
        [0xFF, 0xFE, 0x00, 0x00, ..]
        | [0x00, 0x00, 0xFE, 0xFF, ..]
        | [0x3C, 0x00, 0x00, 0x00, ..]
        | [0x00, 0x00, 0x00, 0x3C, ..] => Err(unsupported(
            "documents in UTF-32 are not supported: ixtick reads UTF-8 and UTF-16",
        )),
        [0xFF, 0xFE, ..] => Ok((Encoding::Utf16Le, 2)),
        [0xFE, 0xFF, ..] => Ok((Encoding::Utf16Be, 2)),
        [b'<', 0x00, b'?', 0x00, ..] => Ok((Encoding::Utf16Le, 0)),
        [0x00, b'<', 0x00, b'?', ..] => Ok((Encoding::Utf16Be, 0)),
        [first, 0x00, ..] | [0x00, first, ..] if *first != 0x00 => Err(unsupported(
            "the document looks like UTF-16 without a byte order mark or an XML declaration, \
             which UTF-16 documents need",
        )),
        _ => Ok((Encoding::Utf8, 0)),
    }
}

/// Decodes the UTF-16 `input` after its first `skip` bytes, failing as soon as the
/// decoded text is larger than [`Limits::max_document_bytes`]: a character takes up to
/// three bytes in UTF-8 against two in UTF-16, so a document within the limit may not
/// be once decoded.
fn decode_utf16(input: &[u8], skip: usize, encoding: Encoding, limits: &Limits) -> Result<String> {
    let body = input.get(skip..).unwrap_or_default();
    let (units, odd) = body.as_chunks::<2>();
    if !odd.is_empty() {
        return Err(Error::Xml {
            message: "the UTF-16 document has an odd number of bytes".to_owned(),
            position: offset(input.len().saturating_sub(1)),
        });
    }
    let units = units.iter().map(|pair| match encoding {
        Encoding::Utf16Be => u16::from_be_bytes(*pair),
        Encoding::Utf8 | Encoding::Utf16Le => u16::from_le_bytes(*pair),
    });
    let mut text = String::with_capacity(body.len());
    let mut decoded_units = 0_usize;
    for character in char::decode_utf16(units) {
        let Ok(character) = character else {
            return Err(Error::Xml {
                message: "the UTF-16 document holds an unpaired surrogate".to_owned(),
                position: offset(skip.saturating_add(decoded_units.saturating_mul(2))),
            });
        };
        text.push(character);
        decoded_units = decoded_units.saturating_add(character.len_utf16());
        limits.check(Limit::DocumentBytes, text.len())?;
    }
    Ok(text)
}

/// The number of UTF-16 code units of the UTF-8 `text`: one for each character, and a
/// second one for each character outside the Basic Multilingual Plane, whose UTF-8 form
/// starts with a byte of `0xF0` or more. Counted without branching so that a large
/// document stays cheap.
fn utf16_units(text: &[u8]) -> usize {
    text.iter()
        .map(|byte| usize::from(byte & 0xC0 != 0x80).wrapping_add(usize::from(*byte >= 0xF0)))
        .fold(0, usize::wrapping_add)
}

/// Whether every byte of `text` is ASCII, checked without branching so that the check
/// of a large document stays cheap.
fn is_ascii(text: &[u8]) -> bool {
    text.iter().fold(0, |high, byte| high | byte) < 0x80
}

/// Whether `name` is an encoding name as XML 1.0 defines it (`EncName`).
fn is_encoding_name(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && characters.all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')
        })
}

fn offset(position: usize) -> u64 {
    u64::try_from(position).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a test fails loudly on purpose")]

    use super::*;

    fn utf16(text: &str, encoding: Encoding, bom: bool) -> Vec<u8> {
        let mut bytes = Vec::new();
        let units = bom.then_some(0xFEFF).into_iter().chain(text.encode_utf16());
        for unit in units {
            match encoding {
                Encoding::Utf16Be => bytes.extend(unit.to_be_bytes()),
                Encoding::Utf8 | Encoding::Utf16Le => bytes.extend(unit.to_le_bytes()),
            }
        }
        bytes
    }

    fn message(result: Result<Document<'_>>) -> String {
        match result {
            Err(Error::Xml { message, .. }) => message,
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn decodes_utf_16_in_either_byte_order_without_its_byte_order_mark() {
        let limits = Limits::default();
        for encoding in [Encoding::Utf16Le, Encoding::Utf16Be] {
            for bom in [true, false] {
                let input = utf16("<?xml version='1.0'?><a>café 😀</a>", encoding, bom);
                let document = Document::decode(&input, &limits).unwrap();
                assert_eq!(
                    document.text(),
                    "<?xml version='1.0'?><a>café 😀</a>".as_bytes()
                );
                assert_eq!(document.encoding, encoding);
            }
        }
    }

    #[test]
    fn translates_positions_in_the_decoded_text_into_offsets_in_the_input() {
        let text = "<?x?><a>é😀\r\n<b/>表</a>";
        let cases = [
            (Encoding::Utf16Le, true),
            (Encoding::Utf16Le, false),
            (Encoding::Utf16Be, true),
            (Encoding::Utf16Be, false),
        ];
        for (encoding, bom) in cases {
            let input = utf16(text, encoding, bom);
            let document = Document::decode(&input, &Limits::default()).unwrap();
            let (mut positions, mut expected) = in_input(text, if bom { 2 } else { 0 });
            positions.reverse();
            expected.reverse();
            positions.push(u64::MAX);
            expected.push(input.len() as u64);
            document.translate(&mut positions);
            assert_eq!(positions, expected, "{encoding:?}, byte order mark {bom}");
        }
    }

    /// The offset of each character of `text` in UTF-8, and in UTF-16 after `skip`
    /// bytes.
    fn in_input(text: &str, skip: usize) -> (Vec<u64>, Vec<u64>) {
        let mut units = 0;
        text.char_indices()
            .map(|(at, character)| {
                let offset = skip + 2 * units;
                units += character.len_utf16();
                (at as u64, offset as u64)
            })
            .unzip()
    }

    #[test]
    fn utf_8_positions_and_errors_without_one_are_left_as_they_are() {
        let document = Document::decode("<a>é</a>".as_bytes(), &Limits::default()).unwrap();
        let mut positions = [5_u64, 1];
        document.translate(&mut positions);
        assert_eq!(positions, [5, 1]);
        let input = utf16("<a/>", Encoding::Utf16Le, true);
        let document = Document::decode(&input, &Limits::default()).unwrap();
        let error = Error::InvalidUrl { url: "x".into() };
        assert_eq!(document.locate(error.clone()), error);
        let located = document.locate(Error::DuplicateId {
            id: "x".into(),
            position: 3,
        });
        assert!(matches!(located, Error::DuplicateId { position: 8, .. }));
    }

    #[test]
    fn leaves_utf_8_as_it_is() {
        let input = "\u{FEFF}<a>café</a>".as_bytes();
        let document = Document::decode(input, &Limits::default()).unwrap();
        assert!(matches!(document.text, Cow::Borrowed(text) if text == input));
    }

    #[test]
    fn rejects_malformed_or_unsupported_input_with_a_clear_message() {
        let limits = Limits::default();
        let mut odd = utf16("<a/>", Encoding::Utf16Le, true);
        odd.push(b'x');
        let mut lone = utf16("<a>", Encoding::Utf16Le, true);
        lone.extend(0xD800_u16.to_le_bytes());
        let cases: [(&[u8], &str); 5] = [
            (&odd, "odd number of bytes"),
            (&lone, "unpaired surrogate"),
            (&[0xFF, 0xFE, 0x00, 0x00, b'<', 0, 0, 0], "UTF-32"),
            (&[0x00, 0x00, 0x00, b'<'], "UTF-32"),
            (
                &utf16("<a/>", Encoding::Utf16Le, false),
                "without a byte order mark",
            ),
        ];
        for (input, expected) in cases {
            let found = message(Document::decode(input, &limits));
            assert!(found.contains(expected), "{expected}: {found}");
        }
    }

    #[test]
    fn decoded_text_is_held_to_the_document_limit() {
        let input = utf16(&"表".repeat(100), Encoding::Utf16Le, true);
        let limits = Limits {
            max_document_bytes: 250,
            ..Limits::default()
        };
        assert!(matches!(
            Document::decode(&input, &limits),
            Err(Error::LimitExceeded {
                limit: Limit::DocumentBytes,
                actual: 252,
                max: 250
            })
        ));
    }

    #[test]
    fn declared_encodings_must_match_and_be_supported() {
        let limits = Limits::default();
        let utf8 = Document::decode(b"<a/>", &limits).unwrap();
        let latin = Document::decode("<a>é</a>".as_bytes(), &limits).unwrap();
        let utf16le = utf16("<a/>", Encoding::Utf16Le, true);
        let utf16le = Document::decode(&utf16le, &limits).unwrap();
        for (document, declared) in [
            (&utf8, "utf-8"),
            (&utf8, "US-ASCII"),
            (&utf8, "ascii"),
            (&utf8, "ISO-8859-1"),
            (&utf8, "windows-1252"),
            (&latin, "UTF-8"),
            (&utf16le, "UTF-16"),
            (&utf16le, "utf-16le"),
        ] {
            assert_eq!(document.check_declared(declared, 0), Ok(()), "{declared}");
        }
        for (document, declared, expected) in [
            (
                &utf8,
                "UTF-16",
                "declares the encoding UTF-16 but is in UTF-8",
            ),
            (
                &utf16le,
                "UTF-8",
                "declares the encoding UTF-8 but is in UTF-16LE",
            ),
            (&utf16le, "UTF-16BE", "but is in UTF-16LE"),
            (&utf16le, "US-ASCII", "but is in UTF-16LE"),
            (
                &latin,
                "ISO-8859-1",
                "encoding ISO-8859-1 and holds bytes outside ASCII",
            ),
            (&utf8, "Shift_JIS", "encoding Shift_JIS are not supported"),
            (
                &utf8,
                "x\u{202E}",
                "encoding with an invalid name are not supported",
            ),
        ] {
            let found = document.check_declared(declared, 0);
            let message = match &found {
                Err(Error::Xml { message, .. }) => message.as_str(),
                _ => "",
            };
            assert!(message.contains(expected), "{declared}: {found:?}");
        }
    }

    #[test]
    fn long_encoding_names_are_cut_in_errors() {
        let document = Document::decode(b"<a/>", &Limits::default()).unwrap();
        let name = format!("x{}", "y".repeat(70_000));
        let message = match document.check_declared(&name, 0) {
            Err(Error::Xml { message, .. }) => message,
            other => format!("{other:?}"),
        };
        let shown = format!("x{}…", "y".repeat(63));
        assert_eq!(
            message,
            format!(
                "documents in the encoding {shown} are not supported: ixtick reads UTF-8 and UTF-16"
            )
        );
    }
}
