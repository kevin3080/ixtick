//! English number words, as accepted by `numwordsen` and `durwordsen`.
//!
//! The grammar is built from named parts instead of one long pattern: numbers below
//! twenty, tens, digits, hundreds, and groups of thousands up to quintillions.

use std::sync::LazyLock;

use regex::Regex;

use crate::transform::lexical::pattern;

const DASH: &str = r"[\u{058A}\u{05BE}\u{2010}-\u{2015}\u{FE58}\u{FE63}\u{FF0D}-]";
const ONE_TO_NINETEEN: &str = r"(?:[Oo]ne|[Tt](?:wo|hree|en|welve|hirteen)|[Ff](?:our(?:teen)?|ive|ifteen)|[Ss](?:ix(?:teen)?|even(?:teen)?)|[Ee](?:ight(?:een)?|leven)|[Nn]ine(?:teen)?)";
const TENS: &str =
    r"(?:[Tt](?:wenty|hirty)|[Ff](?:orty|ifty)|[Ss](?:ixty|eventy)|[Ee]ighty|[Nn]inety)";
const ONE_TO_NINE: &str =
    r"(?:[Oo]ne|[Tt](?:wo|hree)|[Ff](?:our|ive)|[Ss](?:ix|even)|[Ee]ight|[Nn]ine)";
const MAGNITUDES: [&str; 5] = [
    "[Qq]uintillion",
    "[Qq]uadrillion",
    "[Tt]rillion",
    "[Bb]illion",
    "[Mm]illion",
];

fn below_hundred() -> String {
    format!(r"(?:{ONE_TO_NINETEEN}|{TENS}(?:(?:{DASH}|\s+){ONE_TO_NINE})?)")
}

static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    let below_hundred = below_hundred();
    let hundreds = format!(r"{ONE_TO_NINETEEN}\s+[Hh]undred(?:\s+(?:and\s+)?{below_hundred})?");
    let group = format!("(?:{hundreds}|{below_hundred})");
    let larger = MAGNITUDES
        .map(|magnitude| format!(r"(?:{group}\s+{magnitude}(?:\s*,\s*|\s+|$))?"))
        .concat();
    let thousands = format!(
        r"(?:{group}\s+[Tt]housand(?:(?:\s*,\s*|\s+)(?:{hundreds}|(?:and\s+)?{below_hundred}))?|{hundreds}|{below_hundred})?"
    );
    let words = format!("{larger}{thousands}");
    pattern(&format!("{words}|[Zz]ero|[Nn]o(?:ne)?|[Nn]il"))
});

static DURATION: LazyLock<Regex> = LazyLock::new(|| {
    let below_hundred = below_hundred();
    let separator = format!(r"(?:{DASH}|\s+)");
    let hundreds = format!(
        r"{ONE_TO_NINETEEN}{separator}[Hh]undred(?:{separator}(?:and\s+)?{below_hundred})?"
    );
    let amount = format!("({hundreds}|{below_hundred}|[Zz]ero|[Nn]o|[0-9]{{1,4}})");
    let part =
        |unit: &str| format!(r"(?:{amount}{separator}{unit}s?(?:,?{separator}(?:and\s+)?|$))?");
    pattern(&format!(
        r"{}{}(?:{amount}{separator}[Dd]ays?)?",
        part("[Yy]ear"),
        part("[Mm]onth")
    ))
});

static SEPARATORS: LazyLock<Regex> = LazyLock::new(|| pattern_unanchored(r",|\sand\s"));
static WORD_BREAKS: LazyLock<Regex> =
    LazyLock::new(|| pattern_unanchored(&format!(r"(?:\s|{DASH})+")));

fn pattern_unanchored(source: &str) -> Regex {
    #[expect(
        clippy::expect_used,
        reason = "patterns are constants exercised by unit tests; a failure is a programming error"
    )]
    Regex::new(source).expect("constant pattern compiles")
}

/// `numwordsen`: a non-negative integer written in English words, such as
/// `eighteen million three hundred thousand and fifty-one`, or `no`, `none`, `nil`.
pub(super) fn number(input: &str) -> Option<String> {
    if input.is_empty() || !NUMBER.is_match(input) {
        return None;
    }
    let lower = input.to_lowercase();
    if matches!(lower.as_str(), "no" | "none" | "nil") {
        return Some("0".to_owned());
    }
    words_to_number(&lower).map(|value| value.to_string())
}

/// `durwordsen`: years, months and days written in English words or digits, such as
/// `twelve years, six months and four days`.
pub(super) fn duration(input: &str) -> Option<String> {
    if input.is_empty() {
        return None;
    }
    let parts = DURATION.captures(input)?;
    let mut text = String::from("P");
    for (index, designator) in [(1, 'Y'), (2, 'M'), (3, 'D')] {
        let Some(amount) = parts.get(index).map(|amount| amount.as_str()) else {
            continue;
        };
        let lower = amount.to_lowercase();
        if lower == "zero" || lower == "no" {
            continue;
        }
        if amount.bytes().all(|byte| byte.is_ascii_digit()) {
            text.push_str(amount);
        } else {
            text.push_str(&words_to_number(&lower)?.to_string());
        }
        text.push(designator);
    }
    Some(if text.len() > 1 {
        text
    } else {
        "P0D".to_owned()
    })
}

/// Adds up lowercase English number words. `hundred` multiplies the current group and
/// each magnitude closes it. Commas and `and` between spaces are ignored; any other
/// word, and a number too large for `u128`, is rejected.
fn words_to_number(lower: &str) -> Option<u128> {
    let text = SEPARATORS.replace_all(lower, " ");
    let mut total: u128 = 0;
    let mut group: u128 = 0;
    for word in WORD_BREAKS.split(&text).filter(|word| !word.is_empty()) {
        if let Some(value) = small(word) {
            group = group.checked_add(value)?;
        } else if word == "hundred" && group != 0 {
            group = group.checked_mul(100)?;
        } else {
            total = total.checked_add(group.checked_mul(magnitude(word)?)?)?;
            group = 0;
        }
    }
    total.checked_add(group)
}

fn small(word: &str) -> Option<u128> {
    const WORDS: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [(&str, u128); 8] = [
        ("twenty", 20),
        ("thirty", 30),
        ("forty", 40),
        ("fifty", 50),
        ("sixty", 60),
        ("seventy", 70),
        ("eighty", 80),
        ("ninety", 90),
    ];
    if let Some(value) = WORDS.iter().position(|candidate| *candidate == word) {
        return u128::try_from(value).ok();
    }
    TENS.iter()
        .find(|(candidate, _)| *candidate == word)
        .map(|(_, value)| *value)
}

fn magnitude(word: &str) -> Option<u128> {
    let exponent = match word {
        "thousand" => 3,
        "million" => 6,
        "billion" => 9,
        "trillion" => 12,
        "quadrillion" => 15,
        "quintillion" => 18,
        _ => return None,
    };
    Some(10u128.pow(exponent))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn number_words() {
        let cases = [
            (
                "eighteen million three hundred thousand fifty-one",
                "18300051",
            ),
            (
                "eighteen million three hundred thousand and fifty-one",
                "18300051",
            ),
            ("fifty\u{2014}one", "51"),
            ("One Hundred", "100"),
            ("twelve hundred", "1200"),
            ("one\u{A0}hundred", "100"),
            ("three thousand and thirty-five", "3035"),
            ("two billion, five hundred million", "2500000000"),
            (
                "nine hundred ninety-nine quintillion",
                "999000000000000000000",
            ),
            ("zero", "0"),
            ("None", "0"),
            ("nil", "0"),
        ];
        for (input, expected) in cases {
            assert_eq!(number(input).as_deref(), Some(expected), "{input}");
        }
        for input in [
            "",
            "fifty_one",
            "fiftyone",
            "four gazillion",
            "zero hundred",
            "one hundred\u{A0}",
            "minus five",
            "one and two",
            &format!("one{}", " hundred".repeat(20)),
        ] {
            assert_eq!(number(input), None, "{input}");
        }
    }

    #[test]
    fn duration_words() {
        let cases = [
            ("seven days", "P7D"),
            ("twelve-years", "P12Y"),
            ("twelve\u{FF0D}years", "P12Y"),
            ("twelve years, six months and four days", "P12Y6M4D"),
            ("three years, 11 months and four days", "P3Y11M4D"),
            ("no days", "P0D"),
            ("zero years six months", "P6M"),
            ("seven\u{A0}days", "P7D"),
            ("one hundred-twenty days", "P120D"),
            ("1 year", "P1Y"),
        ];
        for (input, expected) in cases {
            assert_eq!(duration(input).as_deref(), Some(expected), "{input}");
        }
        for input in [
            "",
            "twelve_years",
            "twelveyears",
            "about four days",
            "12345 days",
            "one hundred-and five days",
        ] {
            assert_eq!(duration(input), None, "{input}");
        }
    }

    const ONES: [&str; 10] = [
        "", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ];
    const TEENS: [&str; 10] = [
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS_WORDS: [&str; 10] = [
        "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];

    fn word(table: &[&'static str; 10], index: u64) -> &'static str {
        table.get(usize::try_from(index).unwrap()).unwrap()
    }

    fn below_thousand(value: u64) -> String {
        let (hundreds, rest) = (value / 100, value % 100);
        let mut parts = Vec::new();
        if hundreds > 0 {
            parts.push(format!("{} hundred", word(&ONES, hundreds)));
        }
        if rest >= 20 {
            let ones = rest % 10;
            let tens = word(&TENS_WORDS, rest / 10);
            parts.push(if ones == 0 {
                tens.to_owned()
            } else {
                format!("{tens}-{}", word(&ONES, ones))
            });
        } else if rest >= 10 {
            parts.push(word(&TEENS, rest - 10).to_owned());
        } else if rest > 0 {
            parts.push(word(&ONES, rest).to_owned());
        }
        parts.join(" ")
    }

    fn spell(value: u64) -> String {
        if value == 0 {
            return "zero".to_owned();
        }
        let scales = [
            (1_000_000_000_000, "trillion"),
            (1_000_000_000, "billion"),
            (1_000_000, "million"),
            (1_000, "thousand"),
        ];
        let mut rest = value;
        let mut parts = Vec::new();
        for (scale, name) in scales {
            if rest >= scale {
                parts.push(format!("{} {name}", below_thousand(rest / scale)));
                rest %= scale;
            }
        }
        if rest > 0 {
            parts.push(below_thousand(rest));
        }
        parts.join(" ")
    }

    proptest! {
        #[test]
        fn spelled_numbers_round_trip(value in 0u64..1_000_000_000_000_000) {
            prop_assert_eq!(number(&spell(value)), Some(value.to_string()));
        }

        #[test]
        fn word_transformations_never_panic(input in "\\PC{0,60}") {
            let _ = number(&input);
            let _ = duration(&input);
        }

        #[test]
        fn number_word_sequences_never_panic(
            words in proptest::collection::vec(
                proptest::sample::select(&["one", "ninety", "hundred", "thousand", "quintillion"][..]),
                0..40,
            ),
        ) {
            let input = words.join(" ");
            let _ = number(&input);
            let _ = duration(&format!("{input} years"));
        }
    }
}
