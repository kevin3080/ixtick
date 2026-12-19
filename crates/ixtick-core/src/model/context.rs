use std::fmt;

use jiff::civil;

use super::QName;

/// The entity, period and dimensions a fact refers to (`xbrli:context`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Context {
    /// The context identifier referenced by facts.
    pub id: String,
    /// The reporting entity.
    pub entity: Entity,
    /// The reporting period.
    pub period: Period,
    /// Dimensions declared in the context's scenario.
    pub scenario: Vec<Dimension>,
}

/// The reporting entity of a context.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Entity {
    /// The identifier scheme, for example `http://www.sec.gov/CIK`.
    pub scheme: String,
    /// The identifier within the scheme, for example a CIK or a tax number.
    pub identifier: String,
    /// Dimensions declared in the entity's segment.
    pub segment: Vec<Dimension>,
}

/// The period a fact refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Period {
    /// A point in time, such as a balance sheet date.
    Instant(PeriodDate),
    /// A span of time, such as a fiscal year.
    Duration {
        /// The first day of the period.
        start: PeriodDate,
        /// The last day of the period.
        end: PeriodDate,
    },
    /// A period without bounds.
    Forever,
}

/// A date or date-time as written in a period.
///
/// XBRL periods are usually plain dates. The meaning of a date as the end of a period
/// (the end of that day) is part of the XBRL specification and is left to consumers.
///
/// ```
/// use ixtick_core::PeriodDate;
/// use jiff::civil::date;
///
/// assert_eq!(PeriodDate::Date(date(2026, 9, 26)).to_string(), "2026-09-26");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PeriodDate {
    /// A date (`xs:date`).
    Date(civil::Date),
    /// A date and time (`xs:dateTime`).
    DateTime(civil::DateTime),
}

impl fmt::Display for PeriodDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Date(date) => write!(f, "{date}"),
            Self::DateTime(date_time) => write!(f, "{date_time}"),
        }
    }
}

/// A dimension qualifying a context, from XBRL Dimensions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Dimension {
    /// A dimension whose value is a member defined in a taxonomy.
    Explicit {
        /// The dimension (axis).
        dimension: QName,
        /// The member of the dimension.
        member: QName,
    },
    /// A dimension whose value is free content, such as an identifier.
    Typed {
        /// The dimension (axis).
        dimension: QName,
        /// The content of the typed member, with whitespace collapsed.
        value: String,
    },
}

impl Dimension {
    /// The dimension (axis) this value belongs to.
    ///
    /// ```
    /// use ixtick_core::{Dimension, QName};
    ///
    /// let axis = QName::new("http://fasb.org/srt/2025", "ProductOrServiceAxis");
    /// let typed = Dimension::Typed { dimension: axis.clone(), value: "A-1".into() };
    /// assert_eq!(typed.dimension(), &axis);
    /// ```
    #[must_use]
    pub fn dimension(&self) -> &QName {
        match self {
            Self::Explicit { dimension, .. } | Self::Typed { dimension, .. } => dimension,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_time_displays_in_xsd_format() {
        let date_time = civil::date(2025, 12, 31).at(23, 59, 0, 0);
        assert_eq!(
            PeriodDate::DateTime(date_time).to_string(),
            "2025-12-31T23:59:00"
        );
    }

    #[test]
    fn explicit_dimension_exposes_its_axis() {
        let axis = QName::new("http://fasb.org/srt/2025", "ProductOrServiceAxis");
        let member = QName::new("http://fasb.org/us-gaap/2025", "ProductMember");
        let explicit = Dimension::Explicit {
            dimension: axis.clone(),
            member,
        };
        assert_eq!(explicit.dimension(), &axis);
    }
}
