use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use crate::{Error, ValidatedCatalog};

/// Deterministic artifact bytes keyed by paths relative to an output directory.
pub type ArtifactSet = BTreeMap<PathBuf, Vec<u8>>;

/// The generated Rust module, i18next resources and declarations, and Flutter ARB files.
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

    /// Compares a dedicated output directory with the generated artifacts.
    ///
    /// # Errors
    ///
    /// Returns [Error::Io] if an existing directory or artifact cannot be read.
    pub fn check_directory(&self, root: impl AsRef<Path>) -> Result<DriftReport, Error> {
        check_directory(&self.files, root)
    }
}

impl ValidatedCatalog<'_> {
    /// Generates the full catalog and each named projection.
    ///
    /// # Errors
    ///
    /// Returns [Error::Json] if an output cannot be serialized.
    pub fn compile(&self) -> Result<CompiledArtifacts, Error> {
        let mut files = self.emit_i18next_json()?;
        files.extend(self.emit_typescript_dts());
        files.extend(self.emit_flutter_arb()?);
        files.insert("messages.rs".into(), self.emit_rust_module().into_bytes());
        Ok(CompiledArtifacts { files })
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
