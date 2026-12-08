#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
//! Command-line entry point for the contract compiler and release verifier.

use std::{
    io::{self, Write as _},
    path::PathBuf,
};

use anyhow::{Result, ensure};
use clap::{Args, Parser, Subcommand, ValueEnum};
use oxicontract::{
    Config, Workspace, compile_i18n, compile_pii, generate_artifacts, verify_bundle,
};

#[derive(Parser)]
#[command(version, about = "Compile, check, and bundle application contracts")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Compile and write the workspace artifacts.
    Generate(Location),
    /// Report missing, stale, or unexpected generated files.
    Check(Location),
    /// Compare consumer files or directories with their generated projections.
    CheckProjection {
        #[command(flatten)]
        location: Location,
        /// Path of a generated file or directory, relative to the workspace root.
        #[arg(long, required = true)]
        artifact: Vec<PathBuf>,
        /// Corresponding consumer path. Repeat once per artifact.
        #[arg(long, required = true)]
        consumer: Vec<PathBuf>,
    },
    /// Build a deterministic contract release.
    Bundle {
        #[command(flatten)]
        location: Location,
        /// Override the release output directory.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Supply a 40-digit hexadecimal source commit.
        #[arg(long)]
        source_commit: Option<String>,
        /// Allow modified or untracked contract inputs.
        #[arg(long)]
        allow_dirty: bool,
    },
    /// Verify a release directory without extracting its archive.
    VerifyBundle {
        #[arg(long)]
        directory: PathBuf,
        /// Require this source commit in the release metadata.
        #[arg(long)]
        source_commit: Option<String>,
    },
    /// Print a contract JSON Schema.
    Schema {
        #[arg(long, value_enum, default_value = "config")]
        kind: SchemaKind,
    },
    /// Validate or compile a standalone message catalog.
    I18n {
        #[command(subcommand)]
        action: Standalone,
        /// Allow message keys that resemble secrets.
        #[arg(long, global = true)]
        allow_secret_like_keys: bool,
    },
    /// Validate or compile a standalone personal-data contract.
    Pii {
        #[command(subcommand)]
        action: Standalone,
        /// Include JSON Schemas in the generated output.
        #[arg(long, global = true)]
        emit_schemas: bool,
    },
}

#[derive(Args)]
struct Location {
    /// Directory containing the workspace contracts.
    #[arg(long, default_value = ".")]
    root: PathBuf,
    /// Workspace manifest path, relative to the root.
    #[arg(long, default_value = "oxicontract.toml")]
    config: PathBuf,
}

impl Location {
    fn load(&self) -> Result<Workspace, oxicontract::Error> {
        Workspace::load(&self.root, &self.config)
    }
}

#[derive(Subcommand)]
enum Standalone {
    /// Validate a TOML input.
    Validate { source: PathBuf },
    /// Write artifacts from a TOML input.
    Compile {
        source: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
}

impl Standalone {
    fn run(
        self,
        compile: impl FnOnce(PathBuf) -> Result<oxii18n::ArtifactSet, oxicontract::Error>,
    ) -> Result<()> {
        match self {
            Self::Validate { source } => {
                compile(source)?;
            }
            Self::Compile { source, out } => generate_artifacts(&compile(source)?, out)?,
        }
        Ok(())
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum SchemaKind {
    Config,
    I18n,
    Pii,
    ErasurePlan,
    ExportManifest,
    RedactionRules,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Generate(location) => location.load()?.generate()?,
        Command::Check(location) => location.load()?.check()?,
        Command::CheckProjection {
            location,
            artifact,
            consumer,
        } => {
            ensure!(
                artifact.len() == consumer.len(),
                "provide one --consumer for each --artifact"
            );
            let workspace = location.load()?;
            for (artifact, consumer) in artifact.iter().zip(&consumer) {
                workspace.check_projection(artifact, consumer)?;
            }
        }
        Command::Bundle {
            location,
            out,
            source_commit,
            allow_dirty,
        } => {
            location
                .load()?
                .bundle(out.as_deref(), source_commit.as_deref(), allow_dirty)?;
        }
        Command::VerifyBundle {
            directory,
            source_commit,
        } => {
            verify_bundle(directory, source_commit.as_deref())?;
        }
        Command::Schema { kind } => {
            let schema = match kind {
                SchemaKind::Config => Config::json_schema(),
                SchemaKind::I18n => oxii18n::MessageCatalog::json_schema(),
                SchemaKind::Pii => oxipii::PersonalDataContract::json_schema(),
                SchemaKind::ErasurePlan => oxipii::ErasurePlanArtifact::json_schema(),
                SchemaKind::ExportManifest => oxipii::ExportManifestArtifact::json_schema(),
                SchemaKind::RedactionRules => oxipii::RedactionRulesArtifact::json_schema(),
            };
            let mut output = io::stdout().lock();
            serde_json::to_writer_pretty(&mut output, &schema)?;
            writeln!(output)?;
        }
        Command::I18n {
            action,
            allow_secret_like_keys,
        } => {
            action.run(|source| compile_i18n(source, !allow_secret_like_keys))?;
        }
        Command::Pii {
            action,
            emit_schemas,
        } => action.run(|source| compile_pii(source, emit_schemas))?,
    }
    Ok(())
}
