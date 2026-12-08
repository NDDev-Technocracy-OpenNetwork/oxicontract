#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![doc = include_str!("../README.md")]

mod artifacts;
mod contract;
mod error;
mod predicate;
mod redaction;
#[cfg(feature = "tracing")]
pub mod tracing;
mod validate;

pub use artifacts::{
    ArtifactSet, CompiledArtifacts, DriftReport, ErasurePlanArtifact, ErasureStep,
    ExportManifestArtifact, ExportRule, FieldTelemetryRule, RedactionRulesArtifact,
    ResolvedRepoint, SubjectMatch, check_directory,
};
pub use contract::{
    ActionDefinition, DistinctColumnPair, IdentifierHeuristic, PersonalDataContract, Policy,
    PrivacyField, PseudonymReference, Relation, Relations, RepointTarget, Retention, Store,
    StoreKind, SubjectKind, SubjectParameter, TelemetryAction, TelemetryBoundary, ValueFamily,
};
pub use error::{Error, OrderConstraint};
pub use redaction::{CompiledRedactor, REDACTED, normalize_key};
pub use validate::ValidatedContract;
