use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::transform::lexical::{
    devanagari_digits, english_month, english_pattern, full_width_digits, number, pattern, xs_date,
    xs_g_month_day, xs_g_year_month, year,
};

const YEAR: &str = "([0-9]{1,2}|[0-9]{4})";

static DAY_MONTH: LazyLock<Regex> = LazyLock::new(|| pattern("([0-9]{1,2})[^0-9]+([0-9]{1,2})"));
static DAY_MONTH_YEAR: LazyLock<Regex> =
    LazyLock::new(|| pattern(&format!("([0-9]{{1,2}})[^0-9]+([0-9]{{1,2}})[^0-9]+{YEAR}")));
static MONTH_YEAR: LazyLock<Regex> =
    LazyLock::new(|| pattern(&format!("([0-9]{{1,2}})[^0-9]+{YEAR}")));
static YEAR_MONTH: LazyLock<Regex> =
    LazyLock::new(|| pattern(&format!("{YEAR}[^0-9]+([0-9]{{1,2}})[^0-9]*")));
static YEAR_MONTH_DAY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        "{YEAR}[^0-9]+([0-9]{{1,2}})[^0-9]+([0-9]{{1,2}})[^0-9]*"
    ))
});
static DAY_MONTHNAME_EN: LazyLock<Regex> =
    LazyLock::new(|| english_pattern("([0-9]{1,2})[^0-9]+(MONTHS)"));
static DAY_MONTHNAME_YEAR_EN: LazyLock<Regex> =
    LazyLock::new(|| english_pattern(&format!("([0-9]{{1,2}})[^0-9]+(MONTHS)[^0-9]+{YEAR}")));
static MONTHNAME_DAY_EN: LazyLock<Regex> =
    LazyLock::new(|| english_pattern("(MONTHS)[^0-9]+([0-9]{1,2})[a-zA-Z]{0,2}"));
static MONTHNAME_DAY_YEAR_EN: LazyLock<Regex> =
    LazyLock::new(|| english_pattern(&format!("(MONTHS)[^0-9]+([0-9]{{1,2}})[^0-9]+{YEAR}")));
static MONTHNAME_YEAR_EN: LazyLock<Regex> =
    LazyLock::new(|| english_pattern(&format!("(MONTHS)[^0-9]+{YEAR}")));
static YEAR_MONTHNAME_EN: LazyLock<Regex> =
    LazyLock::new(|| english_pattern(&format!("{YEAR}[^0-9]+(MONTHS)")));

/// `date-day-month`: `xs:gMonthDay` from day and month numbers, such as `31/12`.
pub(super) fn day_month(input: &str) -> Option<String> {
    let parts = DAY_MONTH.captures(input)?;
    xs_g_month_day(number(group(&parts, 2))?, number(group(&parts, 1))?)
}

/// `date-month-day`: `xs:gMonthDay` from month and day numbers, such as `12/31`.
pub(super) fn month_day(input: &str) -> Option<String> {
    let parts = DAY_MONTH.captures(input)?;
    xs_g_month_day(number(group(&parts, 1))?, number(group(&parts, 2))?)
}

/// `date-day-month-year`: `xs:date` such as `31.12.2025`; Devanagari digits allowed.
pub(super) fn day_month_year(input: &str) -> Option<String> {
    day_month_year_ascii(&devanagari_digits(input))
}

/// `datedaymonthyear` of the 2015 registry: as [`day_month_year`], ASCII digits only.
pub(super) fn day_month_year_ascii(input: &str) -> Option<String> {
    let parts = DAY_MONTH_YEAR.captures(input)?;
    numeric_date(&parts, 3, 2, 1)
}

/// `date-month-day-year`: `xs:date` such as `12/31/2025`.
pub(super) fn month_day_year(input: &str) -> Option<String> {
    let parts = DAY_MONTH_YEAR.captures(input)?;
    numeric_date(&parts, 3, 1, 2)
}

/// `date-month-year`: `xs:gYearMonth` such as `12/2025`; Devanagari digits allowed.
pub(super) fn month_year(input: &str) -> Option<String> {
    month_year_ascii(&devanagari_digits(input))
}

/// `datemonthyear` of the 2015 registry: as [`month_year`], ASCII digits only.
pub(super) fn month_year_ascii(input: &str) -> Option<String> {
    let parts = MONTH_YEAR.captures(input)?;
    xs_g_year_month(year(group(&parts, 2))?, number(group(&parts, 1))?)
}

/// `date-year-month`: `xs:gYearMonth` such as `2025-12` or `２０２５年１２月`.
pub(super) fn year_month(input: &str) -> Option<String> {
    let input = full_width_digits(input);
    let parts = YEAR_MONTH.captures(&input)?;
    xs_g_year_month(year(group(&parts, 1))?, number(group(&parts, 2))?)
}

/// `date-year-month-day`: `xs:date` such as `2025/12/31` or `２０２５年１２月３１日`.
pub(super) fn year_month_day(input: &str) -> Option<String> {
    let input = full_width_digits(input);
    let parts = YEAR_MONTH_DAY.captures(&input)?;
    numeric_date(&parts, 1, 2, 3)
}

/// `date-day-monthname-en`: `xs:gMonthDay` such as `31 December`.
pub(super) fn day_monthname_en(input: &str) -> Option<String> {
    let parts = DAY_MONTHNAME_EN.captures(input)?;
    xs_g_month_day(english_month(group(&parts, 2))?, number(group(&parts, 1))?)
}

/// `date-day-monthname-year-en`: `xs:date` such as `31 December 2025`.
pub(super) fn day_monthname_year_en(input: &str) -> Option<String> {
    let parts = DAY_MONTHNAME_YEAR_EN.captures(input)?;
    xs_date(
        year(group(&parts, 3))?,
        english_month(group(&parts, 2))?,
        number(group(&parts, 1))?,
    )
}

/// `date-monthname-day-en`: `xs:gMonthDay` such as `December 31st`.
pub(super) fn monthname_day_en(input: &str) -> Option<String> {
    let parts = MONTHNAME_DAY_EN.captures(input)?;
    xs_g_month_day(english_month(group(&parts, 1))?, number(group(&parts, 2))?)
}

/// `date-monthname-day-year-en`: `xs:date` such as `December 31, 2025`.
pub(super) fn monthname_day_year_en(input: &str) -> Option<String> {
    let parts = MONTHNAME_DAY_YEAR_EN.captures(input)?;
    xs_date(
        year(group(&parts, 3))?,
        english_month(group(&parts, 1))?,
        number(group(&parts, 2))?,
    )
}

/// `date-monthname-year-en`: `xs:gYearMonth` such as `December 2025`.
pub(super) fn monthname_year_en(input: &str) -> Option<String> {
    let parts = MONTHNAME_YEAR_EN.captures(input)?;
    xs_g_year_month(year(group(&parts, 2))?, english_month(group(&parts, 1))?)
}

/// `date-year-monthname-en`: `xs:gYearMonth` such as `2025 December`.
pub(super) fn year_monthname_en(input: &str) -> Option<String> {
    let parts = YEAR_MONTHNAME_EN.captures(input)?;
    xs_g_year_month(year(group(&parts, 1))?, english_month(group(&parts, 2))?)
}

fn numeric_date(
    parts: &Captures<'_>,
    year_at: usize,
    month_at: usize,
    day_at: usize,
) -> Option<String> {
    xs_date(
        year(group(parts, year_at))?,
        number(group(parts, month_at))?,
        number(group(parts, day_at))?,
    )
}

fn group<'h>(captures: &Captures<'h>, index: usize) -> &'h str {
    captures.get(index).map_or("", |group| group.as_str())
}

#[cfg(test)]
mod tests {
    use jiff::civil;
    use proptest::prelude::*;

    use super::*;

    fn check(transform: fn(&str) -> Option<String>, valid: &[(&str, &str)], invalid: &[&str]) {
        for (input, expected) in valid {
            assert_eq!(transform(input).as_deref(), Some(*expected), "{input}");
        }
        for input in invalid {
            assert_eq!(transform(input), None, "{input}");
        }
    }

    #[test]
    fn ascii_dates_reject_devanagari_digits() {
        check(
            day_month_year_ascii,
            &[("31.12.2025", "2025-12-31"), ("1/2/9", "2009-02-01")],
            &["३१-१२-२०२५", "30.02.09"],
        );
        check(
            month_year_ascii,
            &[("12/2025", "2025-12"), ("1 09", "2009-01")],
            &["१२/२०२५", "13 2008"],
        );
    }

    #[test]
    fn numeric_month_days() {
        check(
            day_month,
            &[("31/12", "--12-31"), ("29.2", "--02-29")],
            &["30/02", "12", "1/2/3"],
        );
        check(
            month_day,
            &[("12/31", "--12-31"), ("2-29", "--02-29")],
            &["02/30", "13/01"],
        );
    }

    #[test]
    fn numeric_dates() {
        check(
            day_month_year,
            &[
                ("31.12.2025", "2025-12-31"),
                ("1/2/9", "2009-02-01"),
                ("३१-१२-२०२५", "2025-12-31"),
            ],
            &["30.02.09", "31.12.202", "1.1"],
        );
        check(
            month_day_year,
            &[("12/31/2025", "2025-12-31"), ("2/29/24", "2024-02-29")],
            &["02.30.09", "2/29/25", "13/01/2025"],
        );
        check(
            year_month_day,
            &[
                ("2025/12/31", "2025-12-31"),
                ("２０２５年１２月３１日", "2025-12-31"),
            ],
            &["2025/02/30", "2025/12"],
        );
    }

    #[test]
    fn numeric_year_months() {
        check(
            month_year,
            &[("12/2025", "2025-12"), ("1 26", "2026-01")],
            &["13 2008", "12/202"],
        );
        check(
            year_month,
            &[("2025-12", "2025-12"), ("２０２５年１２月", "2025-12")],
            &["2025-13"],
        );
    }

    #[test]
    fn english_month_names() {
        check(
            day_monthname_en,
            &[("31 December", "--12-31"), ("1st of JAN", "--01-01")],
            &["30 February", "31 december"],
        );
        check(
            day_monthname_year_en,
            &[
                ("31 December 2025", "2025-12-31"),
                ("1 Sep 25", "2025-09-01"),
                ("1 Sept 2025", "2025-09-01"),
            ],
            &["30 February 2009", "1 sept 2025"],
        );
        check(
            monthname_day_en,
            &[("December 31st", "--12-31"), ("FEB 29", "--02-29")],
            &["April 31", "May 1first"],
        );
        check(
            monthname_day_year_en,
            &[
                ("December 31, 2025", "2025-12-31"),
                ("MARCH 1 2026", "2026-03-01"),
            ],
            &["February 29, 2025", "Dec 31 2025 extra"],
        );
        check(
            monthname_year_en,
            &[("December 2025", "2025-12"), ("Jan, 26", "2026-01")],
            &["Dec"],
        );
        check(
            year_monthname_en,
            &[("2025 December", "2025-12")],
            &["2025"],
        );
    }

    fn any_date() -> impl Strategy<Value = civil::Date> {
        (1000i16..=9999, 1i8..=12, 1i8..=31).prop_filter_map("valid date", |(year, month, day)| {
            civil::Date::new(year, month, day).ok()
        })
    }

    const MONTH_NAMES: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];

    fn month_name(date: civil::Date) -> &'static str {
        MONTH_NAMES
            .get(usize::try_from(date.month() - 1).unwrap())
            .unwrap()
    }

    proptest! {
        #[test]
        fn numeric_and_named_layouts_agree(date in any_date()) {
            let (y, m, d) = (date.year(), date.month(), date.day());
            let expected = Some(date.to_string());
            prop_assert_eq!(&month_day_year(&format!("{m}/{d}/{y}")), &expected);
            prop_assert_eq!(&day_month_year(&format!("{d}.{m}.{y}")), &expected);
            prop_assert_eq!(&year_month_day(&format!("{y}-{m:02}-{d:02}")), &expected);
            prop_assert_eq!(&monthname_day_year_en(&format!("{} {d}, {y}", month_name(date))), &expected);
            prop_assert_eq!(&day_monthname_year_en(&format!("{d} {} {y}", month_name(date))), &expected);
        }

        #[test]
        fn two_digit_years_fall_in_this_century(date in any_date(), short in 0i16..100) {
            let expected = civil::Date::new(2000 + short, date.month(), date.day()).ok().map(|d| d.to_string());
            prop_assert_eq!(month_day_year(&format!("{}/{}/{short:02}", date.month(), date.day())), expected);
        }

        #[test]
        fn date_transformations_never_panic(input in "\\PC{0,40}") {
            for transform in [
                day_month, month_day, day_month_year, month_day_year, month_year, year_month,
                year_month_day, day_monthname_en, day_monthname_year_en, monthname_day_en,
                monthname_day_year_en, monthname_year_en, year_monthname_en,
            ] {
                let _ = transform(&input);
            }
        }
    }
}
