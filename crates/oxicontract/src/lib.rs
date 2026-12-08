#![forbid(unsafe_code)]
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
        source: toml_edit::de::Error,
    },
    /// JSON parsing or serialization failed.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// The message catalog compiler rejected an input.
    #[error(transparent)]
    I18n(#[from] oxii18n::Error),
    /// The privacy contract compiler rejected an input.
    #[error(transparent)]
    Pii(#[from] oxipii::Error),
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
