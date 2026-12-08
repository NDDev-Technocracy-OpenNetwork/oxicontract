use std::{io, path::PathBuf};

use crate::PlaceholderKind;

/// An error reading, validating, compiling, or comparing catalog artifacts.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// TOML could not be read as a catalog.
    #[error(transparent)]
    Toml(#[from] toml_edit::de::Error),
    /// The catalog uses an unsupported schema version.
    #[error("unsupported catalog schema version {0}; expected 1")]
    SchemaVersion(u32),
    /// No locales were declared.
    #[error("the catalog must declare at least one locale")]
    EmptyLocales,
    /// A locale tag is not well-formed BCP 47.
    #[error("invalid language tag {0:?}")]
    InvalidLocale(String),
    /// The same locale was declared more than once, regardless of case.
    #[error("duplicate locale {0:?}")]
    DuplicateLocale(String),
    /// The default locale does not have a corresponding declaration.
    #[error("default locale {0:?} is not declared")]
    MissingDefaultLocale(String),
    /// Locale metadata names a locale that is not declared.
    #[error("locale metadata refers to undeclared locale {0:?}")]
    UndeclaredLocaleMeta(String),
    /// The same message key was declared more than once.
    #[error("duplicate message key {0:?}")]
    DuplicateKey(String),
    /// A key cannot be used as a portable message identifier.
    #[error("invalid message key {0:?}")]
    InvalidKey(String),
    /// A key matches the configured secret-scanner rule.
    #[error("message key {0:?} ends in a password-like segment")]
    SecretLikeKey(String),
    /// A message key cannot be used in generated Flutter APIs.
    #[error("message key {key:?} produces reserved Dart identifier {identifier:?}")]
    ReservedArbKey {
        /// Original catalog key.
        key: String,
        /// Generated Dart identifier.
        identifier: String,
    },
    /// Two keys produce the same ARB identifier.
    #[error("message keys {first:?} and {second:?} both produce ARB key {identifier:?}")]
    ArbCollision {
        /// First key in sorted order.
        first: String,
        /// Second key in sorted order.
        second: String,
        /// Shared identifier.
        identifier: String,
    },
    /// A surface cannot be represented as a portable directory name.
    #[error("invalid surface name {0:?}")]
    InvalidSurface(String),
    /// A configured surface selects no messages.
    #[error("surface {0:?} must select at least one message")]
    EmptySurface(String),
    /// A surface references an exact key or prefix that resolves to no messages.
    #[error("surface {surface:?} has no match for {selector:?}")]
    UnmatchedSelector {
        /// Name of the projection.
        surface: String,
        /// Exact key or prefix that resolved to nothing.
        selector: String,
    },
    /// A translation failed to validate.
    #[error("message {key:?} for locale {locale:?}: {source}")]
    Translation {
        /// Message identifier.
        key: String,
        /// Language tag of the translation.
        locale: String,
        /// Specific error in the translation.
        source: MessageError,
    },
    /// An artifact could not be encoded as JSON.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// An artifact directory could not be read.
    #[error("could not inspect {path:?}: {source}")]
    Io {
        /// Path that could not be inspected.
        path: PathBuf,
        /// Filesystem error.
        source: io::Error,
    },
}

/// The reason validation failed for a specific translation.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum MessageError {
    /// The message does not translate a declared locale.
    #[error("translation is missing")]
    Missing,
    /// The translation names an undeclared locale.
    #[error("locale is not declared")]
    Undeclared,
    /// The message has multiple translations for the same case-insensitive tag.
    #[error("translation is duplicated")]
    Duplicate,
    /// The translation contains no visible text or ICU expression.
    #[error("translation is empty or whitespace-only")]
    Empty,
    /// The ICU parser rejected the translation.
    #[error("invalid ICU MessageFormat: {0}")]
    Icu(#[from] formatjs_icu_messageformat::Error),
    /// The name is unsuitable as a public Dart parameter.
    #[error("placeholder {0:?} cannot be used as a Dart parameter")]
    InvalidPlaceholder(String),
    /// The same placeholder has conflicting kinds within one message or across locales.
    #[error("placeholder {name:?} has kind {actual:?}; expected {expected:?}")]
    PlaceholderKind {
        /// Name of the conflicting placeholder.
        name: String,
        /// Kind established by an earlier occurrence or the default locale.
        expected: PlaceholderKind,
        /// Kind in the conflicting occurrence or locale.
        actual: PlaceholderKind,
    },
    /// The translation omits a placeholder required by the default locale.
    #[error("missing placeholder {0:?}")]
    MissingPlaceholder(String),
    /// The translation adds a placeholder absent from the default locale.
    #[error("unexpected placeholder {0:?}")]
    ExtraPlaceholder(String),
}
