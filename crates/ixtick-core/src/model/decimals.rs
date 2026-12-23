use std::{fmt, str::FromStr};

use crate::error::Error;

/// The accuracy a filer declares for a numeric fact through its `decimals` attribute.
///
/// XBRL 2.1 allows only `INF` or an integer in `decimals`, so the enum is exhaustive
/// and a `match` on it needs no wildcard arm.
///
/// ```
/// use ixtick_core::Decimals;
///
/// assert_eq!("-6".parse::<Decimals>()?, Decimals::Places(-6));
/// assert_eq!("INF".parse::<Decimals>()?, Decimals::Infinite);
/// # Ok::<(), ixtick_core::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Decimals {
    /// The value is exact (`INF`).
    Infinite,
    /// The value is accurate to this many decimal places; negative values round to
    /// tens, hundreds, thousands and so on.
    Places(i32),
}

impl FromStr for Decimals {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let trimmed = value.trim();
        if trimmed == "INF" {
            return Ok(Self::Infinite);
        }
        trimmed
            .parse()
            .map(Self::Places)
            .map_err(|_unparsable| Error::InvalidDecimals {
                value: value.to_owned(),
            })
    }
}

impl fmt::Display for Decimals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Infinite => f.write_str("INF"),
            Self::Places(places) => write!(f, "{places}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_integers_and_inf() {
        assert_eq!("2".parse::<Decimals>(), Ok(Decimals::Places(2)));
        assert_eq!(" -3 ".parse::<Decimals>(), Ok(Decimals::Places(-3)));
        assert_eq!("INF".parse::<Decimals>(), Ok(Decimals::Infinite));
    }

    #[test]
    fn rejects_other_values() {
        for value in ["", "inf", "1.5", "two"] {
            assert_eq!(
                value.parse::<Decimals>(),
                Err(Error::InvalidDecimals {
                    value: value.to_owned()
                })
            );
        }
    }

    #[test]
    fn display_round_trips() {
        for decimals in [
            Decimals::Infinite,
            Decimals::Places(-6),
            Decimals::Places(2),
        ] {
            assert_eq!(decimals.to_string().parse::<Decimals>(), Ok(decimals));
        }
    }
}
