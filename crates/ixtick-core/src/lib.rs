//! Exact, validated XBRL extraction.
//!
//! `ixtick-core` turns XBRL reports into a typed model whose numeric values are exact
//! decimals. The model is independent of the input format and of the regulator that
//! received the report; see the architecture decision records in `docs/adr`.
//!
//! # Features
//!
//! - `sec` (default): the U.S. Securities and Exchange Commission regulator, with its
//!   `ixt-sec` transformations.
//! - `serde`: derives `Serialize` and `Deserialize` for the model. Numeric values are
//!   serialized as decimal strings so they stay exact.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod error;
pub mod inline;
pub mod limits;
pub mod model;
pub mod regulator;
mod resources;
pub mod transform;
mod xml;

pub use error::{Error, Result};
pub use limits::{Limit, Limits};
pub use model::{
    Context, Decimals, Dimension, Entity, Fact, FactValue, InlineSource, Period, PeriodDate, QName,
    Report, Unit, Warning,
};
