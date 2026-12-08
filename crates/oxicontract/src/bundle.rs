use std::{
    collections::BTreeMap,
    io::{self, Read as _},
    path::{Component, Path, PathBuf},
    process::{Command, Output},
};

use flate2::{Compression, GzBuilder, bufread::GzDecoder};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::{Error, Workspace, files};

const ARCHIVE: &str = "contracts.tar.gz";
const MANIFEST: &str = "release.json";
const CHECKSUMS: &str = "SHA256SUMS";
pub(crate) const RELEASE_FILES: [&str; 3] = [ARCHIVE, MANIFEST, CHECKSUMS];

/// The release metadata and the expected SHA-256 of each archive member.
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    /// Release metadata format version.
    pub schema_version: u32,
    /// The 40-digit hexadecimal source commit.
    pub source_commit: String,
    /// Schema versions for the manifest and declared built-in contracts.
    pub schema_versions: BTreeMap<String, u32>,
    /// Lowercase hexadecimal SHA-256 values keyed by sorted POSIX member paths.
    pub members: BTreeMap<String, String>,
}

impl Workspace {
    /// Builds a reproducible release from the compiled snapshot.
    ///
    /// An explicit commit supports exports outside a Git checkout. Inside a checkout,
    /// every bundled source must be tracked and clean unless dirty inputs are allowed.
    /// A relative output path is resolved from the workspace root.
    ///
    /// # Errors
    ///
    /// Returns an error for dirty inputs, invalid Git metadata, or an unwritable destination.
    pub fn bundle(
        &self,
        output: Option<&Path>,
        source_commit: Option<&str>,
        allow_dirty: bool,
    ) -> Result<Release, Error> {
        let destination = output.unwrap_or_else(|| Path::new(&self.bundle_dir));
        let directory = release_directory(self, destination)?;
        let source_commit = resolve_commit(self, source_commit, allow_dirty)?;
        let mut archive = tar::Builder::new(
            GzBuilder::new()
                .mtime(0)
                .operating_system(255)
                .write(Vec::new(), Compression::default()),
        );
        let mut members = BTreeMap::new();
        let sorted: BTreeMap<_, _> = self.sources.iter().chain(&self.artifacts).collect();
        for (name, bytes) in sorted {
            let header = member_header(name, bytes.len() as u64)
                .map_err(|error| invalid(format_args!("archive member {name:?}: {error}")))?;
            archive
                .append(&header, bytes.as_slice())
                .map_err(archive_error)?;
            members.insert(name.clone(), sha256(bytes));
        }
        let archive = archive
            .into_inner()
            .and_then(flate2::write::GzEncoder::finish)
            .map_err(archive_error)?;
        let release = Release {
            schema_version: 1,
            source_commit,
            schema_versions: self.schema_versions.clone(),
            members,
        };
        let mut manifest = serde_json::to_vec_pretty(&release)?;
        manifest.push(b'\n');
        let checksums = checksum_file(&archive, &manifest);
        for name in RELEASE_FILES {
            files::check_output(&directory.join(name))?;
        }
        for (name, contents) in [
            (ARCHIVE, archive),
            (MANIFEST, manifest),
            (CHECKSUMS, checksums.into_bytes()),
        ] {
            files::write(&directory.join(name), &contents)?;
        }
        Ok(release)
    }
}

/// Verifies a release directory against its checksum file and per-member digests.
///
/// If given, the expected commit must match the release metadata. Verification reads
/// the archive without extracting it.
///
/// # Errors
///
/// Returns an error for invalid metadata, unsafe archive paths, or integrity failures.
pub fn verify_bundle(
    directory: impl AsRef<Path>,
    source_commit: Option<&str>,
) -> Result<Release, Error> {
    let directory = directory.as_ref();
    let archive = files::read(&directory.join(ARCHIVE))?;
    let manifest = files::read(&directory.join(MANIFEST))?;
    if files::read(&directory.join(CHECKSUMS))? != checksum_file(&archive, &manifest).as_bytes() {
        return Err(invalid(
            "SHA256SUMS does not match contracts.tar.gz and release.json",
        ));
    }
    let release: Release = serde_json::from_slice(&manifest)?;
    if release.schema_version != 1
        || release.schema_versions.get("config") != Some(&1)
        || release.schema_versions.iter().any(|(kind, version)| {
            !matches!(kind.as_str(), "config" | "i18n" | "pii") || *version != 1
        })
        || release.members.is_empty()
    {
        return Err(invalid("invalid release manifest schema or member list"));
    }
    let commit = validate_commit(&release.source_commit)?;
    if let Some(expected) = source_commit
        && validate_commit(expected)? != commit
    {
        return Err(invalid(format_args!(
            "source_commit mismatch: expected {expected}, found {commit}"
        )));
    }
    verify_archive(&archive, &release.members)?;
    Ok(release)
}

fn release_directory(workspace: &Workspace, destination: &Path) -> Result<PathBuf, Error> {
    let mut resolved = if destination.is_absolute() {
        PathBuf::new()
    } else {
        workspace.root.clone()
    };
    for component in destination.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if let Ok(relative) = resolved.strip_prefix(&workspace.root) {
                    files::check_ancestors(&workspace.root, &relative.join(CHECKSUMS))?;
                }
                resolved.pop();
            }
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                resolved.push(component);
            }
        }
    }
    if let Ok(relative) = resolved.strip_prefix(&workspace.root) {
        let name = if relative.as_os_str().is_empty() {
            String::new()
        } else {
            files::posix(relative)?
        };
        workspace.check_bundle_destination(&name)?;
        files::check_ancestors(&workspace.root, &relative.join(CHECKSUMS))?;
    }
    Ok(resolved)
}

fn member_header(name: &str, size: u64) -> io::Result<tar::Header> {
    let mut header = tar::Header::new_ustar();
    header.set_path(name)?;
    header.set_entry_type(tar::EntryType::Regular);
    header.set_size(size);
    header.set_mode(0o644);
    header.set_uid(0);
    header.set_gid(0);
    header.set_mtime(0);
    header.set_cksum();
    Ok(header)
}

fn verify_archive(compressed: &[u8], members: &BTreeMap<String, String>) -> Result<(), Error> {
    let mut decoder = GzDecoder::new(compressed);
    let Some(header) = decoder.header() else {
        return Err(invalid("invalid gzip header"));
    };
    if compressed.get(3) != Some(&0) || header.mtime() != 0 || header.operating_system() != 255 {
        return Err(invalid("non-reproducible gzip header"));
    }
    let mut bytes = Vec::new();
    decoder.read_to_end(&mut bytes).map_err(archive_error)?;
    if !decoder.into_inner().is_empty() {
        return Err(invalid("trailing bytes after gzip stream"));
    }

    let mut archive = tar::Archive::new(bytes.as_slice());
    let mut entries = archive.entries().map_err(archive_error)?.raw(true);
    let mut end = 0;
    for (name, digest) in members {
        if !files::valid_posix(name) {
            return Err(invalid(format_args!(
                "invalid archive member path {name:?}"
            )));
        }
        let entry = entries
            .next()
            .ok_or_else(|| invalid(format_args!("missing archive member {name:?}")))?
            .map_err(archive_error)?;
        let expected = member_header(name, entry.size()).map_err(archive_error)?;
        if entry.header().as_bytes() != expected.as_bytes() {
            return Err(invalid(format_args!(
                "expected regular ustar member {name:?}, found {:?}",
                String::from_utf8_lossy(&entry.path_bytes())
            )));
        }
        let start = usize::try_from(entry.raw_file_position()).map_err(archive_error)?;
        let size = usize::try_from(entry.size()).map_err(archive_error)?;
        let tail = bytes
            .get(start..)
            .filter(|tail| tail.len() >= size)
            .ok_or_else(|| invalid(format_args!("truncated archive member {name:?}")))?;
        let (data, rest) = tail.split_at(size);
        let padding = (512 - size % 512) % 512;
        if rest.get(..padding) != Some(&[0; 512][..padding]) {
            return Err(invalid(format_args!("invalid tar padding after {name:?}")));
        }
        if sha256(data) != *digest {
            return Err(invalid(format_args!(
                "digest mismatch for archive member {name:?}"
            )));
        }
        end = start + size + padding;
    }
    if entries.next().transpose().map_err(archive_error)?.is_some() {
        return Err(invalid("unexpected archive member"));
    }
    if bytes.get(end..) != Some(&[0; 1024][..]) {
        return Err(invalid("archive must end with exactly two zero blocks"));
    }
    Ok(())
}

fn resolve_commit(
    workspace: &Workspace,
    explicit: Option<&str>,
    allow_dirty: bool,
) -> Result<String, Error> {
    let explicit = explicit.map(validate_commit).transpose()?;
    let git = |args: &[&str]| git_output(&workspace.root, args);
    let head = match git(&["rev-parse", "--verify", "HEAD"]) {
        Ok(output) if output.status.success() => {
            Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
        }
        _ if explicit.is_some() => None,
        Ok(output) => return Err(git_error(&output)),
        Err(error) => return Err(error),
    };
    let inside_checkout = head.is_some()
        || git(&["rev-parse", "--is-inside-work-tree"])
            .is_ok_and(|output| output.status.success() && output.stdout.starts_with(b"true"));
    if inside_checkout && !allow_dirty {
        for (name, expected) in &workspace.sources {
            let status = git(&["ls-files", "--error-unmatch", "--", name])?;
            let diff = git(&["diff", "--quiet", "--no-ext-diff", "HEAD", "--", name])?;
            if !status.status.success()
                || !diff.status.success()
                || files::read(&workspace.root.join(name))? != *expected
            {
                return Err(Error::Git(format!(
                    "contract input {name:?} is dirty or untracked; commit it or pass --allow-dirty"
                )));
            }
        }
    }
    match (explicit, head) {
        (Some(commit), _) => Ok(commit),
        (None, Some(head)) => validate_commit(&head),
        (None, None) => Err(Error::Git(
            "provide --source-commit outside a Git checkout".into(),
        )),
    }
}

fn git_output(root: &Path, args: &[&str]) -> Result<Output, Error> {
    Command::new("git")
        .arg("--literal-pathspecs")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|error| {
            Error::Git(format!(
                "could not run git: {error}; use --source-commit for an exported tree"
            ))
        })
}

fn git_error(output: &Output) -> Error {
    Error::Git(format!(
        "could not resolve Git HEAD: {}; use --source-commit for an exported tree",
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

fn validate_commit(value: &str) -> Result<String, Error> {
    if value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(value.to_ascii_lowercase());
    }
    Err(invalid(
        "source_commit must contain exactly 40 hexadecimal characters",
    ))
}

fn checksum_file(archive: &[u8], manifest: &[u8]) -> String {
    format!(
        "{}  {ARCHIVE}\n{}  {MANIFEST}\n",
        sha256(archive),
        sha256(manifest)
    )
}

fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn invalid(reason: impl std::fmt::Display) -> Error {
    Error::Bundle(reason.to_string())
}

fn archive_error(error: impl std::fmt::Display) -> Error {
    invalid(format_args!("{ARCHIVE}: {error}"))
}
