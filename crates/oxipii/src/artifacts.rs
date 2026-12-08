use std::collections::BTreeMap;

use schemars::{JsonSchema, Schema};
use serde::{Deserialize, Serialize};

use crate::{
    Error, IdentifierHeuristic, PersonalDataContract, Policy, Retention, Store, TelemetryAction,
    ValidatedContract, ValueFamily, validate::Field,
};

/// A predicate and the subject values an executor must bind.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SubjectMatch {
    /// The authored predicate. Bind values as query parameters.
    pub predicate: String,
    /// Unique parameter names used by this predicate, sorted by name.
    pub parameters: Vec<String>,
}

/// A subject parameter replacement resolved for one column.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedRepoint {
    /// Placeholder to bind as a data value.
    pub placeholder: String,
    /// Subject parameter the placeholder replaces.
    pub replaced_parameter: String,
}

/// One operation in a subject erasure or a retention purge.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ErasureStep {
    /// Original field ID.
    pub field_id: String,
    /// Zero-based position in the authored erasure order.
    pub position: usize,
    /// Storage identifier.
    pub store: String,
    /// Table or object key source.
    pub table: String,
    /// Columns affected by the operation.
    pub columns: Vec<String>,
    /// Name of the action the executor implements.
    pub action: String,
    /// Declared retention period, in days.
    pub retention_days: u32,
    /// Selector for a subject erasure. Retention-only steps have no subject selector.
    pub selector: Option<SubjectMatch>,
    /// Resolved replacement rules keyed by column.
    pub repoint: BTreeMap<String, ResolvedRepoint>,
    /// Executor handler to use on a repoint collision.
    pub on_repoint_collision: Option<String>,
}

/// The ordered erasure operations for each subject kind and for retention purges.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ErasurePlanArtifact {
    /// Artifact format version.
    pub schema_version: u32,
    /// Named stores used by this plan.
    pub stores: Vec<Store>,
    /// Declared retention windows.
    pub retention: Retention,
    /// Erasure steps keyed by subject kind, in authored order.
    pub subjects: BTreeMap<String, Vec<ErasureStep>>,
    /// Steps without a subject selector, in authored order.
    pub retention_purges: Vec<ErasureStep>,
}

/// One field's subject access export declaration.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExportRule {
    /// Original field ID.
    pub field_id: String,
    /// Storage identifier.
    pub store: String,
    /// Table or object key source.
    pub table: String,
    /// Columns governed by this rule.
    pub columns: Vec<String>,
    /// Executor export policy.
    pub export_policy: String,
    /// Declared sensitivity or data classification.
    pub pii_class: String,
    /// Declared legal basis.
    pub legal_basis: String,
    /// Declared data residency.
    pub residency: String,
    /// Declared retention period, in days.
    pub retention_days: u32,
    /// Subject predicates keyed by subject kind. An empty map supplies no export selector.
    pub subjects: BTreeMap<String, SubjectMatch>,
}

/// The field export rules of a personal-data contract.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExportManifestArtifact {
    /// Artifact format version.
    pub schema_version: u32,
    /// Declared jurisdiction.
    pub jurisdiction: String,
    /// Declared legal framework.
    pub legal_framework: String,
    /// Default declared residency.
    pub residency: String,
    /// Named stores used by export rules.
    pub stores: Vec<Store>,
    /// Export rules in declaration order.
    pub fields: Vec<ExportRule>,
}

/// A field-level rule for the application emitting telemetry.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FieldTelemetryRule {
    /// Original field ID.
    pub field_id: String,
    /// Storage identifier.
    pub store: String,
    /// Table holding the field.
    pub table: String,
    /// Columns governed by this rule.
    pub columns: Vec<String>,
    /// Action the application must take for the field.
    pub action: TelemetryAction,
    /// Decoupled column allowed when the action is pseudonymize.
    pub pseudonym_column: Option<String>,
}

/// Normalized runtime redaction configuration and application telemetry rules.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RedactionRulesArtifact {
    /// Artifact format version.
    pub schema_version: u32,
    /// Unique normalized forbidden tokens in lexical order.
    pub forbidden_key_tokens: Vec<String>,
    /// Unique normalized exact subject keys in lexical order.
    pub forbidden_subject_keys: Vec<String>,
    /// Unique normalized token exceptions in lexical order.
    pub allowed_key_overrides: Vec<String>,
    /// Literal replacements in declaration order.
    pub value_families: Vec<ValueFamily>,
    /// Settings for personal identifier detection.
    pub identifier_heuristic: IdentifierHeuristic,
    /// Policy limits for applications emitting telemetry.
    pub policy: Policy,
    /// Application rules in declaration order.
    pub fields: Vec<FieldTelemetryRule>,
}

impl ErasurePlanArtifact {
    /// Returns the JSON Schema for an erasure plan.
    #[must_use]
    pub fn json_schema() -> Schema {
        schemars::schema_for!(Self)
    }
}

impl ExportManifestArtifact {
    /// Returns the JSON Schema for an export manifest.
    #[must_use]
    pub fn json_schema() -> Schema {
        schemars::schema_for!(Self)
    }
}

impl RedactionRulesArtifact {
    /// Returns the JSON Schema for redaction rules.
    #[must_use]
    pub fn json_schema() -> Schema {
        schemars::schema_for!(Self)
    }
}

impl PersonalDataContract {
    /// Validates the declaration and compiles the three JSON artifacts.
    ///
    /// # Errors
    ///
    /// Returns a validation or serialization error.
    pub fn compile(&self) -> Result<CompiledArtifacts, Error> {
        self.validate()?.compile()
    }

    /// Validates the declaration and generates an erasure plan.
    ///
    /// # Errors
    ///
    /// Returns the first validation error.
    pub fn to_erasure_plan(&self) -> Result<ErasurePlanArtifact, Error> {
        Ok(self.validate()?.to_erasure_plan())
    }

    /// Validates the declaration and generates an export manifest.
    ///
    /// # Errors
    ///
    /// Returns the first validation error.
    pub fn to_export_manifest(&self) -> Result<ExportManifestArtifact, Error> {
        Ok(self.validate()?.to_export_manifest())
    }

    /// Validates the declaration and generates redaction rules.
    ///
    /// # Errors
    ///
    /// Returns the first validation error.
    pub fn to_redaction_rules(&self) -> Result<RedactionRulesArtifact, Error> {
        Ok(self.validate()?.to_redaction_rules())
    }
}

impl ValidatedContract<'_> {
    /// Projects the contract onto independent subject groups and retention purges.
    #[must_use]
    pub fn to_erasure_plan(&self) -> ErasurePlanArtifact {
        let mut subjects: BTreeMap<_, Vec<_>> = self
            .source
            .subject_kinds
            .keys()
            .map(|name| (name.clone(), Vec::new()))
            .collect();
        let mut retention_purges = Vec::new();
        for (position, field) in self.fields.iter().enumerate() {
            let entry = |name: Option<&str>| ErasureStep {
                field_id: field.source.id.clone(),
                position,
                store: field.source.store.clone(),
                table: field.source.table.clone(),
                columns: field.source.columns.clone(),
                action: field.source.erasure_action.clone(),
                retention_days: field.source.retention_days,
                selector: name.map(|name| field.selector(name)),
                repoint: name
                    .map(|name| field.repoints[name].clone())
                    .unwrap_or_default(),
                on_repoint_collision: field.source.on_repoint_collision.clone(),
            };
            if field.predicates.is_empty() {
                retention_purges.push(entry(None));
            }
            for &name in field.predicates.keys() {
                subjects
                    .get_mut(name)
                    .expect("subject kind was validated")
                    .push(entry(Some(name)));
            }
        }
        ErasurePlanArtifact {
            schema_version: self.source.schema_version,
            stores: self.source.stores.clone(),
            retention: self.source.retention.clone(),
            subjects,
            retention_purges,
        }
    }

    /// Projects the subject access export manifest in declaration order.
    #[must_use]
    pub fn to_export_manifest(&self) -> ExportManifestArtifact {
        ExportManifestArtifact {
            schema_version: self.source.schema_version,
            jurisdiction: self.source.jurisdiction.clone(),
            legal_framework: self.source.legal_framework.clone(),
            residency: self.source.residency.clone(),
            stores: self.source.stores.clone(),
            fields: self
                .fields
                .iter()
                .map(|field| ExportRule {
                    field_id: field.source.id.clone(),
                    store: field.source.store.clone(),
                    table: field.source.table.clone(),
                    columns: field.source.columns.clone(),
                    export_policy: field.source.export_policy.clone(),
                    pii_class: field.source.pii_class.clone(),
                    legal_basis: field.source.legal_basis.clone(),
                    residency: field.source.residency.clone(),
                    retention_days: field.source.retention_days,
                    subjects: field
                        .predicates
                        .keys()
                        .map(|&name| (name.to_owned(), field.selector(name)))
                        .collect(),
                })
                .collect(),
        }
    }

    /// Generates normalized runtime redaction rules and application telemetry rules.
    #[must_use]
    pub fn to_redaction_rules(&self) -> RedactionRulesArtifact {
        RedactionRulesArtifact {
            schema_version: self.source.schema_version,
            forbidden_key_tokens: self.keys.tokens.iter().cloned().collect(),
            forbidden_subject_keys: self.keys.subject_keys.iter().cloned().collect(),
            allowed_key_overrides: self.keys.overrides.iter().cloned().collect(),
            value_families: self.source.telemetry_boundary.value_families.clone(),
            identifier_heuristic: self.source.telemetry_boundary.identifier_heuristic,
            policy: self.source.policy.clone(),
            fields: self
                .fields
                .iter()
                .map(|field| FieldTelemetryRule {
                    field_id: field.source.id.clone(),
                    store: field.source.store.clone(),
                    table: field.source.table.clone(),
                    columns: field.source.columns.clone(),
                    action: field.source.telemetry_action,
                    pseudonym_column: field.pseudonym.map(str::to_owned),
                })
                .collect(),
        }
    }

    /// Generates the three JSON artifacts.
    ///
    /// # Errors
    ///
    /// Returns [Error::Json] if an artifact cannot be serialized.
    pub fn compile(&self) -> Result<CompiledArtifacts, Error> {
        Ok(CompiledArtifacts {
            files: BTreeMap::from([
                ("erasure-plan.json".into(), json(&self.to_erasure_plan())?),
                (
                    "export-manifest.json".into(),
                    json(&self.to_export_manifest())?,
                ),
                (
                    "redaction-rules.json".into(),
                    json(&self.to_redaction_rules())?,
                ),
            ]),
        })
    }
}

impl Field<'_> {
    fn selector(&self, subject: &str) -> SubjectMatch {
        SubjectMatch {
            predicate: self.source.matches[subject].clone(),
            parameters: self.predicates[subject]
                .parameters
                .iter()
                .map(|&name| name.to_owned())
                .collect(),
        }
    }
}

fn json(value: &impl Serialize) -> Result<Vec<u8>, Error> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Deterministic artifact bytes keyed by paths relative to an output directory.
pub type ArtifactSet = BTreeMap<PathBuf, Vec<u8>>;

/// Deterministic JSON artifacts keyed by relative path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompiledArtifacts {
    files: ArtifactSet,
}

impl CompiledArtifacts {
    /// Returns all output paths and their expected bytes.
    #[must_use]
    pub fn files(&self) -> &ArtifactSet {
        &self.files
    }

    /// Adds the four contract and artifact JSON Schemas to this file set.
    ///
    /// # Errors
    ///
    /// Returns [Error::Json] if a schema cannot be serialized.
    pub fn with_schemas(mut self) -> Result<Self, Error> {
        self.files.extend([
            (
                "personal-data.schema.json".into(),
                json(&PersonalDataContract::json_schema())?,
            ),
            (
                "erasure-plan.schema.json".into(),
                json(&ErasurePlanArtifact::json_schema())?,
            ),
            (
                "export-manifest.schema.json".into(),
                json(&ExportManifestArtifact::json_schema())?,
            ),
            (
                "redaction-rules.schema.json".into(),
                json(&RedactionRulesArtifact::json_schema())?,
            ),
        ]);
        Ok(self)
    }

    /// Compares a dedicated output directory with the generated artifacts.
    ///
    /// # Errors
    ///
    /// Returns [Error::Io] if an existing directory or artifact cannot be read.
    pub fn check_directory(&self, root: impl AsRef<Path>) -> Result<DriftReport, Error> {
        check_directory(&self.files, root)
    }
}

/// Differences from a generated artifact set. Each list is sorted by relative path.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DriftReport {
    /// Expected files with no matching regular file.
    pub missing: Vec<PathBuf>,
    /// Expected files whose bytes differ.
    pub stale: Vec<PathBuf>,
    /// Files and symlinks outside the expected set.
    pub unexpected: Vec<PathBuf>,
}

impl DriftReport {
    /// Returns true when the directory matches the artifact set.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.missing.is_empty() && self.stale.is_empty() && self.unexpected.is_empty()
    }
}

/// Compares expected file bytes with a dedicated artifact directory without following symlinks.
///
/// An absent directory reports all expected paths as missing. Empty subdirectories are ignored.
///
/// # Errors
///
/// Returns [Error::Io] if an existing directory or artifact cannot be read.
pub fn check_directory(
    expected: &ArtifactSet,
    root: impl AsRef<Path>,
) -> Result<DriftReport, Error> {
    let root = root.as_ref();
    let mut report = DriftReport::default();
    match fs::symlink_metadata(root) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return Err(path_error(root, io::ErrorKind::NotADirectory.into())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            report.missing.extend(expected.keys().cloned());
            return Ok(report);
        }
        Err(error) => return Err(path_error(root, error)),
    }

    let mut pending = vec![PathBuf::new()];
    let mut remaining: BTreeMap<_, _> = expected.iter().collect();
    while let Some(parent) = pending.pop() {
        let directory = root.join(&parent);
        let entries = fs::read_dir(&directory).map_err(|error| path_error(&directory, error))?;
        for entry in entries {
            let entry = entry.map_err(|error| path_error(&directory, error))?;
            let relative = parent.join(entry.file_name());
            let path = entry.path();
            let kind = entry
                .file_type()
                .map_err(|error| path_error(&path, error))?;
            if kind.is_dir() {
                pending.push(relative);
            } else if kind.is_file()
                && let Some(bytes) = remaining.remove(&relative)
            {
                let actual = fs::read(&path).map_err(|error| path_error(&path, error))?;
                if &actual != bytes {
                    report.stale.push(relative);
                }
            } else {
                report.unexpected.push(relative);
            }
        }
    }
    report.missing.extend(remaining.into_keys().cloned());
    report.stale.sort();
    report.unexpected.sort();
    Ok(report)
}

fn path_error(path: &Path, source: io::Error) -> Error {
    Error::Io {
        path: path.to_owned(),
        source,
    }
}
