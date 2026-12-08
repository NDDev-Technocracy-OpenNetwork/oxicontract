use std::collections::BTreeMap;

use schemars::{JsonSchema, Schema};
use serde::{Deserialize, Serialize};

use crate::{Error, ValidatedContract};

/// Versioned personal-data declarations. Field order is the intended erasure order.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PersonalDataContract {
    /// Contract format version. Use 1.
    pub schema_version: u32,
    /// Jurisdiction label.
    pub jurisdiction: String,
    /// Legal framework label.
    pub legal_framework: String,
    /// Default residency label.
    pub residency: String,
    /// Optional policy limits.
    #[serde(default)]
    pub policy: Policy,
    /// Named and system-wide retention windows.
    #[serde(default)]
    pub retention: Retention,
    /// Stores referenced by fields.
    pub stores: Vec<Store>,
    /// Subject kinds keyed by name.
    #[serde(default)]
    pub subject_kinds: BTreeMap<String, SubjectKind>,
    /// Repoint targets keyed by name.
    #[serde(default)]
    pub repoint_targets: BTreeMap<String, RepointTarget>,
    /// Extensions to the built-in erasure actions.
    #[serde(default)]
    pub erasure_actions: BTreeMap<String, ActionDefinition>,
    /// Relations that constrain erasure and telemetry.
    #[serde(default)]
    pub relations: Relations,
    /// Rules shared by the verifier and the runtime redactor.
    pub telemetry_boundary: TelemetryBoundary,
    /// Fields in explicit erasure order.
    pub fields: Vec<PrivacyField>,
}

impl PersonalDataContract {
    /// Parses a TOML document into a declaration.
    ///
    /// # Errors
    ///
    /// Returns [Error::Toml] when TOML is invalid or a declaration has an unknown key.
    pub fn from_toml(source: &str) -> Result<Self, Error> {
        Ok(toml_edit::de::from_str(source)?)
    }

    /// Checks the declaration and its explicit erasure order.
    ///
    /// # Errors
    ///
    /// Returns the first semantic, regex, or ordering error.
    pub fn validate(&self) -> Result<ValidatedContract<'_>, Error> {
        crate::validate::validate(self)
    }

    /// Exports the JSON Schema for the versioned declaration.
    #[must_use]
    pub fn json_schema() -> Schema {
        schemars::schema_for!(Self)
    }
}

/// Policy limits that an application can enforce.
#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// Optional age threshold for data subject policies.
    pub minors_age_threshold: Option<u8>,
    /// Whether telemetry is prohibited for subjects below the threshold.
    #[serde(default)]
    pub prohibit_minors_telemetry: bool,
    /// Whether telemetry must exclude personal data.
    #[serde(default)]
    pub prohibit_personal_telemetry: bool,
}

/// Optional retention windows in days.
#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Retention {
    /// Time allowed to restore a soft-deleted record.
    pub soft_delete_restore_window_days: Option<u32>,
    /// Minimum retention of the erasure journal.
    pub erasure_journal_min_days: Option<u32>,
    /// Application-defined windows keyed by name.
    #[serde(default)]
    pub windows: BTreeMap<String, u32>,
}

/// A declared data store.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Store {
    /// Store identifier used by fields.
    pub id: String,
    /// Kind of storage.
    pub kind: StoreKind,
    /// If present, the required schema prefixes for this store's tables.
    pub allowed_schemas: Option<Vec<String>>,
    /// Suffix identifying the source columns of objects in this store.
    pub object_key_column_suffix: Option<String>,
}

/// The kind of store a field belongs to.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StoreKind {
    /// A relational store.
    Relational,
    /// A store addressed by object keys.
    ObjectStore,
    /// A document store.
    Document,
    /// A key-value store.
    Kv,
    /// An application-defined store kind.
    Custom,
}

/// A kind of data subject, with its available predicate bindings.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SubjectKind {
    /// Placeholder identifier used when a reference is replaced.
    pub placeholder: String,
    /// Parameter that identifies the subject.
    pub own_identifier_param: String,
    /// Parameters that selectors for this subject can bind.
    pub parameters: Vec<SubjectParameter>,
}

/// A named subject binding.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SubjectParameter {
    /// Name used after the dollar sign in a selector.
    pub name: String,
    /// Meaning of the value supplied by the executor.
    pub description: String,
}

/// An application-defined replacement target.
#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RepointTarget {
    /// Replacement identifier. Defaults to the matching subject kind's placeholder.
    pub placeholder: Option<String>,
    /// Parameter being replaced. Defaults to the matching subject kind's own identifier.
    pub replaced_parameter: Option<String>,
}

/// Structural effects of an application-defined action.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ActionDefinition {
    /// Whether the action removes rows.
    pub removes_rows: bool,
    /// Whether the action is restricted to object storage.
    pub object_store_only: bool,
}

/// Relationships between fields and tables.
#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Relations {
    /// Physical child-to-parent dependencies.
    pub foreign_keys: Vec<Relation>,
    /// Application-level child-to-parent dependencies.
    pub logical_references: Vec<Relation>,
    /// Column pairs that must stay distinct.
    pub distinct_column_pairs: Vec<DistinctColumnPair>,
    /// Subject links that must stay outside telemetry.
    pub pseudonym_references: Vec<PseudonymReference>,
    /// Table names for which mixed row-removing and row-keeping actions are intentional.
    pub allow_mixed_row_actions: Vec<String>,
}

/// Child and parent table names for a dependency.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Relation {
    /// Table that references the parent.
    pub child: String,
    /// Referenced table.
    pub parent: String,
}

/// A pair of table columns subject to a distinctness constraint.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DistinctColumnPair {
    /// Table holding the pair.
    pub table: String,
    /// First column of the pair.
    pub first_column: String,
    /// Second column of the pair.
    pub second_column: String,
}

/// A column associating a decoupled pseudonym with the subject.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PseudonymReference {
    /// Table that contains the reference.
    pub table: String,
    /// Column linking back to the subject.
    pub link_column: String,
}

/// Telemetry key and value rules.
#[derive(Clone, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct TelemetryBoundary {
    /// Normalized names or underscore-delimited key tokens to redact.
    pub forbidden_key_tokens: Vec<String>,
    /// Exact subject keys to redact after normalization.
    pub forbidden_subject_keys: Vec<String>,
    /// Exact normalized keys exempt from token matching. Subject keys still take precedence.
    pub allowed_key_overrides: Vec<String>,
    /// Regex replacements applied in declaration order.
    pub value_families: Vec<ValueFamily>,
    /// Personal identifier detection settings.
    pub identifier_heuristic: IdentifierHeuristic,
}

/// Configurable detection of common identifiers in text.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct IdentifierHeuristic {
    /// Detect ordinary email addresses.
    pub email: bool,
    /// Detect E.164 telephone numbers with a leading plus sign.
    pub e164_phone: bool,
}

impl Default for IdentifierHeuristic {
    fn default() -> Self {
        Self {
            email: true,
            e164_phone: true,
        }
    }
}

/// An ordered regex-based text replacement.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ValueFamily {
    /// Unique family name.
    pub id: String,
    /// Rust regex applied to input text.
    pub pattern: String,
    /// Literal replacement inserted for each match.
    pub replacement: String,
}

/// How a field may appear in telemetry.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TelemetryAction {
    /// Emit only according to application policy.
    Allow,
    /// Replace personal data.
    Redact,
    /// Exclude the field entirely.
    Prohibit,
    /// Emit only the decoupled pseudonym.
    Pseudonymize,
}

/// Storage, erasure, export, and telemetry rules for one group of columns.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PrivacyField {
    /// Unique field ID.
    pub id: String,
    /// Store ID.
    pub store: String,
    /// Table name, optionally prefixed by its schema.
    pub table: String,
    /// Columns touched by the declared action.
    pub columns: Vec<String>,
    /// Subject kind to parameterized predicate.
    #[serde(default, rename = "match")]
    pub matches: BTreeMap<String, String>,
    /// Column to declared repoint target.
    #[serde(default)]
    pub repoint: BTreeMap<String, String>,
    /// Named application handler for collisions during repointing.
    pub on_repoint_collision: Option<String>,
    /// Application-defined sensitivity or data classification.
    pub pii_class: String,
    /// Application-defined legal basis for processing.
    pub legal_basis: String,
    /// Residency of this field.
    pub residency: String,
    /// Retention window, or zero for an immediate subject action.
    pub retention_days: u32,
    /// Built-in or declared erasure action name.
    pub erasure_action: String,
    /// Named application export policy.
    pub export_policy: String,
    /// Field's telemetry policy.
    pub telemetry_action: TelemetryAction,
    /// Decoupled output column when multiple columns could be the pseudonym.
    pub pseudonym_column: Option<String>,
}
