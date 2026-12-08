use std::path::Path;

use schemars::{JsonSchema, Schema};
use serde::Deserialize;

use crate::Error;

/// Workspace manifest for schema version 1.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[schemars(range(min = 1, max = 1))]
    pub(crate) schema_version: u32,
    pub(crate) i18n: Option<I18n>,
    pub(crate) pii: Option<Pii>,
    #[serde(default)]
    pub(crate) custom_artifacts: Vec<Custom>,
    #[serde(default)]
    pub(crate) bundle: Bundle,
}

impl Config {
    /// Parses a version 1 manifest and rejects unknown fields.
    ///
    /// # Errors
    ///
    /// Returns an error for malformed TOML, unknown keys, or another schema version.
    pub fn from_toml(source: &str) -> Result<Self, Error> {
        Self::parse(Path::new("oxicontract.toml"), source)
    }

    /// Returns the JSON Schema for the workspace manifest.
    #[must_use]
    pub fn json_schema() -> Schema {
        schemars::schema_for!(Self)
    }

    pub(crate) fn parse(path: &Path, source: &str) -> Result<Self, Error> {
        let config: Self = crate::files::toml(path, source)?;
        if config.schema_version != 1 {
            return Err(Error::Config(format!(
                "{}: unsupported schema_version {}; expected 1",
                path.display(),
                config.schema_version
            )));
        }
        Ok(config)
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct I18n {
    pub(crate) catalog: String,
    pub(crate) output_dir: String,
    #[serde(default = "lint_default")]
    pub(crate) lint_secret_like_keys: bool,
}

fn lint_default() -> bool {
    oxii18n::ValidatorOptions::default().lint_secret_like_keys
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pii {
    pub(crate) contract: String,
    pub(crate) output_dir: String,
    #[serde(default)]
    pub(crate) emit_schemas: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Custom {
    pub(crate) id: String,
    pub(crate) source: String,
    pub(crate) output: Option<String>,
    pub(crate) schema: Option<String>,
    #[serde(default)]
    pub(crate) format: Format,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Format {
    #[default]
    Json,
    CanonicalJson,
    Passthrough,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Bundle {
    pub(crate) output_dir: String,
    pub(crate) include_sources: Vec<String>,
}

impl Default for Bundle {
    fn default() -> Self {
        Self {
            output_dir: "dist/release".into(),
            include_sources: Vec::new(),
        }
    }
}
