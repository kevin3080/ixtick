//! Country names, mapped to ISO 3166-1 codes (`countrynameen`) and to EDGAR state
//! and country codes (`edgarprovcountryen`).
//!
//! The tables are in `data/`, one entry per line: the code, a tab and the name, in the
//! registry's order, because the first matching name wins.
//!
//! Names are written in a compact notation that [`expand`] turns into patterns: a
//! space stands for any run of whitespace, and an uppercase ASCII letter that does
//! not follow another letter also matches its lowercase form, so `New Zealand` accepts
//! `new zealand`. A backslash keeps such a letter uppercase only, as in `\U[.]?\S[.]?`.
//! Character classes and other pattern syntax are kept as written.

use std::sync::LazyLock;

use regex::RegexSet;

use super::names::{code, patterns};

const COUNTRY_CODES: &str = include_str!("data/countries.tsv");
const EDGAR_CODES: &str = include_str!("data/edgar_locations.tsv");

static COUNTRIES: LazyLock<(Vec<(String, &str)>, RegexSet)> =
    LazyLock::new(|| expanded(COUNTRY_CODES));
static EDGAR_LOCATIONS: LazyLock<(Vec<(String, &str)>, RegexSet)> =
    LazyLock::new(|| expanded(EDGAR_CODES));

/// `countrynameen`: the ISO 3166-1 alpha-2 code of a country, such as `CO` for
/// `Republic of Colombia`.
pub(super) fn country(input: &str) -> Option<String> {
    let (table, patterns) = &*COUNTRIES;
    code(patterns, table, input)
}

/// `edgarprovcountryen`: the EDGAR code of a U.S. territory, Canadian province or
/// country, such as `F8` for `Colombia` or `A0` for `Alberta`.
pub(super) fn edgar_location(input: &str) -> Option<String> {
    let (table, patterns) = &*EDGAR_LOCATIONS;
    code(patterns, table, input)
}

fn expanded(data: &'static str) -> (Vec<(String, &'static str)>, RegexSet) {
    let table: Vec<_> = data
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(code, notation)| (expand(notation), code))
        .collect();
    let patterns = patterns(&table);
    (table, patterns)
}

/// Turns a name written in the notation described in the module documentation into a
/// pattern.
fn expand(notation: &str) -> String {
    let mut pattern = String::new();
    let mut previous = ' ';
    let mut in_class = false;
    let mut characters = notation.chars();
    while let Some(character) = characters.next() {
        match character {
            _ if in_class => {
                in_class = character != ']';
                pattern.push(character);
            }
            '\\' => {
                let Some(escaped) = characters.next() else {
                    break;
                };
                if !escaped.is_ascii_uppercase() {
                    pattern.push('\\');
                }
                pattern.push(escaped);
                previous = escaped;
                continue;
            }
            '[' => {
                in_class = true;
                pattern.push(character);
            }
            ' ' => pattern.push_str(r"\s+"),
            _ if character.is_ascii_uppercase() && !previous.is_alphabetic() => {
                pattern.extend(['[', character, character.to_ascii_lowercase(), ']']);
            }
            _ => pattern.push(character),
        }
        previous = character;
    }
    pattern
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_the_notation() {
        let cases = [
            (
                "((The )?Republic Of )?Colombia",
                r"(([Tt]he\s+)?[Rr]epublic\s+[Oo]f\s+)?[Cc]olombia",
            ),
            ("Guinea-Bissau", r"[Gg]uinea-[Bb]issau"),
            ("C[ôo]te d['’]Ivoire", r"[Cc][ôo]te\s+d['’][Ii]voire"),
            ("Great [BBb]ritain", r"[Gg]reat\s+[BBb]ritain"),
            (r"\U[.]?\S[.]?\A[.]?", "U[.]?S[.]?A[.]?"),
            (r"\UAE", "UAE"),
            (r"\U([.]\s*)?\S[.]? Virgin", r"U([.]\s*)?S[.]?\s+[Vv]irgin"),
        ];
        for (notation, expected) in cases {
            assert_eq!(expand(notation), expected, "{notation}");
        }
    }

    #[test]
    fn tables_are_complete() {
        for (data, entries) in [(COUNTRY_CODES, 249), (EDGAR_CODES, 260)] {
            assert_eq!(data.lines().count(), entries);
            assert_eq!(expanded(data).0.len(), entries);
        }
        assert_eq!(COUNTRIES.1.len(), 249);
        assert_eq!(EDGAR_LOCATIONS.1.len(), 260);
    }

    #[test]
    fn countries() {
        let cases = [
            ("Colombia", "CO"),
            ("The Republic of Colombia", "CO"),
            ("United Mexican States", "MX"),
            ("España", "ES"),
            ("Côte d’Ivoire", "CI"),
            ("U.S.A.", "US"),
            ("USA", "US"),
            ("United Kingdom of Great Britain and Northern Ireland", "GB"),
            ("Türkiye", "TR"),
        ];
        for (input, expected) in cases {
            assert_eq!(country(input).as_deref(), Some(expected), "{input}");
        }
        for input in ["Atlantis", "usa", "\u{A0}Colombia"] {
            assert_eq!(country(input), None, "{input}");
        }
    }

    #[test]
    fn edgar_locations() {
        let cases = [
            ("Colombia", "F8"),
            ("Cayman Islands", "E9"),
            ("Alberta, Canada", "A0"),
            ("Québec", "A8"),
            ("U.S. Virgin Islands", "VI"),
            ("Virgin Islands, U.S.", "VI"),
        ];
        for (input, expected) in cases {
            assert_eq!(edgar_location(input).as_deref(), Some(expected), "{input}");
        }
        assert_eq!(edgar_location("Delaware"), None);
    }
}
