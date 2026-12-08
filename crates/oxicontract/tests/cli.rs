#![forbid(unsafe_code)]
//! Exercises the installed CLI interface with temporary workspaces.

use std::{
    fs,
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    process::{Command, Output},
};

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const OTHER_COMMIT: &str = "0123456789abcdef0123456789abcdef01234568";
const CONFIG: &str = include_str!("../examples/data/oxicontract.toml");

fn workspace() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    for (name, text) in [
        ("oxicontract.toml", CONFIG),
        (
            "messages.toml",
            include_str!("../examples/data/messages.toml"),
        ),
        (
            "personal-data.toml",
            include_str!("../examples/data/personal-data.toml"),
        ),
    ] {
        fs::write(directory.path().join(name), text).unwrap();
    }
    directory
}

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxicontract"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap()
}

fn success(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn failure(output: Output, expected: &str) {
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && message.contains(expected),
        "{message}"
    );
}

#[test]
fn checks_missing_stale_and_unexpected_files() {
    let directory = workspace();
    let root = directory.path();
    failure(run(root, &["check"]), "missing:");
    success(run(root, &["generate"]));
    success(run(root, &["check"]));
    let output = root.join("generated/i18n");
    fs::write(output.join("messages.rs"), "stale").unwrap();
    fs::write(output.join("extra.txt"), "unexpected").unwrap();
    fs::remove_file(root.join("generated/pii/erasure-plan.json")).unwrap();
    fs::remove_file(output.join("flutter/app_en.arb")).unwrap();
    let result = run(root, &["check"]);
    let diagnostics = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success());
    for expected in [
        "missing: generated/pii/erasure-plan.json",
        "missing: generated/i18n/flutter/app_en.arb",
        "stale: generated/i18n/messages.rs",
        "unexpected: generated/i18n/extra.txt",
    ] {
        assert!(diagnostics.contains(expected), "{diagnostics}");
    }
    fs::remove_file(output.join("extra.txt")).unwrap();
    success(run(root, &["generate"]));
    success(run(root, &["check"]));
}

#[test]
fn checks_byte_json_toml_and_directory_projections() {
    let directory = workspace();
    let root = directory.path();
    let config =
        format!("{CONFIG}\n[[custom_artifacts]]\nid = \"policy\"\nsource = \"policy.toml\"\n");
    fs::write(root.join("config.toml"), config).unwrap();
    fs::write(root.join("policy.toml"), "[rules]\nlimit = 4\n").unwrap();
    success(run(
        root,
        &["generate", "--root", ".", "--config", "config.toml"],
    ));
    let i18n = root.join("generated/i18n");
    fs::copy(i18n.join("messages.rs"), root.join("consumer.rs")).unwrap();
    fs::write(
        root.join("consumer.json"),
        "{ \"rules\": { \"limit\": 4 } }\r\n",
    )
    .unwrap();
    fs::write(
        root.join("consumer.toml"),
        "[rules]\r\nlimit = 4\r\nextra = true\r\n",
    )
    .unwrap();
    fs::create_dir(root.join("mobile")).unwrap();
    for entry in fs::read_dir(i18n.join("flutter")).unwrap() {
        let entry = entry.unwrap();
        let data: Value = serde_json::from_slice(&fs::read(entry.path()).unwrap()).unwrap();
        fs::write(
            root.join("mobile").join(entry.file_name()),
            data.to_string(),
        )
        .unwrap();
    }
    let flags = [
        "check-projection",
        "--config",
        "config.toml",
        "--artifact",
        "generated/i18n/messages.rs",
        "--consumer",
        "consumer.rs",
        "--artifact",
        "generated/custom/policy.json",
        "--consumer",
        "consumer.json",
        "--artifact",
        "generated/custom/policy.json",
        "--consumer",
        "consumer.toml",
        "--artifact",
        "generated/i18n/flutter",
        "--consumer",
        "mobile",
    ];
    success(run(root, &flags));
    fs::write(root.join("consumer.toml"), "[rules]\nlimit = 5\n").unwrap();
    failure(run(root, &flags), "rules.limit");
    fs::write(root.join("consumer.toml"), "[rules]\nlimit = 4\n").unwrap();
    fs::write(root.join("mobile/extra.arb"), "{}").unwrap();
    failure(run(root, &flags), "unexpected consumer file");
    failure(
        run(
            root,
            &[
                "check-projection",
                "--artifact",
                "a",
                "--artifact",
                "b",
                "--consumer",
                "b",
            ],
        ),
        "one --consumer",
    );
}

#[test]
fn validates_and_compiles_custom_formats() {
    let directory = workspace();
    let root = directory.path();
    fs::write(
        root.join("oxicontract.toml"),
        format!(
            "{CONFIG}\n{}",
            r#"
[[custom_artifacts]]
id = "rates"
source = "rates.json"
output = "generated/rates.json"
schema = "rates.schema.json"
format = "canonical-json"

[[custom_artifacts]]
id = "raw"
source = "rates.json"
format = "passthrough"
"#
        ),
    )
    .unwrap();
    let input = b"{ \"z\": 1.0, \"a\": 2 }\r\n";
    fs::write(root.join("rates.json"), input).unwrap();
    let schema = root.join("rates.schema.json");
    fs::write(&schema, r#"{"type":"object","required":["missing"]}"#).unwrap();
    failure(run(root, &["generate"]), "custom artifact \"rates\"");
    assert!(!root.join("generated").exists());
    fs::write(&schema, r#"{"$ref":"file:///unavailable.json"}"#).unwrap();
    failure(run(root, &["generate"]), "custom artifact \"rates\"");
    fs::write(&schema, r#"{"type":"object","required":["a","z"]}"#).unwrap();
    success(run(root, &["generate"]));
    assert_eq!(
        fs::read(root.join("generated/rates.json")).unwrap(),
        br#"{"a":2,"z":1}"#
    );
    assert_eq!(
        fs::read(root.join("generated/custom/raw.json")).unwrap(),
        input
    );
    fs::write(root.join("generated/handwritten.txt"), b"extra").unwrap();
    success(run(root, &["check"]));
    fs::write(root.join("generated/custom/extra.json"), b"{}").unwrap();
    failure(
        run(root, &["check"]),
        "unexpected: generated/custom/extra.json",
    );
}

#[test]
fn prints_usable_schemas_and_compiles_standalone_contracts() {
    let directory = workspace();
    let root = directory.path();
    for kind in [
        "config",
        "i18n",
        "pii",
        "erasure-plan",
        "export-manifest",
        "redaction-rules",
    ] {
        let schema: Value =
            serde_json::from_slice(&success(run(root, &["schema", "--kind", kind]))).unwrap();
        let validator = jsonschema::options().offline().build(&schema).unwrap();
        if kind == "config" {
            assert!(validator.is_valid(&json!({"schema_version": 1, "i18n": {"catalog": "messages.toml", "output_dir": "generated"}})));
            assert!(!validator.is_valid(&json!({"schema_version": 2})));
            assert!(!validator.is_valid(&json!({"schema_version": 1, "unknown": true})));
        }
    }
    success(run(root, &["i18n", "validate", "messages.toml"]));
    success(run(
        root,
        &["i18n", "compile", "messages.toml", "--out", "one"],
    ));
    assert!(root.join("one/messages.rs").is_file());
    success(run(root, &["pii", "validate", "personal-data.toml"]));
    success(run(
        root,
        &[
            "pii",
            "compile",
            "personal-data.toml",
            "--out",
            "two",
            "--emit-schemas",
        ],
    ));
    assert!(root.join("two/redaction-rules.schema.json").is_file());
}

#[test]
fn produces_a_deterministic_ustar_bundle_and_verifies_it() {
    let directory = workspace();
    let root = directory.path();
    fs::write(
        root.join("oxicontract.toml"),
        format!("{CONFIG}\n[bundle]\ninclude_sources = [\"readme.txt\"]\n"),
    )
    .unwrap();
    fs::write(root.join("readme.txt"), "bundle note").unwrap();
    success(run(root, &["bundle", "--source-commit", COMMIT]));
    success(run(
        root,
        &["bundle", "--source-commit", COMMIT, "--out", "second"],
    ));
    for name in ["contracts.tar.gz", "release.json", "SHA256SUMS"] {
        assert_eq!(
            fs::read(root.join("dist/release").join(name)).unwrap(),
            fs::read(root.join("second").join(name)).unwrap()
        );
    }
    let released = root.join("dist/release");
    let compressed = fs::read(released.join("contracts.tar.gz")).unwrap();
    assert_eq!(&compressed[..8], &[0x1f, 0x8b, 8, 0, 0, 0, 0, 0]);
    assert_eq!(compressed[9], 255);
    let mut tar_bytes = Vec::new();
    flate2::read::GzDecoder::new(compressed.as_slice())
        .read_to_end(&mut tar_bytes)
        .unwrap();
    let mut archive = tar::Archive::new(tar_bytes.as_slice());
    let paths: Vec<_> = archive
        .entries()
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let header = entry.header();
            assert!(header.as_ustar().is_some() && header.entry_type().is_file());
            assert_eq!(
                (
                    header.uid().unwrap(),
                    header.gid().unwrap(),
                    header.mtime().unwrap()
                ),
                (0, 0, 0)
            );
            assert_eq!(header.mode().unwrap(), 0o644);
            String::from_utf8(entry.path_bytes().into_owned()).unwrap()
        })
        .collect();
    assert!(paths.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(paths.iter().all(|path| !path.contains('\\')));
    assert!(paths.contains(&"messages.toml".into()));
    assert!(paths.contains(&"readme.txt".into()));
    assert!(paths.contains(&"generated/i18n/flutter/app_en.arb".into()));
    success(run(
        root,
        &[
            "verify-bundle",
            "--directory",
            "dist/release",
            "--source-commit",
            COMMIT,
        ],
    ));
    #[cfg(target_os = "linux")]
    success(
        Command::new("sha256sum")
            .args(["--check", "SHA256SUMS"])
            .current_dir(released)
            .output()
            .unwrap(),
    );
}

#[test]
fn rejects_bundle_tampering_even_with_recomputed_outer_digests() {
    let directory = workspace();
    let root = directory.path();
    success(run(
        root,
        &["bundle", "--source-commit", COMMIT, "--out", "release"],
    ));
    let release = root.join("release");
    let verify = || run(root, &["verify-bundle", "--directory", "release"]);
    failure(
        run(
            root,
            &[
                "verify-bundle",
                "--directory",
                "release",
                "--source-commit",
                OTHER_COMMIT,
            ],
        ),
        "source_commit mismatch",
    );
    let path = release.join("contracts.tar.gz");
    let original = fs::read(&path).unwrap();
    let checksums = release.join("SHA256SUMS");
    fs::write(checksums, "bad").unwrap();
    failure(verify(), "SHA256SUMS");

    let mut gzip_trailer = original.clone();
    gzip_trailer.extend_from_slice(&[0, 1]);
    replace_archive(&release, &gzip_trailer);
    failure(verify(), "trailing bytes after gzip stream");

    let mut tar_bytes = Vec::new();
    flate2::read::GzDecoder::new(original.as_slice())
        .read_to_end(&mut tar_bytes)
        .unwrap();
    let mut parsed = tar::Archive::new(tar_bytes.as_slice());
    let entries: Vec<_> = parsed
        .entries()
        .unwrap()
        .map(|entry| {
            let mut entry = entry.unwrap();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            (entry.header().clone(), bytes)
        })
        .collect();
    let modified = |entries: &[(tar::Header, Vec<u8>)]| {
        let mut archive = tar::Builder::new(Vec::new());
        for (header, bytes) in entries {
            archive.append(header, bytes.as_slice()).unwrap();
        }
        let mut encoder = flate2::GzBuilder::new()
            .operating_system(255)
            .write(Vec::new(), flate2::Compression::default());
        encoder.write_all(&archive.into_inner().unwrap()).unwrap();
        replace_archive(&release, &encoder.finish().unwrap());
    };

    let mut changed = entries.clone();
    changed[0].1[0] ^= 1;
    modified(&changed);
    failure(verify(), "digest mismatch");

    let mut changed = entries.clone();
    changed.swap(0, 1);
    modified(&changed);
    failure(verify(), "expected regular ustar member");

    let mut changed = entries.clone();
    changed[0].0.set_entry_type(tar::EntryType::Symlink);
    changed[0].0.set_cksum();
    modified(&changed);
    failure(verify(), "expected regular ustar member");

    let mut changed = entries.clone();
    changed[0].0.as_mut_bytes()[..100].fill(0);
    changed[0].0.as_mut_bytes()[..8].copy_from_slice(b"../thing");
    changed[0].0.set_cksum();
    modified(&changed);
    failure(verify(), "expected regular ustar member");

    modified(&entries[..entries.len() - 1]);
    failure(verify(), "missing archive member");

    let mut changed = entries;
    let mut extra = changed.last().unwrap().clone();
    extra.0.set_path("zzz-extra").unwrap();
    extra.0.set_cksum();
    changed.push(extra);
    modified(&changed);
    failure(verify(), "unexpected archive member");
}

fn replace_archive(release: &Path, archive: &[u8]) {
    let manifest = fs::read(release.join("release.json")).unwrap();
    let archive_digest = hex::encode(Sha256::digest(archive));
    let manifest_digest = hex::encode(Sha256::digest(manifest));
    fs::write(release.join("contracts.tar.gz"), archive).unwrap();
    fs::write(
        release.join("SHA256SUMS"),
        format!("{archive_digest}  contracts.tar.gz\n{manifest_digest}  release.json\n"),
    )
    .unwrap();
}

#[test]
fn uses_git_head_and_requires_clean_tracked_contract_inputs() {
    let directory = workspace();
    let root = directory.path();
    let git = |args: &[&str]| {
        success(
            Command::new("git")
                .current_dir(root)
                .args(args)
                .output()
                .unwrap(),
        )
    };
    git(&["init", "-q"]);
    git(&[
        "add",
        "oxicontract.toml",
        "messages.toml",
        "personal-data.toml",
    ]);
    git(&[
        "-c",
        "user.name=Contract Example",
        "-c",
        "user.email=contract@example.org",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        "Add example inputs",
    ]);
    let commit = String::from_utf8(git(&["rev-parse", "HEAD"])).unwrap();
    success(run(root, &["bundle"]));
    success(run(
        root,
        &[
            "verify-bundle",
            "--directory",
            "dist/release",
            "--source-commit",
            commit.trim(),
        ],
    ));
    let input = root.join("messages.toml");
    let mut text = fs::read_to_string(&input).unwrap();
    text.push_str("\n# a pending edit\n");
    fs::write(input, text).unwrap();
    failure(run(root, &["bundle"]), "dirty or untracked");
    failure(
        run(root, &["bundle", "--source-commit", COMMIT]),
        "dirty or untracked",
    );
    success(run(root, &["bundle", "--allow-dirty"]));
}

#[test]
fn rejects_conflicting_and_escaping_paths_before_writing() {
    let directory = workspace();
    let root = directory.path();
    let path: PathBuf = root.join("oxicontract.toml");
    for (output, message) in [
        ("../escape", "expected a portable relative path"),
        ("messages.toml", "overlaps generated output"),
        (
            "generated/i18n/messages.rs",
            "overlapping generated artifact",
        ),
    ] {
        fs::write(&path, format!("{CONFIG}\n[[custom_artifacts]]\nid = \"old\"\nsource = \"messages.toml\"\noutput = \"{output}\"\nformat = \"passthrough\"\n")).unwrap();
        failure(run(root, &["generate"]), message);
        assert!(!root.join("generated").exists());
    }
}

#[test]
fn resolves_release_destinations_relative_to_the_workspace() {
    let directory = workspace();
    let root = directory.path();
    let child = root.join("nested");
    fs::create_dir(&child).unwrap();
    for name in ["oxicontract.toml", "messages.toml", "personal-data.toml"] {
        fs::copy(root.join(name), child.join(name)).unwrap();
    }
    success(run(
        &child,
        &["bundle", "--source-commit", COMMIT, "--out", "../release"],
    ));
    success(run(root, &["verify-bundle", "--directory", "release"]));
    success(run(
        &child,
        &["bundle", "--source-commit", COMMIT, "--out", "."],
    ));
    success(run(&child, &["verify-bundle", "--directory", "."]));
    failure(
        run(
            &child,
            &[
                "bundle",
                "--source-commit",
                COMMIT,
                "--out",
                "generated/i18n/../i18n",
            ],
        ),
        "overlaps contract paths",
    );
}
