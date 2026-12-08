use std::{collections::BTreeSet, fs, path::Path};

use serde_json::Value;

use crate::{Error, Workspace, files};

impl Workspace {
    /// Checks a consumer file or directory against a compiled artifact path.
    ///
    /// JSON and ARB are compared as values. A TOML consumer may contain additional
    /// table keys. Other files must match byte for byte. Directories must contain
    /// exactly the projected files.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown artifact, unreadable paths, or a difference.
    pub fn check_projection(
        &self,
        artifact: impl AsRef<Path>,
        consumer: impl AsRef<Path>,
    ) -> Result<(), Error> {
        let artifact = files::posix(artifact.as_ref())?;
        let consumer = consumer.as_ref();
        let consumer = if consumer.is_absolute() {
            consumer.to_owned()
        } else {
            self.root.join(consumer)
        };
        if let Some(expected) = self.artifacts.get(&artifact) {
            return compare(Path::new(&artifact), expected, &consumer);
        }
        let prefix = format!("{artifact}/");
        let mut expected_paths = BTreeSet::new();
        for (name, bytes) in self.artifacts.range(prefix.clone()..) {
            let Some(relative) = name.strip_prefix(&prefix) else {
                break;
            };
            let relative = Path::new(relative);
            files::check_ancestors(&consumer, relative)?;
            compare(Path::new(name), bytes, &consumer.join(relative))?;
            expected_paths.insert(relative.to_owned());
        }
        if expected_paths.is_empty() {
            return Err(Error::Projection(format!(
                "unknown generated artifact {artifact:?}"
            )));
        }
        if !fs::symlink_metadata(&consumer)
            .map_err(|error| files::io_error(&consumer, error))?
            .is_dir()
        {
            return Err(Error::Projection(format!(
                "expected a consumer directory: {}",
                consumer.display()
            )));
        }
        check_extra_files(&consumer, &expected_paths)
    }
}

fn check_extra_files(root: &Path, expected: &BTreeSet<std::path::PathBuf>) -> Result<(), Error> {
    let mut directories = vec![root.to_owned()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(&directory).map_err(|error| files::io_error(&directory, error))? {
            let entry = entry.map_err(|error| files::io_error(&directory, error))?;
            let path = entry.path();
            let kind = entry
                .file_type()
                .map_err(|error| files::io_error(&path, error))?;
            if kind.is_dir() {
                directories.push(path);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .map_err(|error| files::io_error(&path, std::io::Error::other(error)))?;
                if !kind.is_file() || !expected.contains(relative) {
                    return Err(Error::Projection(format!(
                        "unexpected consumer file: {}",
                        path.display()
                    )));
                }
            }
        }
    }
    Ok(())
}

fn compare(artifact: &Path, expected: &[u8], consumer: &Path) -> Result<(), Error> {
    let actual = files::read(consumer)?;
    let expected_ext = artifact
        .extension()
        .and_then(|extension| extension.to_str());
    let actual_ext = consumer
        .extension()
        .and_then(|extension| extension.to_str());
    let result = match (expected_ext, actual_ext) {
        (Some("toml" | "json" | "arb"), Some("toml")) => {
            let expected = match expected_ext {
                Some("toml") => parse_toml(artifact, expected.to_vec())?,
                _ => parse_json(artifact, expected)?,
            };
            let actual = parse_toml(consumer, actual)?;
            let mut keys = Vec::new();
            if subset(&expected, &actual, &mut keys) {
                return Ok(());
            }
            if keys.is_empty() {
                "TOML values differ".into()
            } else {
                format!("TOML value differs at {}", keys.join("."))
            }
        }
        (Some("json" | "arb"), _) | (_, Some("json" | "arb")) => {
            if parse_json(artifact, expected)? == parse_json(consumer, &actual)? {
                return Ok(());
            }
            "JSON values differ".into()
        }
        _ if expected == actual => return Ok(()),
        _ => "file bytes differ".into(),
    };
    Err(Error::Projection(format!(
        "{} does not match {}: {result}",
        consumer.display(),
        artifact.display()
    )))
}

fn parse_toml(path: &Path, bytes: Vec<u8>) -> Result<Value, Error> {
    files::toml(path, &files::text(path, bytes)?)
}

fn parse_json(path: &Path, bytes: &[u8]) -> Result<Value, Error> {
    serde_json::from_slice(bytes)
        .map_err(|error| Error::Projection(format!("{}: {error}", path.display())))
}

fn subset<'a>(expected: &'a Value, actual: &Value, keys: &mut Vec<&'a str>) -> bool {
    if let Value::Object(table) = expected {
        if !actual.is_object() {
            return false;
        }
        return table.iter().all(|(name, value)| {
            keys.push(name);
            if actual
                .get(name)
                .is_some_and(|actual| subset(value, actual, keys))
            {
                keys.pop();
                true
            } else {
                false
            }
        });
    }
    expected == actual
}
