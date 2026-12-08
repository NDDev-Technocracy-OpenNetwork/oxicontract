use std::collections::BTreeMap;

use schemars::{JsonSchema, Schema, schema_for};
use serde::{Deserialize, Serialize};

use crate::{CompiledArtifacts, Error, ValidatedCatalog, ValidatorOptions};

/// A versioned catalog shared by the Rust, TypeScript, and Flutter targets.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MessageCatalog {
    /// Catalog schema version. Version 1 is supported.
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    /// Default locale, which must appear in [Self::locales].
    pub default_locale: String,
    /// BCP 47 language tags with a complete set of translations.
    #[schemars(length(min = 1))]
    pub locales: Vec<String>,
    /// Optional text direction and display labels by language tag.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub locale_meta: BTreeMap<String, LocaleMeta>,
    /// Optional named projections of the catalog.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub surfaces: BTreeMap<String, Surface>,
    /// Messages keyed by their stable application identifiers.
    #[schemars(with = "Vec<MessageInput>")]
    pub messages: Vec<Message>,
}

impl MessageCatalog {
    /// Parses TOML and checks its structure. Call [Self::validate] to check its contents.
    ///
    /// # Errors
    ///
    /// Returns [Error::Toml] for malformed TOML or fields that do not match the schema.
    pub fn from_toml(source: &str) -> Result<Self, Error> {
        Ok(toml_edit::de::from_str(source)?)
    }

    /// Exports the input shape as JSON Schema. Cross-message constraints are checked by
    /// [Self::validate].
    #[must_use]
    pub fn json_schema() -> Schema {
        schema_for!(Self)
    }

    /// Checks the catalog and records the parameters inferred from each translation.
    ///
    /// # Errors
    ///
    /// Returns a typed error with the affected locale, key, or surface.
    pub fn validate(&self, options: ValidatorOptions) -> Result<ValidatedCatalog<'_>, Error> {
        crate::validate::validate(self, options)
    }

    /// Validates the catalog and compiles its artifacts.
    ///
    /// # Errors
    ///
    /// Returns an error if the catalog is invalid or an artifact cannot be serialized.
    pub fn compile(&self, options: ValidatorOptions) -> Result<CompiledArtifacts, Error> {
        self.validate(options)?.compile()
    }
}

/// Display hints for a declared locale.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LocaleMeta {
    /// Text direction, when explicitly declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// Display label, often written in the locale's own language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Direction in which text reads.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// Left to right.
    Ltr,
    /// Right to left.
    Rtl,
}

/// A union of exact keys and literal key prefixes.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    /// Keys included verbatim.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include_keys: Vec<String>,
    /// Prefixes included verbatim. For example, `menu.` matches `menu.save`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include_prefixes: Vec<String>,
}

impl Surface {
    pub(crate) fn includes(&self, key: &str) -> bool {
        self.include_keys.iter().any(|candidate| candidate == key)
            || self
                .include_prefixes
                .iter()
                .any(|prefix| key.starts_with(prefix))
    }
}

/// Translations and optional translator guidance for a message.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(from = "MessageInput")]
pub struct Message {
    /// Stable key shared across all platforms.
    pub key: String,
    /// Context for translators.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// ICU MessageFormat source by locale.
    pub translations: BTreeMap<String, String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
enum MessageInput {
    Nested(NestedMessage),
    Flat(FlatMessage),
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NestedMessage {
    key: String,
    #[serde(default)]
    description: Option<String>,
    translations: BTreeMap<String, String>,
}

#[derive(Deserialize, JsonSchema)]
struct FlatMessage {
    key: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(flatten)]
    translations: BTreeMap<String, String>,
}

impl From<MessageInput> for Message {
    fn from(input: MessageInput) -> Self {
        let (key, description, translations) = match input {
            MessageInput::Nested(message) => {
                (message.key, message.description, message.translations)
            }
            MessageInput::Flat(message) => (message.key, message.description, message.translations),
        };
        Self {
            key,
            description,
            translations,
        }
    }
}
