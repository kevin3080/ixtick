use std::fmt;

use jiff::civil;

use super::QName;

/// The entity, period and dimensions a fact refers to (`xbrli:context`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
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
#[non_exhaustive]
pub struct Entity {
    /// The identifier scheme, for example `http://www.sec.gov/CIK`.
    pub scheme: String,
    /// The identifier within the scheme, for example a CIK or a tax number.
    pub identifier: String,
    /// Dimensions declared in the entity's segment.
    pub segment: Vec<Dimension>,
}

impl Context {
    /// A context of `entity` over `period`, with no dimensions in its scenario.
    ///
    /// ```
    /// use ixtick_core::{Context, Entity, Period};
    ///
    /// let context = Context::new("c-1", Entity::new("http://www.sec.gov/CIK", "1"), Period::Forever);
    /// assert!(context.scenario.is_empty());
    /// ```
    #[must_use]
    pub fn new(id: impl Into<String>, entity: Entity, period: Period) -> Self {
        Self {
            id: id.into(),
            entity,
            period,
            scenario: Vec::new(),
        }
    }
}

impl Entity {
    /// The entity `identifier` in `scheme`, with no dimensions in its segment.
    ///
    /// ```
    /// use ixtick_core::Entity;
    ///
    /// let entity = Entity::new("http://www.sec.gov/CIK", "0000320193");
    /// assert_eq!(entity.identifier, "0000320193");
    /// ```
    #[must_use]
    pub fn new(scheme: impl Into<String>, identifier: impl Into<String>) -> Self {
        Self {
            scheme: scheme.into(),
            identifier: identifier.into(),
            segment: Vec::new(),
        }
    }
}

/// The period a fact refers to.
///
/// XBRL 2.1 defines exactly these three forms of period, so the enum is exhaustive and
/// a `match` on it needs no wildcard arm.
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
/// XBRL 2.1 allows only an `xs:date` or an `xs:dateTime` in a period, so the enum is
/// exhaustive and a `match` on it needs no wildcard arm.
///
/// XBRL periods are usually plain dates. A date keeps its form as written;
/// [`as_start`](Self::as_start) and [`as_end`](Self::as_end) give the point in time it
/// stands for, as XBRL 2.1 defines it.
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

impl PeriodDate {
    /// The point in time this date stands for as the start of a period: a plain date
    /// means the start of that day.
    ///
    /// ```
    /// use ixtick_core::PeriodDate;
    /// use jiff::civil::date;
    ///
    /// let start = PeriodDate::Date(date(2026, 1, 1)).as_start();
    /// assert_eq!(start, date(2026, 1, 1).at(0, 0, 0, 0));
    /// ```
    #[must_use]
    pub fn as_start(self) -> civil::DateTime {
        match self {
            Self::Date(date) => date.to_datetime(civil::Time::midnight()),
            Self::DateTime(date_time) => date_time,
        }
    }

    /// The point in time this date stands for as an instant or the end of a period: a
    /// plain date means the end of that day, which is midnight of the next one.
    ///
    /// ```
    /// use ixtick_core::PeriodDate;
    /// use jiff::civil::date;
    ///
    /// let end = PeriodDate::Date(date(2026, 12, 31)).as_end();
    /// assert_eq!(end, date(2027, 1, 1).at(0, 0, 0, 0));
    /// ```
    #[must_use]
    pub fn as_end(self) -> civil::DateTime {
        match self {
            // The last representable day has no next midnight; its last instant is
            // the closest point in time.
            Self::Date(date) => date.tomorrow().map_or(civil::DateTime::MAX, |next| {
                next.to_datetime(civil::Time::midnight())
            }),
            Self::DateTime(date_time) => date_time,
        }
    }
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
///
/// XBRL Dimensions 1.0 defines only explicit and typed dimensions, so the enum is
/// exhaustive and a `match` on it needs no wildcard arm.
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
        /// The text content of the typed member, trimmed.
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
    fn new_contexts_and_entities_have_no_dimensions() {
        let entity = Entity::new("urn:s", "1");
        assert_eq!(
            (entity.scheme.as_str(), entity.identifier.as_str()),
            ("urn:s", "1")
        );
        assert_eq!(entity.segment, []);
        let context = Context::new("c", entity.clone(), Period::Forever);
        assert_eq!(context.id, "c");
        assert_eq!(context.entity, entity);
        assert_eq!(context.period, Period::Forever);
        assert_eq!(context.scenario, []);
    }

    #[test]
    fn date_time_displays_in_xsd_format() {
        let date_time = civil::date(2025, 12, 31).at(23, 59, 0, 0);
        assert_eq!(
            PeriodDate::DateTime(date_time).to_string(),
            "2025-12-31T23:59:00"
        );
    }

    #[test]
    fn date_times_stand_for_themselves_and_the_last_day_ends_at_the_maximum() {
        let date_time = civil::date(2025, 12, 31).at(23, 59, 0, 0);
        assert_eq!(PeriodDate::DateTime(date_time).as_start(), date_time);
        assert_eq!(PeriodDate::DateTime(date_time).as_end(), date_time);
        assert_eq!(
            PeriodDate::Date(civil::Date::MAX).as_end(),
            civil::DateTime::MAX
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
