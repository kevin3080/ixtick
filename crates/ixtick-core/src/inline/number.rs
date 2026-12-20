//! The value of an `ix:nonFraction` fact: its displayed text, transformed by its
//! `format`, multiplied by ten to the power of its `scale` and negated by its `sign`.

use std::sync::LazyLock;

use regex::Regex;
use rust_decimal::Decimal;

use crate::{model::QName, transform::TransformRegistry};

/// How a displayed number is turned into its value.
#[derive(Debug, Clone, Copy)]
pub(super) struct Presentation<'a> {
    pub(super) format: Option<&'a QName>,
    pub(super) scale: i32,
    pub(super) negative: bool,
}

/// Why a displayed number has no value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NumberError {
    Transform(crate::transform::TransformError),
    Invalid(String),
    OutOfRange(String),
}

static NON_NEGATIVE: LazyLock<Regex> =
    LazyLock::new(|| crate::transform::lexical::pattern(r"\+?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)"));
static DECIMAL: LazyLock<Regex> =
    LazyLock::new(|| crate::transform::lexical::pattern(r"[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)"));

impl Presentation<'_> {
    /// The exact value of `displayed` in canonical form, without trailing zeros, or
    /// why it has none.
    pub(super) fn value(
        &self,
        displayed: &str,
        transforms: &TransformRegistry,
    ) -> Result<Decimal, NumberError> {
        let lexical = if let Some(format) = self.format {
            transforms
                .apply(format, displayed)
                .map_err(NumberError::Transform)?
        } else {
            let trimmed = displayed.trim_matches([' ', '\t', '\n', '\r']);
            if !NON_NEGATIVE.is_match(trimmed) {
                return Err(NumberError::Invalid(trimmed.to_owned()));
            }
            trimmed.to_owned()
        };
        let number = parse(&lexical).ok_or_else(|| NumberError::Invalid(lexical.clone()))?;
        let scaled = scale(number, self.scale).ok_or(NumberError::OutOfRange(lexical))?;
        let mut canonical = scaled.normalize();
        if self.negative && !canonical.is_zero() {
            canonical.set_sign_negative(!canonical.is_sign_negative());
        }
        Ok(canonical)
    }
}

/// Parses an `xs:decimal` without rounding: a number with more significant digits
/// than [`Decimal`] holds is rejected.
fn parse(lexical: &str) -> Option<Decimal> {
    if !DECIMAL.is_match(lexical) {
        return None;
    }
    let lexical = lexical.strip_prefix('+').unwrap_or(lexical);
    let lexical = lexical.strip_suffix('.').unwrap_or(lexical);
    let normalized = match lexical.strip_prefix('-') {
        Some(rest) if rest.starts_with('.') => format!("-0{rest}"),
        _ if lexical.starts_with('.') => format!("0{lexical}"),
        _ => lexical.to_owned(),
    };
    Decimal::from_str_exact(&normalized).ok()
}

/// Multiplies `number` by ten to the power of `scale` by moving its decimal point,
/// so the result is exact or absent, never rounded.
fn scale(number: Decimal, scale: i32) -> Option<Decimal> {
    let mantissa = number.mantissa();
    let places = i64::from(number.scale()).checked_sub(i64::from(scale))?;
    if places >= 0 {
        let places = u32::try_from(places).ok()?;
        Decimal::try_from_i128_with_scale(mantissa, places).ok()
    } else {
        let factor = 10_i128.checked_pow(u32::try_from(places.unsigned_abs()).ok()?)?;
        Decimal::try_from_i128_with_scale(mantissa.checked_mul(factor)?, 0).ok()
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::transform::ixt::TR4;

    fn value(displayed: &str, format: Option<&str>, scale: i32, negative: bool) -> String {
        let format = format.map(|name| QName::new(TR4, name));
        let presentation = Presentation {
            format: format.as_ref(),
            scale,
            negative,
        };
        match presentation.value(displayed, &TransformRegistry::xbrl_international()) {
            Ok(number) => number.to_string(),
            Err(error) => format!("{error:?}"),
        }
    }

    #[test]
    fn transforms_scales_and_negates() {
        let cases = [
            ("8,919", Some("num-dot-decimal"), 6, false, "8919000000"),
            ("1,234.5", Some("num-dot-decimal"), 3, true, "-1234500"),
            ("12.5", None, -2, false, "0.125"),
            (" 0.00001 ", None, 0, false, "0.00001"),
            ("1.50", None, 0, false, "1.5"),
            ("70", None, -2, false, "0.7"),
            ("+7", None, 0, false, "7"),
            (".5", None, 0, false, "0.5"),
            ("5.", None, 2, false, "500"),
            ("—", Some("fixed-zero"), 6, true, "0"),
            ("0", None, 0, true, "0"),
            (
                "55,681",
                Some("num-dot-decimal"),
                12,
                false,
                "55681000000000000",
            ),
        ];
        for (displayed, format, scale, negative, expected) in cases {
            assert_eq!(
                value(displayed, format, scale, negative),
                expected,
                "{displayed}"
            );
        }
    }

    #[test]
    fn rejects_values_that_are_not_non_negative_numbers() {
        for displayed in ["-5", "1,000", "", "1e3", "INF", "five"] {
            assert_eq!(
                value(displayed, None, 0, false),
                format!("Invalid({:?})", displayed.trim())
            );
        }
    }

    #[test]
    fn reports_transformation_failures() {
        assert!(value("abc", Some("num-dot-decimal"), 0, false).starts_with("Transform("));
        assert!(value("1", Some("no-such-format"), 0, false).starts_with("Transform("));
    }

    #[test]
    fn never_rounds_out_of_range_numbers() {
        let digits = "1234567890123456789012345678";
        assert_eq!(value(digits, None, 0, false), digits);
        assert_eq!(value(digits, None, 1, false), format!("{digits}0"));
        assert_eq!(
            value(digits, None, 2, false),
            format!("OutOfRange({digits:?})")
        );
        assert_eq!(value("1", None, -29, false), "OutOfRange(\"1\")");
        assert_eq!(value("1", None, i32::MAX, false), "OutOfRange(\"1\")");
        assert_eq!(value("1", None, i32::MIN, false), "OutOfRange(\"1\")");
        assert_eq!(
            value("0.12345678901234567890123456789", None, 0, false),
            "Invalid(\"0.12345678901234567890123456789\")"
        );
    }

    proptest! {
        #[test]
        fn scaling_moves_the_decimal_point(mantissa in 0_i64..=i64::MAX, places in 0_u32..10, scale in -10_i32..10) {
            let displayed = Decimal::new(mantissa, places).to_string();
            let scaled: Decimal = value(&displayed, None, scale, false).parse().unwrap();
            let factor = Decimal::from_i128_with_scale(10_i128.pow(scale.unsigned_abs()), 0);
            let expected = if scale >= 0 {
                Decimal::new(mantissa, places) * factor
            } else {
                Decimal::new(mantissa, places) / factor
            };
            prop_assert_eq!(scaled, expected);
        }

        #[test]
        fn sign_negates_any_non_zero_value(mantissa in 1_i64..=i64::MAX, places in 0_u32..10) {
            let number = Decimal::new(mantissa, places);
            prop_assert_eq!(
                value(&number.to_string(), None, 0, true),
                format!("-{}", number.normalize())
            );
        }
    }
}
