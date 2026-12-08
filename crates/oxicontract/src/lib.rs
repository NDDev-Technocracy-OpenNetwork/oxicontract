#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![doc = include_str!("../README.md")]

mod bundle;
mod config;
mod files;
mod projection;
mod workspace;

use std::{io, path::PathBuf};

pub use bundle::{Release, verify_bundle};
pub use config::Config;
pub use workspace::{Workspace, compile_i18n, compile_pii, generate_artifacts};

/// The reason a contract operation failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Reading or writing a path failed.
    #[error("{path}: {source}")]
    Io {
        /// Path being accessed.
        path: PathBuf,
        /// Filesystem error.
        source: io::Error,
    },
    /// A TOML document could not be read.
    #[error("{path}: {source}")]
    Toml {
        /// Document path.
        path: PathBuf,
        /// Parsing or decoding error.
        source: Box<toml_edit::de::Error>,
    },
    /// JSON parsing or serialization failed.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// The message catalog compiler rejected an input.
    #[error(transparent)]
    I18n(Box<oxii18n::Error>),
    /// The privacy contract compiler rejected an input.
    #[error(transparent)]
    Pii(Box<oxipii::Error>),
    /// Manifest settings or paths conflict.
    #[error("{0}")]
    Config(String),
    /// A custom artifact or its schema is invalid.
    #[error("custom artifact {id:?}: {reason}")]
    Custom {
        /// Artifact ID from the manifest.
        id: String,
        /// Validation or serialization diagnostic.
        reason: String,
    },
    /// Generated files have drifted.
    #[error(
        "generated artifacts differ:\n{0}\nRun oxicontract generate and remove unexpected files."
    )]
    Drift(String),
    /// A consumer file or directory differs from its projection.
    #[error("{0}")]
    Projection(String),
    /// Git could not resolve or verify the inputs for a release.
    #[error("{0}")]
    Git(String),
    /// The release failed an integrity or format check.
    #[error("{0}")]
    Bundle(String),
}

impl From<oxii18n::Error> for Error {
    fn from(source: oxii18n::Error) -> Self {
        Self::I18n(Box::new(source))
    }
}

impl From<oxipii::Error> for Error {
    fn from(source: oxipii::Error) -> Self {
        Self::Pii(Box::new(source))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn error_size_stays_below_the_large_error_threshold() {
        assert!(std::mem::size_of::<super::Error>() < 128);
    }
}
