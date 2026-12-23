//! The U.S. Securities and Exchange Commission (EDGAR).
//!
//! ixtick is not affiliated with or endorsed by the SEC.
//!
//! The `ixt-sec` transformations follow the SEC transformation registry published with
//! the EDGAR validation software. Durations are computed with exact decimal arithmetic.

mod countries;
mod durations;
mod names;
mod words;

use super::Regulator;
use crate::{model::QName, transform::TransformRegistry};

/// Namespace of the SEC transformation registry.
pub const IXT_SEC: &str = "http://www.sec.gov/inlineXBRL/transformation/2015-08-31";

/// The SEC regulator, which callers reach as `sec` through
/// [`regulator::find`](crate::regulator::find).
///
/// ```
/// use ixtick_core::{QName, transform::TransformRegistry};
///
/// let sec = ixtick_core::regulator::find("sec").unwrap();
/// let mut registry = TransformRegistry::xbrl_international();
/// sec.register_transforms(&mut registry);
/// let duryear = QName::new(sec.transform_namespaces()[0], "duryear");
/// assert_eq!(registry.apply(&duryear, "7.3").as_deref(), Ok("P7Y3M18D"));
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sec;

type Function = fn(&str) -> Option<String>;

const TRANSFORMS: [(&str, Function); 18] = [
    ("duryear", durations::years),
    ("durmonth", durations::months),
    ("durweek", durations::weeks),
    ("durday", durations::days),
    ("durhour", durations::hours),
    ("datequarterend", durations::quarter_end),
    ("numinf", |_| Some("INF".to_owned())),
    ("numneginf", |_| Some("-INF".to_owned())),
    ("numnan", |_| Some("NaN".to_owned())),
    ("numwordsen", words::number),
    ("durwordsen", words::duration),
    ("boolballotbox", names::ballot_box_boolean),
    ("yesnoballotbox", names::ballot_box_yes_no),
    ("stateprovnameen", names::state_or_province),
    ("countrynameen", countries::country),
    ("edgarprovcountryen", countries::edgar_location),
    ("exchnameen", names::exchange),
    ("entityfilercategoryen", names::filer_category),
];

impl Regulator for Sec {
    fn id(&self) -> &'static str {
        "sec"
    }

    fn transform_namespaces(&self) -> &'static [&'static str] {
        &[IXT_SEC]
    }

    fn register_transforms(&self, registry: &mut TransformRegistry) {
        for (local_name, function) in TRANSFORMS {
            registry.register(QName::new(IXT_SEC, local_name), function);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_every_transformation_under_the_sec_namespace() {
        let mut registry = TransformRegistry::new();
        Sec.register_transforms(&mut registry);
        for (local_name, _) in TRANSFORMS {
            assert!(
                registry.contains(&QName::new(IXT_SEC, local_name)),
                "{local_name}"
            );
        }
        assert_eq!(Sec.id(), "sec");
    }

    #[test]
    fn special_numbers_ignore_their_input() {
        let apply = |name: &str| {
            TRANSFORMS
                .iter()
                .find(|(n, _)| *n == name)
                .and_then(|(_, f)| f("-"))
        };
        assert_eq!(apply("numinf").as_deref(), Some("INF"));
        assert_eq!(apply("numneginf").as_deref(), Some("-INF"));
        assert_eq!(apply("numnan").as_deref(), Some("NaN"));
    }
}
