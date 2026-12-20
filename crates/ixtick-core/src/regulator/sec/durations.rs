use std::sync::LazyLock;

use regex::{Captures, Regex};
use rust_decimal::Decimal;

use crate::transform::lexical::{pattern, xs_date};

static NUMBER: LazyLock<Regex> = LazyLock::new(|| pattern(r"([+-]?)([0-9]+)?(?:\.([0-9]*))?"));

const QUARTER: &str = "(1|[Ff]irst|2|[Ss]econd|3|[Tt]hird|4|[Ff]ourth|[Ll]ast)";

static QUARTER_THEN_YEAR: LazyLock<Regex> =
    LazyLock::new(|| pattern(&format!(r"(?:\w[^0-9]*)?{QUARTER}[^0-9]*([0-9]{{4}})")));
static QUARTER_THEN_YEAR_UNPREFIXED: LazyLock<Regex> =
    LazyLock::new(|| pattern(&format!(r"{QUARTER}[^0-9]*([0-9]{{4}})")));
static YEAR_THEN_QUARTER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        r"([0-9]{{4}})[^0-9]*{QUARTER}(?:[^\W0-9]|[^0-9].*\w)?"
    ))
});

/// `duryear`: a number of years; a fraction spills into months (twelfths) and days
/// (30.4375 per month).
pub(super) fn years(input: &str) -> Option<String> {
    let (value, negative) = signed(input)?;
    let years = value.trunc();
    let months = value.fract().checked_mul(Decimal::from(12))?;
    let days = months.fract().checked_mul(days_per_month())?.trunc();
    Some(
        Duration {
            years: Some(years),
            months: Some(months.trunc()),
            days: Some(days),
            hours: None,
        }
        .format(negative),
    )
}

/// `durmonth`: a number of months; a fraction spills into days.
pub(super) fn months(input: &str) -> Option<String> {
    let (value, negative) = signed(input)?;
    let days = value.fract().checked_mul(days_per_month())?.trunc();
    Some(
        Duration {
            years: None,
            months: Some(value.trunc()),
            days: Some(days),
            hours: None,
        }
        .format(negative),
    )
}

/// `durweek`: a number of weeks, written in days because `xs:duration` has no weeks.
pub(super) fn weeks(input: &str) -> Option<String> {
    let (value, negative) = signed(input)?;
    let days = value.checked_mul(Decimal::from(7))?.trunc();
    Some(
        Duration {
            years: None,
            months: None,
            days: Some(days),
            hours: None,
        }
        .format(negative),
    )
}

/// `durday`: a number of days; a fraction spills into hours.
pub(super) fn days(input: &str) -> Option<String> {
    let (value, negative) = signed(input)?;
    let hours = value.fract().checked_mul(Decimal::from(24))?.trunc();
    Some(
        Duration {
            years: None,
            months: None,
            days: Some(value.trunc()),
            hours: Some(hours),
        }
        .format(negative),
    )
}

/// `durhour`: a number of hours; a fraction is dropped.
pub(super) fn hours(input: &str) -> Option<String> {
    let (value, negative) = signed(input)?;
    Some(
        Duration {
            years: None,
            months: None,
            days: None,
            hours: Some(value.trunc()),
        }
        .format(negative),
    )
}

/// `datequarterend`: the last day of a calendar quarter, such as `Q3 2025`,
/// `third quarter, 2025` or `2025 4th quarter-end`.
pub(super) fn quarter_end(input: &str) -> Option<String> {
    let starts_with_two_digits = input.chars().take(2).filter(char::is_ascii_digit).count() == 2;
    let quarter_first = if starts_with_two_digits {
        &QUARTER_THEN_YEAR_UNPREFIXED
    } else {
        &QUARTER_THEN_YEAR
    };
    let (quarter, year) = if let Some(parts) = quarter_first.captures(input) {
        (group(&parts, 1), group(&parts, 2))
    } else {
        let parts = YEAR_THEN_QUARTER.captures(input)?;
        (group(&parts, 2), group(&parts, 1))
    };
    let (month, day) = match quarter.to_ascii_lowercase().as_str() {
        "1" | "first" => (3, 31),
        "2" | "second" => (6, 30),
        "3" | "third" => (9, 30),
        _ => (12, 31),
    };
    let year: i16 = year.parse().ok().filter(|year| *year > 0)?;
    xs_date(year, month, day)
}

fn days_per_month() -> Decimal {
    Decimal::new(304_375, 4)
}

/// Parses a signed decimal and returns its absolute value and whether it is negative.
/// Negative zero has no sign.
fn signed(input: &str) -> Option<(Decimal, bool)> {
    let parts = NUMBER.captures(input)?;
    let (integer, fraction) = (group(&parts, 2), group(&parts, 3));
    if integer.is_empty() && fraction.is_empty() {
        return None;
    }
    let integer = if integer.is_empty() { "0" } else { integer };
    let fraction = if fraction.is_empty() { "0" } else { fraction };
    let value = Decimal::from_str_exact(&format!("{integer}.{fraction}")).ok()?;
    Some((value, group(&parts, 1) == "-" && !value.is_zero()))
}

fn group<'h>(captures: &Captures<'h>, index: usize) -> &'h str {
    captures.get(index).map_or("", |group| group.as_str())
}

/// The components a transformation computes; `None` components are never written.
struct Duration {
    years: Option<Decimal>,
    months: Option<Decimal>,
    days: Option<Decimal>,
    hours: Option<Decimal>,
}

impl Duration {
    /// Writes the duration, omitting zero components after the first one present.
    /// When every component is zero, the first one is written alone and unsigned, so
    /// that zero years is `P0Y`, not `-P0Y0M0D`.
    fn format(&self, negative: bool) -> String {
        let components = [self.years, self.months, self.days, self.hours];
        let first = components.iter().position(Option::is_some);
        let all_zero = components.iter().flatten().all(Decimal::is_zero);
        let mut text = String::from(if negative && !all_zero { "-P" } else { "P" });
        let written = components
            .iter()
            .zip(["Y", "M", "D", "H"])
            .enumerate()
            .filter_map(|(index, (value, designator))| Some((index, (*value)?, designator)))
            .filter(|(index, value, _)| !value.is_zero() || Some(*index) == first);
        for (_, value, designator) in written {
            if designator == "H" {
                text.push('T');
            }
            text.push_str(&value.normalize().to_string());
            text.push_str(designator);
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    type Case = (fn(&str) -> Option<String>, &'static str, &'static str);

    #[test]
    fn numeric_durations_follow_the_registry() {
        let cases: [Case; 14] = [
            (years, "7", "P7Y"),
            (years, "-7", "-P7Y"),
            (years, "7.3", "P7Y3M18D"),
            (years, "0", "P0Y"),
            (years, "-0.0", "P0Y"),
            (years, "0.5", "P0Y6M"),
            (months, "7.3", "P7M9D"),
            (months, ".5", "P0M15D"),
            (weeks, "7.3", "P51D"),
            (weeks, "0", "P0D"),
            (days, "7.5", "P7DT12H"),
            (days, "-0.5", "-P0DT12H"),
            (hours, "7.", "PT7H"),
            (hours, "-0.4", "PT0H"),
        ];
        for (transform, input, expected) in cases {
            assert_eq!(transform(input).as_deref(), Some(expected), "{input}");
        }
    }

    #[test]
    fn numeric_durations_reject_non_numbers() {
        for input in [
            "", ".", "-", "12,345", "seven", "1e3", "+-1", "\u{A0}7", "1.2.3",
        ] {
            assert_eq!(years(input), None, "{input}");
        }
        assert_eq!(years("99999999999999999999999999999"), None);
    }

    #[test]
    fn quarter_end_dates() {
        let cases = [
            ("3rd quarter, 1999", "1999-09-30"),
            ("Last quarter 1999", "1999-12-31"),
            ("The 3rd quarter, 1999", "1999-09-30"),
            ("Q3 1999", "1999-09-30"),
            ("Q3'1999", "1999-09-30"),
            ("Quarter 3, 1999", "1999-09-30"),
            ("first quarter 2025", "2025-03-31"),
            ("1999, Q4", "1999-12-31"),
            ("1999 1st Quarter End", "1999-03-31"),
            ("1999 2nd quarter-end", "1999-06-30"),
            ("1999\u{A0}1st\u{A0}Quarter", "1999-03-31"),
        ];
        for (input, expected) in cases {
            assert_eq!(quarter_end(input).as_deref(), Some(expected), "{input}");
        }
        for input in [
            "33rd quarter, 1999",
            "33 1999",
            "1999, Q5",
            "1999, Q44",
            "1999, 44",
            "\u{A0}Q3 1999",
            "1999 1st Quarter\u{A0}",
            "Q3 0000",
        ] {
            assert_eq!(quarter_end(input), None, "{input}");
        }
    }

    proptest! {
        #[test]
        fn years_and_months_agree_on_whole_numbers(value in 0u32..1_000_000) {
            prop_assert_eq!(years(&value.to_string()), Some(format!("P{value}Y")));
            prop_assert_eq!(months(&value.to_string()), Some(format!("P{value}M")));
        }

        #[test]
        fn duration_transformations_never_panic(input in "\\PC{0,40}") {
            for transform in [years, months, weeks, days, hours, quarter_end] {
                let _ = transform(&input);
            }
        }
    }
}
