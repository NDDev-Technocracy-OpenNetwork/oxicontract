use std::{
    fs, io,
    io::Write as _,
    path::{Component, Path},
};

use serde::de::DeserializeOwned;

use crate::Error;

pub(crate) fn io_error(path: &Path, source: io::Error) -> Error {
    Error::Io {
        path: path.to_owned(),
        source,
    }
}

pub(crate) fn read(path: &Path) -> Result<Vec<u8>, Error> {
    regular_file(path)?;
    fs::read(path).map_err(|error| io_error(path, error))
}

pub(crate) fn read_text(path: &Path) -> Result<String, Error> {
    text(path, read(path)?)
}

pub(crate) fn text(path: &Path, bytes: Vec<u8>) -> Result<String, Error> {
    String::from_utf8(bytes).map_err(|error| io_error(path, io::Error::other(error)))
}

pub(crate) fn toml<T: DeserializeOwned>(path: &Path, source: &str) -> Result<T, Error> {
    toml_edit::de::from_str(source).map_err(|source| Error::Toml {
        path: path.to_owned(),
        source: Box::new(source),
    })
}

pub(crate) fn regular_file(path: &Path) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(()),
        Ok(_) => Err(io_error(path, io::Error::other("expected a regular file"))),
        Err(error) => Err(io_error(path, error)),
    }
}

pub(crate) fn posix(path: &Path) -> Result<String, Error> {
    let mut parts = Vec::new();
    for part in path.components() {
        let Component::Normal(part) = part else {
            return Err(invalid_path(path));
        };
        parts.push(part.to_str().ok_or_else(|| invalid_path(path))?);
    }
    let value = parts.join("/");
    if !valid_posix(&value) {
        return Err(invalid_path(path));
    }
    Ok(value)
}

pub(crate) fn valid_posix(value: &str) -> bool {
    value.split('/').all(|part| {
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || ((stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.len() == 4
                && stem.as_bytes()[3].is_ascii_digit());
        !part.is_empty()
            && !part.ends_with(['.', ' '])
            && !part.eq_ignore_ascii_case(".git")
            && !device
            && !part
                .chars()
                .any(|character| character.is_control() || "\\:*?\"<>|".contains(character))
    })
}

pub(crate) fn manifest_path(value: &str) -> Result<&str, Error> {
    if valid_posix(value) {
        return Ok(value);
    }
    Err(invalid_path(Path::new(value)))
}

fn invalid_path(path: &Path) -> Error {
    Error::Config(format!(
        "expected a portable relative path, got {:?}",
        path.display()
    ))
}

/// Checks every existing ancestor inside the workspace before accessing a declared path.
pub(crate) fn check_ancestors(root: &Path, relative: &Path) -> Result<(), Error> {
    let mut path = root.to_owned();
    for part in relative.parent().into_iter().flat_map(Path::components) {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => {
                return Err(io_error(
                    &path,
                    io::Error::other("expected a directory without symlinks"),
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => break,
            Err(error) => return Err(io_error(&path, error)),
        }
    }
    Ok(())
}

pub(crate) fn write(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|error| io_error(parent, error))?;
    let mut file =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| io_error(parent, error))?;
    file.write_all(bytes)
        .map_err(|error| io_error(path, error))?;
    file.persist(path)
        .map_err(|error| io_error(path, error.error))?;
    Ok(())
}

pub(crate) fn check_output(path: &Path) -> Result<(), Error> {
    match regular_file(path) {
        Err(Error::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
