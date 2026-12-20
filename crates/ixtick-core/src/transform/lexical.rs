//! Building blocks shared by transformations: whitespace, digits, decimals and dates.

use jiff::civil;
use regex::Regex;

/// Compiles one of the constant patterns of this crate, anchored to the whole input.
pub(crate) fn pattern(source: &str) -> Regex {
    #[expect(
        clippy::expect_used,
        reason = "patterns are constants exercised by unit tests; a failure is a programming error"
    )]
    Regex::new(&format!("^(?:{source})$")).expect("constant pattern compiles")
}

/// Applies the XML Schema `collapse` whitespace facet.
pub(crate) fn collapse(input: &str) -> String {
    input
        .split([' ', '\t', '\n', '\r'])
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Replaces full-width (U+FF10 to U+FF19) digits with ASCII digits.
pub(crate) fn full_width_digits(input: &str) -> String {
    map_digits(input, '\u{FF10}')
}

/// Replaces Devanagari (U+0966 to U+096F) digits with ASCII digits.
pub(crate) fn devanagari_digits(input: &str) -> String {
    map_digits(input, '\u{0966}')
}

fn map_digits(input: &str, zero: char) -> String {
    input
        .chars()
        .map(|character| {
            let offset = u32::from(character).wrapping_sub(u32::from(zero));
            if offset < 10 {
                char::from_digit(offset, 10).unwrap_or(character)
            } else {
                character
            }
        })
        .collect()
}

/// The canonical `xs:decimal` form of a non-negative number given as its digits:
/// no leading zeros in the integer part, no trailing zeros in the fraction, and no
/// decimal point without a fraction. Characters other than ASCII digits are dropped.
/// Returns `None` when there are no digits at all.
pub(crate) fn canonical_decimal(integer: &str, fraction: &str) -> Option<String> {
    let integer: String = integer.chars().filter(char::is_ascii_digit).collect();
    let fraction: String = fraction.chars().filter(char::is_ascii_digit).collect();
    if integer.is_empty() && fraction.is_empty() {
        return None;
    }
    let integer = integer.trim_start_matches('0');
    let fraction = fraction.trim_end_matches('0');
    let integer = if integer.is_empty() { "0" } else { integer };
    Some(if fraction.is_empty() {
        integer.to_owned()
    } else {
        format!("{integer}.{fraction}")
    })
}

/// Expands a year written with one, two or four digits. Shorter years fall in
/// 2000 to 2099, as the transformation registry specifies.
pub(crate) fn year(digits: &str) -> Option<i16> {
    let value: i16 = digits.parse().ok()?;
    match digits.len() {
        1 | 2 => value.checked_add(2000),
        4 if value > 0 => Some(value),
        _ => None,
    }
}

pub(crate) fn number(digits: &str) -> Option<i8> {
    digits.parse().ok()
}

/// An `xs:date`, if the day exists.
pub(crate) fn xs_date(year: i16, month: i8, day: i8) -> Option<String> {
    civil::Date::new(year, month, day)
        .ok()
        .map(|date| date.to_string())
}

/// An `xs:gMonthDay`; 29 February is valid because the year is unknown.
pub(crate) fn xs_g_month_day(month: i8, day: i8) -> Option<String> {
    civil::Date::new(2000, month, day)
        .ok()
        .map(|_| format!("--{month:02}-{day:02}"))
}

/// An `xs:gYearMonth`.
pub(crate) fn xs_g_year_month(year: i16, month: i8) -> Option<String> {
    (1..=12)
        .contains(&month)
        .then(|| format!("{year:04}-{month:02}"))
}

const MONTHS_EN: &str = "January|February|March|April|May|June|July|August|September|October\
    |November|December|Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec\
    |JAN|FEB|MAR|APR|MAY|JUN|JUL|AUG|SEP|OCT|NOV|DEC|JANUARY|FEBRUARY|MARCH|APRIL|MAY|JUNE\
    |JULY|AUGUST|SEPTEMBER|OCTOBER|NOVEMBER|DECEMBER";

/// Compiles a pattern in which `MONTHS` stands for the English month names the
/// registry accepts: full names and three-letter abbreviations, in title case or
/// upper case.
pub(crate) fn english_pattern(source: &str) -> Regex {
    pattern(&source.replace("MONTHS", MONTHS_EN))
}

/// The number of an English month name accepted by [`english_pattern`].
pub(crate) fn english_month(name: &str) -> Option<i8> {
    const ABBREVIATIONS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let abbreviation = name.get(..3)?.to_ascii_lowercase();
    let index = ABBREVIATIONS
        .iter()
        .position(|candidate| *candidate == abbreviation)?;
    i8::try_from(index).ok()?.checked_add(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapse_trims_and_joins_xml_whitespace_only() {
        assert_eq!(collapse(" \t1,\r\n 234 \u{A0}"), "1, 234 \u{A0}");
        assert_eq!(collapse("   "), "");
    }

    #[test]
    fn maps_alternative_digits() {
        assert_eq!(full_width_digits("２０２６年３月"), "2026年3月");
        assert_eq!(devanagari_digits("३१-१२-२०२५"), "31-12-2025");
        assert_eq!(full_width_digits("abc"), "abc");
    }

    #[test]
    fn canonical_decimal_trims_zeros() {
        assert_eq!(
            canonical_decimal("001,234", "500").as_deref(),
            Some("1234.5")
        );
        assert_eq!(canonical_decimal("0", "000").as_deref(), Some("0"));
        assert_eq!(canonical_decimal("", "5").as_deref(), Some("0.5"));
        assert_eq!(canonical_decimal("000", "").as_deref(), Some("0"));
        assert_eq!(canonical_decimal(", ", ""), None);
    }

    #[test]
    fn expands_short_years_into_this_century() {
        assert_eq!(year("9"), Some(2009));
        assert_eq!(year("26"), Some(2026));
        assert_eq!(year("1999"), Some(1999));
        assert_eq!(year("0000"), None);
        assert_eq!(year("199"), None);
    }

    #[test]
    fn validates_calendar_values() {
        assert_eq!(xs_date(2024, 2, 29).as_deref(), Some("2024-02-29"));
        assert_eq!(xs_date(2025, 2, 29), None);
        assert_eq!(xs_g_month_day(2, 29).as_deref(), Some("--02-29"));
        assert_eq!(xs_g_month_day(4, 31), None);
        assert_eq!(xs_g_year_month(2026, 3).as_deref(), Some("2026-03"));
        assert_eq!(xs_g_year_month(2026, 13), None);
    }

    #[test]
    fn english_months_match_registry_casing() {
        let months = english_pattern("MONTHS");
        for name in ["January", "Sep", "SEP", "SEPTEMBER"] {
            assert!(months.is_match(name), "{name}");
        }
        for name in ["january", "Sept", "sep", "JANuary"] {
            assert!(!months.is_match(name), "{name}");
        }
        assert_eq!(english_month("SEPTEMBER"), Some(9));
        assert_eq!(english_month("Dec"), Some(12));
        assert_eq!(english_month("Xy"), None);
    }
}
