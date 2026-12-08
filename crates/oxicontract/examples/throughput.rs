#![forbid(unsafe_code)]
//! Measures the compiler, redactor and release operations against example contracts.

use std::{error::Error, fs, hint::black_box, time::Instant};

use oxicontract::{Workspace, verify_bundle};
use oxii18n::{MessageCatalog, ValidatorOptions};
use oxipii::PersonalDataContract;

const MESSAGES: &str = include_str!("data/messages.toml");
const PERSONAL_DATA: &str = include_str!("data/personal-data.toml");
const CONFIG: &str = include_str!("data/oxicontract.toml");
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

fn main() -> Result<(), Box<dyn Error>> {
    let catalog = MessageCatalog::from_toml(MESSAGES)?;
    let contract = PersonalDataContract::from_toml(PERSONAL_DATA)?;
    let redactor = contract.validate()?.redactor();
    let payload = serde_json::json!({
        "metadata": { "email": "sample@example.org", "token_count": 42 },
        "detail": "bearer token123 for sample@example.org",
        "tags": ["order", "+12025550123"],
    });
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    for (name, contents) in [
        ("messages.toml", MESSAGES),
        ("personal-data.toml", PERSONAL_DATA),
        ("oxicontract.toml", CONFIG),
    ] {
        fs::write(root.join(name), contents)?;
    }
    let workspace = Workspace::load(root, "oxicontract.toml")?;
    let bundle = root.join("dist/release");
    workspace.bundle(None, Some(COMMIT), false)?;

    measure("i18n compilation", 500, || {
        black_box(catalog.compile(black_box(ValidatorOptions::default()))?);
        Ok(())
    })?;
    measure("PII DAG validation", 500, || {
        black_box(black_box(&contract).validate()?);
        Ok(())
    })?;
    measure("JSON redaction", 5_000, || {
        black_box(redactor.redact_json(black_box(&payload)));
        Ok(())
    })?;
    measure("text redaction", 5_000, || {
        black_box(redactor.scrub_text(black_box("Bearer token123 for sample@example.org")));
        Ok(())
    })?;
    measure("bundle assembly", 100, || {
        black_box(workspace.bundle(None, Some(COMMIT), false)?);
        Ok(())
    })?;
    measure("bundle verification", 200, || {
        black_box(verify_bundle(&bundle, Some(COMMIT))?);
        Ok(())
    })?;
    Ok(())
}

fn measure(
    name: &str,
    iterations: u32,
    mut operation: impl FnMut() -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    operation()?;
    let start = Instant::now();
    for _ in 0..iterations {
        operation()?;
    }
    let elapsed = start.elapsed();
    println!(
        "{name}: {:.0} operations/s ({iterations} operations in {:.2?})",
        f64::from(iterations) / elapsed.as_secs_f64(),
        elapsed
    );
    Ok(())
}
