use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::transform::lexical::{canonical_decimal, full_width_digits, pattern};

static DOT_DECIMAL: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"([, \u{A0}0-9]*)(\.[ \u{A0}0-9]+)?"));
static COMMA_DECIMAL: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"([. \u{A0}0-9]*)(,[ \u{A0}0-9]+)?"));
static DOT_DECIMAL_APOS: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"([,'`´’′ \u{A0}0-9]*)(\.[ \u{A0}0-9]+)?"));
static COMMA_DECIMAL_APOS: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"([.'`´’′ \u{A0}0-9]*)(,[ \u{A0}0-9]+)?"));
static UNIT_DECIMAL: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"([0-9.,，]+)[^0-9.,，][^0-9]*([0-9]{1,2})[^0-9]*"));
static UNIT_DECIMAL_APOS: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"([0-9.,，'`´’′＇]+)[^0-9.,，'`´’′＇][^0-9]*([0-9]{1,2})[^0-9]*"));

/// `num-dot-decimal`: digits with optional comma, space or no-break space
/// separators, and an optional dot before the fraction.
pub(super) fn dot_decimal(input: &str) -> Option<String> {
    separated(&DOT_DECIMAL, input)
}

/// `num-comma-decimal`: as [`dot_decimal`] with the roles of dot and comma swapped.
pub(super) fn comma_decimal(input: &str) -> Option<String> {
    separated(&COMMA_DECIMAL, input)
}

/// `num-dot-decimal-apos`: as [`dot_decimal`], also accepting apostrophes as digit
/// separators.
pub(super) fn dot_decimal_apos(input: &str) -> Option<String> {
    separated(&DOT_DECIMAL_APOS, input)
}

/// `num-comma-decimal-apos`: as [`comma_decimal`], also accepting apostrophes as
/// digit separators.
pub(super) fn comma_decimal_apos(input: &str) -> Option<String> {
    separated(&COMMA_DECIMAL_APOS, input)
}

/// `num-unit-decimal`: a major unit and up to two digits of hundredths, each followed
/// by a unit name, such as `3.000 euro 5 cent` or `３，０００円５銭`.
pub(super) fn unit_decimal(input: &str) -> Option<String> {
    with_unit(&UNIT_DECIMAL, input)
}

/// `num-unit-decimal-apos`: as [`unit_decimal`], also accepting apostrophes as digit
/// separators.
pub(super) fn unit_decimal_apos(input: &str) -> Option<String> {
    with_unit(&UNIT_DECIMAL_APOS, input)
}

fn separated(pattern: &Regex, input: &str) -> Option<String> {
    let captures = pattern.captures(input)?;
    canonical_decimal(group(&captures, 1), group(&captures, 2))
}

fn with_unit(pattern: &Regex, input: &str) -> Option<String> {
    let input = full_width_digits(input);
    let captures = pattern.captures(&input)?;
    let integer = group(&captures, 1);
    if !integer.chars().any(|character| character.is_ascii_digit()) {
        return None;
    }
    canonical_decimal(integer, &format!("{:0>2}", group(&captures, 2)))
}

fn group<'h>(captures: &Captures<'h>, index: usize) -> &'h str {
    captures.get(index).map_or("", |group| group.as_str())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rust_decimal::Decimal;

    use super::*;

    #[test]
    fn dot_decimal_accepts_separators_and_canonicalizes() {
        let cases = [
            ("1,234,567.890", "1234567.89"),
            ("1 234\u{A0}567", "1234567"),
            ("0.50", "0.5"),
            (".5", "0.5"),
            ("007", "7"),
            ("0", "0"),
            ("12.3 4", "12.34"),
        ];
        for (input, expected) in cases {
            assert_eq!(dot_decimal(input).as_deref(), Some(expected), "{input}");
        }
    }

    #[test]
    fn dot_decimal_rejects_signs_exponents_and_bad_separators() {
        for input in [
            "", ",", "-1", "+1", "1e3", "1.", "1.2.3", "1.2,3", "$1", "1'234",
        ] {
            assert_eq!(dot_decimal(input), None, "{input}");
        }
    }

    #[test]
    fn comma_decimal_swaps_separators() {
        assert_eq!(comma_decimal("1.234.567,80").as_deref(), Some("1234567.8"));
        assert_eq!(comma_decimal("1,2,3"), None);
    }

    #[test]
    fn apostrophe_variants_accept_apostrophe_separators() {
        assert_eq!(
            dot_decimal_apos("1'234’567′8`9´0.5").as_deref(),
            Some("1234567890.5")
        );
        assert_eq!(comma_decimal_apos("1'234,5").as_deref(), Some("1234.5"));
        assert_eq!(dot_decimal_apos("1.2'3"), None);
    }

    #[test]
    fn unit_decimal_reads_major_and_minor_units() {
        let cases = [
            ("3.000 euro 5 cent", "3000.05"),
            ("3,000 dollars 50 cents", "3000.5"),
            ("３，０００円５銭", "3000.05"),
            ("12 EUR 00", "12"),
        ];
        for (input, expected) in cases {
            assert_eq!(unit_decimal(input).as_deref(), Some(expected), "{input}");
        }
        for input in ["3000", "3 euro 123 cent", ", euro 5", "euro 5"] {
            assert_eq!(unit_decimal(input), None, "{input}");
        }
        assert_eq!(
            unit_decimal_apos("1'000 CHF 5 Rp").as_deref(),
            Some("1000.05")
        );
    }

    fn group_thousands(integer: u64, separator: char) -> String {
        let digits = integer.to_string();
        let mut grouped = String::new();
        for (index, digit) in digits.chars().enumerate() {
            if index > 0 && (digits.len() - index).is_multiple_of(3) {
                grouped.push(separator);
            }
            grouped.push(digit);
        }
        grouped
    }

    proptest! {
        #[test]
        fn dot_decimal_preserves_any_grouped_value(
            integer in 0u64..1_000_000_000_000_000_000,
            fraction in proptest::option::of("[0-9]{1,10}"),
            separator in prop::sample::select(vec![',', ' ', '\u{A0}']),
        ) {
            let mut text = group_thousands(integer, separator);
            let mut plain = integer.to_string();
            if let Some(fraction) = &fraction {
                text.push('.');
                text.push_str(fraction);
                plain.push('.');
                plain.push_str(fraction);
            }
            let output = dot_decimal(&text).unwrap();
            prop_assert_eq!(output.parse::<Decimal>().unwrap(), plain.parse::<Decimal>().unwrap());
            prop_assert!(!output.contains('.') || !output.ends_with('0'));
        }

        #[test]
        fn comma_decimal_mirrors_dot_decimal(integer in 0u64..=u64::MAX, fraction in "[0-9]{1,10}") {
            let dot = format!("{},{}", group_thousands(integer, '.'), fraction);
            let comma = format!("{}.{}", group_thousands(integer, ','), fraction);
            prop_assert_eq!(comma_decimal(&dot), dot_decimal(&comma));
        }

        #[test]
        fn number_transformations_never_panic(input in "\\PC{0,40}") {
            for transform in [dot_decimal, comma_decimal, dot_decimal_apos, comma_decimal_apos, unit_decimal, unit_decimal_apos] {
                if let Some(output) = transform(&input) {
                    prop_assert!(output.chars().all(|c| c.is_ascii_digit() || c == '.'), "{}", output);
                }
            }
        }
    }
}
