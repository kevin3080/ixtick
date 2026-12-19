use std::fmt;

use super::QName;

/// The unit of measure of numeric facts (`xbrli:unit`).
///
/// A simple unit has one numerator, such as `iso4217:USD`. A divide unit has
/// numerators and denominators, such as `iso4217:USD/xbrli:shares`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Unit {
    /// The unit identifier referenced by facts.
    pub id: String,
    /// Measures multiplied in the numerator.
    pub numerators: Vec<QName>,
    /// Measures multiplied in the denominator; empty for a simple unit.
    pub denominators: Vec<QName>,
}

/// Formats the measures as `a*b/c*d`.
///
/// ```
/// use ixtick_core::{QName, Unit};
///
/// let usd = QName::new("http://www.xbrl.org/2003/iso4217", "USD").with_prefix("iso4217");
/// let shares = QName::new("http://www.xbrl.org/2003/instance", "shares").with_prefix("xbrli");
/// let unit = Unit { id: "usdPerShare".into(), numerators: vec![usd], denominators: vec![shares] };
/// assert_eq!(unit.to_string(), "iso4217:USD/xbrli:shares");
/// ```
impl fmt::Display for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_measures(f, &self.numerators)?;
        if !self.denominators.is_empty() {
            f.write_str("/")?;
            write_measures(f, &self.denominators)?;
        }
        Ok(())
    }
}

fn write_measures(f: &mut fmt::Formatter<'_>, measures: &[QName]) -> fmt::Result {
    for (index, measure) in measures.iter().enumerate() {
        if index > 0 {
            f.write_str("*")?;
        }
        write!(f, "{measure}")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure(local_name: &str) -> QName {
        QName::new("http://example.com", local_name).with_prefix("ex")
    }

    #[test]
    fn simple_unit_has_no_slash() {
        let unit = Unit {
            id: "u".into(),
            numerators: vec![measure("pure")],
            denominators: vec![],
        };
        assert_eq!(unit.to_string(), "ex:pure");
    }

    #[test]
    fn multiplied_measures_are_joined_with_asterisks() {
        let unit = Unit {
            id: "u".into(),
            numerators: vec![measure("a"), measure("b")],
            denominators: vec![measure("c"), measure("d")],
        };
        assert_eq!(unit.to_string(), "ex:a*ex:b/ex:c*ex:d");
    }
}
