//! The XBRL International transformation registry, versions 4 and 5.
//!
//! Registered: the language-independent transformations (`fixed-*`, `num-*` and the
//! numeric `date-*`) and the English month-name dates. Version 5 adds the `-apos`
//! number transformations. Transformations for other languages, Roman numerals,
//! Japanese eras and Hindi are not registered yet and are reported as unknown.
//!
//! Patterns follow the normative schemas of the registry specifications:
//! <https://www.xbrl.org/Specification/inlineXBRL-transformationRegistry/REC-2020-02-12/inlineXBRL-transformationRegistry-REC-2020-02-12.html>
//! and
//! <https://www.xbrl.org/Specification/inlineXBRL-transformationRegistry/REC-2022-02-16/inlineXBRL-transformationRegistry-REC-2022-02-16.html>.

mod dates;
mod numbers;

use super::TransformRegistry;
use crate::model::QName;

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

/// Registers versions 4 and 5 of the registry in `registry`.
pub fn register(registry: &mut TransformRegistry) {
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
    fn other_languages_are_not_registered() {
        let registry = TransformRegistry::xbrl_international();
        assert!(!registry.contains(&QName::new(TR4, "date-day-monthname-de")));
        assert!(registry.contains(&QName::new(TR4, "date-day-monthname-en")));
    }
}
