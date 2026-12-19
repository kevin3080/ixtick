//! Errors returned by `ixtick-core`.

use crate::limits::Limit;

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

    /// A `decimals` attribute was neither `INF` nor an integer.
    #[error("invalid decimals value `{value}`: expected `INF` or an integer")]
    InvalidDecimals {
        /// The attribute value as written in the report.
        value: String,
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
