use std::{fmt, io, path::PathBuf};

/// The invariant requiring an erasure step to precede another.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum OrderConstraint {
    /// A foreign key references the parent table.
    ForeignKey,
    /// A logical reference points to the parent table.
    LogicalReference,
    /// An object operation needs its relational key.
    ObjectKey,
    /// A predicate reads a column before it is repointed.
    ReadBeforeRepoint,
}

impl fmt::Display for OrderConstraint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ForeignKey => "foreign key",
            Self::LogicalReference => "logical reference",
            Self::ObjectKey => "object key availability",
            Self::ReadBeforeRepoint => "read before repoint",
        })
    }
}

/// A failure to read, validate, compile, or compare a privacy contract.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The TOML does not match the contract schema.
    #[error(transparent)]
    Toml(#[from] toml_edit::de::Error),
    /// The declaration or generated rules use an unsupported version.
    #[error("unsupported schema version {0}, expected 1")]
    SchemaVersion(u32),
    /// A declaration violates a semantic constraint.
    #[error("{location}: {reason}")]
    Invalid {
        /// Declaration or field identifier.
        location: String,
        /// The violated constraint.
        reason: String,
    },
    /// A value family contains a regex that cannot be compiled.
    #[error("invalid regex for value family {family:?}: {source}")]
    Regex {
        /// Value family identifier.
        family: String,
        /// Regex compilation error.
        source: regex::Error,
    },
    /// The erasure dependencies contain a cycle.
    #[error("erasure dependency cycle: {}", .fields.join(" -> "))]
    Cycle {
        /// A closed path of field IDs, including the repeated starting ID.
        fields: Vec<String>,
    },
    /// The declared order violates an erasure dependency.
    #[error("field {before:?} must precede {after:?} ({constraint})")]
    Order {
        /// ID of the step that must run first.
        before: String,
        /// ID of the step that depends on it.
        after: String,
        /// The invariant that imposed the ordering.
        constraint: OrderConstraint,
    },
    /// An artifact could not be encoded as JSON.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// A directory or artifact could not be read.
    #[error("could not inspect {path:?}: {source}")]
    Io {
        /// Path that could not be inspected.
        path: PathBuf,
        /// Filesystem error.
        source: io::Error,
    },
}

pub(crate) fn invalid(location: impl Into<String>, reason: impl Into<String>) -> Error {
    Error::Invalid {
        location: location.into(),
        reason: reason.into(),
    }
}
