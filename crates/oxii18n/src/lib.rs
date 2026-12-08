#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![doc = include_str!("../README.md")]

mod artifacts;
mod catalog;
mod error;
mod names;
mod targets;
mod validate;

pub use artifacts::{ArtifactSet, CompiledArtifacts, DriftReport, check_directory};
pub use catalog::{Direction, LocaleMeta, Message, MessageCatalog, Surface};
pub use error::{Error, MessageError};
pub use validate::{PlaceholderKind, ValidatedCatalog, ValidatorOptions};
