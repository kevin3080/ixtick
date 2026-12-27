use std::sync::Arc;

use rust_decimal::Decimal;

use super::{Decimals, QName};

/// A single reported value: a concept, a context and, for numbers, a unit.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Fact {
    /// The fact identifier, when the report gives one.
    pub id: Option<String>,
    /// The concept reported, for example `us-gaap:Assets`.
    pub concept: QName,
    /// The identifier of the fact's [`Context`](super::Context).
    pub context_ref: String,
    /// The identifier of the fact's [`Unit`](super::Unit); numeric facts only.
    pub unit_ref: Option<String>,
    /// The value, after any format transformation, scale and sign were applied.
    pub value: FactValue,
    /// The declared accuracy; numeric facts only.
    pub decimals: Option<Decimals>,
    /// The language of a text fact (`xml:lang`), such as `en-US`, when the report
    /// declares one; numeric facts have none.
    pub language: Option<Arc<str>>,
    /// How the fact appeared in an Inline XBRL document; `None` for other formats.
    pub inline: Option<InlineSource>,
}

/// The value of a fact.
///
/// ```
/// use ixtick_core::FactValue;
/// use rust_decimal::Decimal;
///
/// let value = FactValue::Numeric(Decimal::new(39_103_500, 2));
/// assert_eq!(value.as_numeric(), Some(Decimal::new(39_103_500, 2)));
/// assert_eq!(value.as_text(), None);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum FactValue {
    /// The fact is explicitly nil (`xsi:nil="true"`).
    Nil,
    /// An exact decimal number.
    Numeric(Decimal),
    /// A non-numeric value, such as text, a date, a duration or a boolean, in its
    /// XML Schema lexical form.
    Text(String),
}

impl FactValue {
    /// The number, if the value is numeric.
    #[must_use]
    pub fn as_numeric(&self) -> Option<Decimal> {
        match self {
            Self::Numeric(number) => Some(*number),
            Self::Nil | Self::Text(_) => None,
        }
    }

    /// The text, if the value is non-numeric.
    #[must_use]
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Nil | Self::Numeric(_) => None,
        }
    }

    /// Whether the value is nil.
    #[must_use]
    pub fn is_nil(&self) -> bool {
        matches!(self, Self::Nil)
    }
}

/// Inline XBRL details describing how a fact was displayed in the document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct InlineSource {
    /// The transformation applied to the displayed text (`format` attribute).
    pub format: Option<QName>,
    /// The power of ten the displayed number was multiplied by (`scale` attribute).
    pub scale: Option<i32>,
    /// Whether the fact was inside `ix:hidden` and therefore not displayed.
    pub hidden: bool,
    /// Whether a text fact's value is XHTML markup (`escape="true"`) rather than plain
    /// text.
    pub escape: bool,
    /// Byte offset of the fact's start tag in the input, whatever its encoding, to
    /// trace the value back to its source; [`line_columns`](crate::line_columns) gives
    /// its line and column.
    pub offset: u64,
    /// The index in [`Report::documents`](crate::Report::documents) of the document
    /// [`offset`](Self::offset) is in: always 0 for a report read from one document.
    #[cfg_attr(feature = "serde", serde(default))]
    pub document: usize,
    /// The text as displayed, before any transformation or scale: always for numeric
    /// facts, and for text facts with a `format`.
    pub displayed: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_value_accessors() {
        let value = FactValue::Text("P4Y".into());
        assert_eq!(value.as_text(), Some("P4Y"));
        assert_eq!(value.as_numeric(), None);
        assert!(!value.is_nil());
    }

    #[test]
    fn nil_value_accessors() {
        assert!(FactValue::Nil.is_nil());
        assert_eq!(FactValue::Nil.as_numeric(), None);
        assert_eq!(FactValue::Nil.as_text(), None);
    }
}
