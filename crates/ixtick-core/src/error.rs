//! Errors returned by `ixtick-core`.

use crate::{limits::Limit, model::QName};

/// Result type used throughout `ixtick-core`.
pub type Result<T> = std::result::Result<T, Error>;

/// An error that stops the processing of a report.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The input exceeded one of the configured [`Limits`](crate::Limits).
    #[error("{limit} limit exceeded: {actual} is above the maximum of {max}")]
    LimitExceeded {
        /// The limit that was exceeded.
        limit: Limit,
        /// The value found in the input.
        actual: usize,
        /// The configured maximum.
        max: usize,
    },

    /// A taxonomy or report package breaks the Taxonomy Packages 1.0 or Report
    /// Package 1.0 specification, or is not a ZIP archive.
    #[error("invalid package ({code}): {message}")]
    InvalidPackage {
        /// The error code of the specification, such as `tpe:metadataFileNotFound`
        /// or `rpe:missingReport`.
        code: &'static str,
        /// What is wrong.
        message: String,
    },

    /// A URL given to locate a document is not a valid absolute URL.
    #[error("invalid URL `{url}`")]
    InvalidUrl {
        /// The URL as given.
        url: String,
    },

    /// The input is not well-formed XML, or uses an entity that is neither predefined
    /// nor a character reference.
    #[error("malformed XML at byte {position}: {message}")]
    Xml {
        /// What was wrong.
        message: String,
        /// Byte offset in the input.
        position: u64,
    },

    /// A required attribute is missing.
    #[error("missing attribute `{attribute}` on {element} at byte {position}")]
    MissingAttribute {
        /// The element missing the attribute.
        element: &'static str,
        /// The attribute's local name.
        attribute: &'static str,
        /// Byte offset in the input.
        position: u64,
    },

    /// A required child element is missing.
    #[error("missing {child} in {element} at byte {position}")]
    MissingElement {
        /// The element missing the child.
        element: &'static str,
        /// The missing child.
        child: &'static str,
        /// Byte offset in the input.
        position: u64,
    },

    /// An element appeared where the XBRL specification does not allow it.
    #[error("unexpected element {child} in {element} at byte {position}")]
    UnexpectedElement {
        /// The parent element.
        element: &'static str,
        /// The unexpected child, as written in the input.
        child: String,
        /// Byte offset in the input.
        position: u64,
    },

    /// Two contexts, two units, or two facts, continuations or footnotes share an
    /// identifier.
    #[error("duplicate identifier `{id}` at byte {position}")]
    DuplicateId {
        /// The repeated identifier.
        id: String,
        /// Byte offset in the input.
        position: u64,
    },

    /// A qualified name uses a prefix with no namespace binding in scope.
    #[error("unbound namespace prefix `{prefix}` at byte {position}")]
    UnboundPrefix {
        /// The prefix.
        prefix: String,
        /// Byte offset in the input.
        position: u64,
    },

    /// A value is not a valid qualified name.
    #[error("invalid qualified name `{value}` at byte {position}")]
    InvalidQName {
        /// The value as written in the input.
        value: String,
        /// Byte offset in the input.
        position: u64,
    },

    /// A period date is neither an `xs:date` nor an `xs:dateTime` without time zone.
    #[error("invalid date `{value}` at byte {position}")]
    InvalidDate {
        /// The value as written in the input.
        value: String,
        /// Byte offset in the input.
        position: u64,
    },

    /// An attribute has a value its element does not allow.
    #[error("invalid value `{value}` for attribute `{attribute}` on {element} at byte {position}")]
    InvalidAttribute {
        /// The element carrying the attribute.
        element: &'static str,
        /// The attribute's local name.
        attribute: &'static str,
        /// The value as written in the input.
        value: String,
        /// Byte offset in the input.
        position: u64,
    },
    /// An element carries two attributes that exclude each other, such as `decimals`
    /// and `precision`, or `decimals` on a nil fact.
    #[error(
        "attributes `{first}` and `{second}` exclude each other on {element} at byte {position}"
    )]
    ConflictingAttributes {
        /// The element carrying the attributes.
        element: &'static str,
        /// The first attribute's local name.
        first: &'static str,
        /// The second attribute's local name.
        second: &'static str,
        /// Byte offset in the input.
        position: u64,
    },
    /// The content of a fact breaks the Inline XBRL rules, for example a numeric fact
    /// that is empty or mixes text with a nested fact.
    #[error("invalid content in {element} at byte {position}: {reason}")]
    InvalidContent {
        /// The element with the invalid content.
        element: &'static str,
        /// What is wrong.
        reason: &'static str,
        /// Byte offset in the input.
        position: u64,
    },
    /// A nested numeric fact does not match the fact around it in an attribute that
    /// must be the same, such as `format` or `scale`.
    #[error("nested ix:nonFraction differs in `{attribute}` from its parent at byte {position}")]
    NestedMismatch {
        /// The attribute's local name.
        attribute: &'static str,
        /// Byte offset in the input.
        position: u64,
    },
    /// The displayed value of a fact could not be transformed by its `format`.
    #[error("{source} at byte {position}")]
    Transform {
        /// Why the transformation failed.
        source: TransformError,
        /// Byte offset in the input.
        position: u64,
    },
    /// The value of a numeric fact is not a decimal number; without a `format`, it must
    /// also be non-negative, since the sign is given by the `sign` attribute.
    #[error("invalid number `{value}` at byte {position}")]
    InvalidNumber {
        /// The value after any transformation.
        value: String,
        /// Byte offset in the input.
        position: u64,
    },
    /// A number cannot be represented exactly once its `scale` is applied.
    #[error("number `{value}` with scale {scale} cannot be represented exactly at byte {position}")]
    NumberOutOfRange {
        /// The value before scaling.
        value: String,
        /// The power of ten it was to be multiplied by.
        scale: i32,
        /// Byte offset in the input.
        position: u64,
    },
    /// A fact refers to a context that the report does not define.
    #[error("unknown context `{id}` at byte {position}")]
    UnknownContext {
        /// The referenced identifier.
        id: String,
        /// Byte offset of the fact in the input.
        position: u64,
    },
    /// A fact refers to a unit that the report does not define.
    #[error("unknown unit `{id}` at byte {position}")]
    UnknownUnit {
        /// The referenced identifier.
        id: String,
        /// Byte offset of the fact in the input.
        position: u64,
    },
    /// A `continuedAt` attribute names no `ix:continuation` of the document.
    #[error("`continuedAt` refers to `{id}`, which is not an ix:continuation, at byte {position}")]
    DanglingContinuation {
        /// The referenced identifier.
        id: String,
        /// Byte offset of the element carrying the reference.
        position: u64,
    },
    /// An `ix:continuation` is the target of more than one `continuedAt`, which
    /// includes a chain that loops back on itself.
    #[error("ix:continuation `{id}` is continued more than once at byte {position}")]
    ContinuationReused {
        /// The continuation's identifier.
        id: String,
        /// Byte offset of the element where the chain starts.
        position: u64,
    },
    /// An `ix:continuation` is not reached from any fact or footnote.
    #[error("ix:continuation `{id}` is not continued from any fact or footnote at byte {position}")]
    UnreferencedContinuation {
        /// The continuation's identifier.
        id: String,
        /// Byte offset of the continuation.
        position: u64,
    },
    /// A part of a continuation chain is nested inside another part of the same chain.
    #[error("ix:continuation `{id}` is nested inside its own chain at byte {position}")]
    NestedContinuation {
        /// The continuation's identifier.
        id: String,
        /// Byte offset of the element where the chain starts.
        position: u64,
    },
    /// An error in one document of an Inline XBRL document set; the position the
    /// error carries, if any, is a byte offset in that document.
    #[error("{document}: {error}")]
    InDocument {
        /// The URL of the document, as the document set gives it.
        document: String,
        /// The error found in it.
        error: Box<Error>,
    },
    /// A document set names one document twice: two of its URLs are the same once
    /// normalized as the taxonomy loader normalizes the URLs it reads.
    #[error("the document set names `{url}` more than once")]
    RepeatedDocument {
        /// The URL, normalized.
        url: String,
    },
    /// A `decimals` attribute was neither `INF` nor an integer.
    #[error("invalid decimals value `{value}`: expected `INF` or an integer")]
    InvalidDecimals {
        /// The attribute value as written in the report.
        value: String,
    },
}

impl Error {
    /// The byte offset the error carries, for the reader to turn an offset in the
    /// decoded text into one in the input. Every variant is named, so that a new one
    /// with a position cannot be left out of that translation.
    pub(crate) fn position_mut(&mut self) -> Option<&mut u64> {
        match self {
            Self::Xml { position, .. }
            | Self::MissingAttribute { position, .. }
            | Self::MissingElement { position, .. }
            | Self::UnexpectedElement { position, .. }
            | Self::DuplicateId { position, .. }
            | Self::UnboundPrefix { position, .. }
            | Self::InvalidQName { position, .. }
            | Self::InvalidDate { position, .. }
            | Self::InvalidAttribute { position, .. }
            | Self::ConflictingAttributes { position, .. }
            | Self::InvalidContent { position, .. }
            | Self::NestedMismatch { position, .. }
            | Self::Transform { position, .. }
            | Self::InvalidNumber { position, .. }
            | Self::NumberOutOfRange { position, .. }
            | Self::UnknownContext { position, .. }
            | Self::UnknownUnit { position, .. }
            | Self::DanglingContinuation { position, .. }
            | Self::ContinuationReused { position, .. }
            | Self::UnreferencedContinuation { position, .. }
            | Self::NestedContinuation { position, .. } => Some(position),
            Self::LimitExceeded { .. }
            | Self::InvalidPackage { .. }
            | Self::InvalidUrl { .. }
            | Self::InvalidDecimals { .. }
            | Self::InDocument { .. }
            | Self::RepeatedDocument { .. } => None,
        }
    }

    /// The error itself, without the document of a document set it was found in.
    ///
    /// ```
    /// use ixtick_core::Error;
    ///
    /// let error = Error::InvalidUrl { url: "x".into() };
    /// assert_eq!(error.root(), &error);
    /// ```
    #[must_use]
    pub fn root(&self) -> &Self {
        match self {
            Self::InDocument { error, .. } => error.root(),
            other => other,
        }
    }
}

/// An error applying a transformation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TransformError {
    /// No transformation is registered under the name.
    #[error("transformation {name} is not registered")]
    Unknown {
        /// The requested transformation.
        name: QName,
    },
    /// The transformation belongs to a regulator that was not chosen.
    #[error("the `{regulator}` regulator, which was not chosen, defines transformation {name}")]
    NotChosen {
        /// The requested transformation.
        name: QName,
        /// The identifier of the regulator it belongs to, such as `sec`.
        regulator: String,
    },
    /// The input does not match the transformation.
    #[error("`{input}` is not valid input for transformation {name}")]
    InvalidInput {
        /// The transformation.
        name: QName,
        /// The input as written in the document.
        input: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_exceeded_message_names_limit_and_values() {
        let error = Error::LimitExceeded {
            limit: Limit::Facts,
            actual: 11,
            max: 10,
        };
        assert_eq!(
            error.to_string(),
            "facts limit exceeded: 11 is above the maximum of 10"
        );
    }

    #[test]
    fn invalid_decimals_message_quotes_value() {
        let error = Error::InvalidDecimals {
            value: "two".to_owned(),
        };
        assert_eq!(
            error.to_string(),
            "invalid decimals value `two`: expected `INF` or an integer"
        );
    }
}
