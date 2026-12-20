//! The XBRL International transformation registry, versions 3, 4 and 5.
//!
//! Registered: the language-independent transformations (`fixed-*`, `num-*` and the
//! numeric `date-*`) and the English month-name dates. Version 5 adds the `-apos`
//! number transformations. Version 3 names the same transformations without hyphens
//! (`numdotdecimal`, `datemonthdayyearen`); most behave as in version 4, but its
//! numbers only accept separators between groups of thousands, its numeric dates
//! only ASCII digits, and its `zerodash` only a dash. Transformations for other
//! languages, Roman numerals, Japanese eras and Hindi are not registered yet and are
//! reported as unknown.
//!
//! Patterns follow the normative schemas of the registry specifications:
//! <https://www.xbrl.org/Specification/inlineXBRL-transformationRegistry/REC-2015-02-26/inlineXBRL-transformationRegistry-REC-2015-02-26.html>,
//! <https://www.xbrl.org/Specification/inlineXBRL-transformationRegistry/REC-2020-02-12/inlineXBRL-transformationRegistry-REC-2020-02-12.html>
//! and
//! <https://www.xbrl.org/Specification/inlineXBRL-transformationRegistry/REC-2022-02-16/inlineXBRL-transformationRegistry-REC-2022-02-16.html>.

mod dates;
mod numbers;

use super::TransformRegistry;
use crate::model::QName;

/// Namespace of the transformation registry version 3.
pub const TR3: &str = "http://www.xbrl.org/inlineXBRL/transformation/2015-02-26";

/// Namespace of the transformation registry version 4.
pub const TR4: &str = "http://www.xbrl.org/inlineXBRL/transformation/2020-02-12";

/// Namespace of the transformation registry version 5.
pub const TR5: &str = "http://www.xbrl.org/inlineXBRL/transformation/2022-02-16";

type Function = fn(&str) -> Option<String>;

const COMMON: [(&str, Function); 20] = [
    ("fixed-empty", |_| Some(String::new())),
    ("fixed-false", |_| Some("false".to_owned())),
    ("fixed-true", |_| Some("true".to_owned())),
    ("fixed-zero", |_| Some("0".to_owned())),
    ("num-dot-decimal", numbers::dot_decimal),
    ("num-comma-decimal", numbers::comma_decimal),
    ("num-unit-decimal", numbers::unit_decimal),
    ("date-day-month", dates::day_month),
    ("date-month-day", dates::month_day),
    ("date-day-month-year", dates::day_month_year),
    ("date-month-day-year", dates::month_day_year),
    ("date-month-year", dates::month_year),
    ("date-year-month", dates::year_month),
    ("date-year-month-day", dates::year_month_day),
    ("date-day-monthname-en", dates::day_monthname_en),
    ("date-day-monthname-year-en", dates::day_monthname_year_en),
    ("date-monthname-day-en", dates::monthname_day_en),
    ("date-monthname-day-year-en", dates::monthname_day_year_en),
    ("date-monthname-year-en", dates::monthname_year_en),
    ("date-year-monthname-en", dates::year_monthname_en),
];

const VERSION_5: [(&str, Function); 3] = [
    ("num-dot-decimal-apos", numbers::dot_decimal_apos),
    ("num-comma-decimal-apos", numbers::comma_decimal_apos),
    ("num-unit-decimal-apos", numbers::unit_decimal_apos),
];

const VERSION_3: [(&str, Function); 19] = [
    ("booleanfalse", |_| Some("false".to_owned())),
    ("booleantrue", |_| Some("true".to_owned())),
    ("nocontent", |_| Some(String::new())),
    ("zerodash", numbers::zero_dash),
    ("numdotdecimal", numbers::grouped_dot_decimal),
    ("numcommadecimal", numbers::grouped_comma_decimal),
    ("numunitdecimal", numbers::grouped_unit_decimal),
    ("datedaymonth", dates::day_month),
    ("datemonthday", dates::month_day),
    ("datedaymonthyear", dates::day_month_year_ascii),
    ("datemonthdayyear", dates::month_day_year),
    ("datemonthyear", dates::month_year_ascii),
    ("dateyearmonthday", dates::year_month_day),
    ("datedaymonthen", dates::day_monthname_en),
    ("datedaymonthyearen", dates::day_monthname_year_en),
    ("datemonthdayen", dates::monthname_day_en),
    ("datemonthdayyearen", dates::monthname_day_year_en),
    ("datemonthyearen", dates::monthname_year_en),
    ("dateyearmonthen", dates::year_monthname_en),
];

/// Registers versions 3, 4 and 5 of the registry in `registry`.
pub fn register(registry: &mut TransformRegistry) {
    register_all(registry, TR3, &VERSION_3);
    for namespace in [TR4, TR5] {
        register_all(registry, namespace, &COMMON);
    }
    register_all(registry, TR5, &VERSION_5);
}

fn register_all(registry: &mut TransformRegistry, namespace: &str, functions: &[(&str, Function)]) {
    for (local_name, function) in functions {
        registry.register(QName::new(namespace, *local_name), *function);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(namespace: &str, name: &str, input: &str) -> Option<String> {
        TransformRegistry::xbrl_international()
            .apply(&QName::new(namespace, name), input)
            .ok()
    }

    #[test]
    fn fixed_transformations_ignore_their_input() {
        for namespace in [TR4, TR5] {
            assert_eq!(apply(namespace, "fixed-zero", "—").as_deref(), Some("0"));
            assert_eq!(apply(namespace, "fixed-empty", "n/a").as_deref(), Some(""));
            assert_eq!(apply(namespace, "fixed-true", "☒").as_deref(), Some("true"));
            assert_eq!(
                apply(namespace, "fixed-false", "☐").as_deref(),
                Some("false")
            );
        }
    }

    #[test]
    fn apostrophe_variants_exist_only_in_version_5() {
        assert_eq!(
            apply(TR5, "num-dot-decimal-apos", "1'234.5").as_deref(),
            Some("1234.5")
        );
        assert_eq!(apply(TR4, "num-dot-decimal-apos", "1'234.5"), None);
    }

    #[test]
    fn version_3_names_the_transformations_without_hyphens() {
        assert_eq!(
            apply(TR3, "datemonthdayyearen", "September 28, 2019").as_deref(),
            Some("2019-09-28")
        );
        assert_eq!(
            apply(TR3, "numdotdecimal", "1,234.5").as_deref(),
            Some("1234.5")
        );
        assert_eq!(apply(TR3, "booleanfalse", "No").as_deref(), Some("false"));
        assert_eq!(apply(TR3, "nocontent", "anything").as_deref(), Some(""));
        assert_eq!(apply(TR3, "num-dot-decimal", "1"), None);
        assert_eq!(apply(TR4, "numdotdecimal", "1"), None);
    }

    #[test]
    fn version_3_is_stricter_than_version_4() {
        assert_eq!(apply(TR3, "zerodash", "n/a"), None);
        assert_eq!(apply(TR4, "fixed-zero", "n/a").as_deref(), Some("0"));
        assert_eq!(apply(TR3, "numdotdecimal", ".5"), None);
        assert_eq!(apply(TR4, "num-dot-decimal", ".5").as_deref(), Some("0.5"));
    }

    #[test]
    fn other_languages_are_not_registered() {
        let registry = TransformRegistry::xbrl_international();
        assert!(!registry.contains(&QName::new(TR4, "date-day-monthname-de")));
        assert!(registry.contains(&QName::new(TR4, "date-day-monthname-en")));
    }
}
