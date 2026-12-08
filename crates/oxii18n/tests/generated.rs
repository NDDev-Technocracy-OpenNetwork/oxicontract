//! Exercises generated files with downstream compilers and schema validation.

use std::{fs, path::Path, process::Command};

use oxii18n::{CompiledArtifacts, MessageCatalog, ValidatorOptions};
use serde_json::{Value, json};

fn compile() -> CompiledArtifacts {
    MessageCatalog::from_toml(include_str!("fixtures/catalog.toml"))
        .unwrap()
        .compile(ValidatorOptions::default())
        .unwrap()
}

fn write_artifacts(root: &Path) {
    for (path, bytes) in compile().files() {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
}

fn run(command: &mut Command) {
    let output = command
        .output()
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    assert!(
        output.status.success(),
        "{command:?}\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn generated_rust_compiles_with_clippy_and_formats_messages() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let mut catalog = MessageCatalog::from_toml(include_str!("fixtures/catalog.toml")).unwrap();
    for locale in ["en-1901", "en-n1901", "x-demo"] {
        catalog.locales.push(locale.to_owned());
        for message in &mut catalog.messages {
            message
                .translations
                .insert(locale.to_owned(), message.translations["en"].clone());
        }
    }
    let module = catalog
        .validate(ValidatorOptions::default())
        .unwrap()
        .emit_rust_module();
    fs::write(root.join("messages.rs"), module).unwrap();
    fs::write(
        root.join("main.rs"),
        r#"
pub mod messages;

use formatjs_icu_messageformat::DateTimeValue;
use std::sync::Arc;
use messages::{
    KeyCartNoticeParams, KeyCartSummaryParams, Locale, MessageKey, format_cart_notice,
    format_cart_summary, format_common_save, template,
};

fn main() {
    assert_eq!(Locale::DEFAULT, Locale::TagEn);
    assert_eq!(Locale::TagEnNumbered1901.tag(), "en-1901");
    assert_eq!(Locale::TagEnN1901.tag(), "en-n1901");
    assert_eq!(template(Locale::TagEn, MessageKey::KeyCommonSave), "Save '{draft}'");
    assert_eq!(format_common_save(Locale::TagEn), "Save {draft}");
    let rendered = format_cart_summary(Locale::TagEn, KeyCartSummaryParams {
        arg_count: 3,
        arg_state: "paid",
        arg_amount: 11.0,
        arg_day: DateTimeValue::from_unix_millis(0),
        arg_clock: DateTimeValue::from_unix_millis(0),
    }).unwrap();
    assert!(rendered.starts_with("3 items: 11,"), "{rendered}");
    let rendered = format_cart_notice(Locale::TagXDemo, KeyCartNoticeParams {
        arg_customer: "Ada",
        arg_strong: Arc::new(Ok),
    }).unwrap();
    assert_eq!(rendered, "Ada, thank you.");
}

"#,
    )
    .unwrap();

    fs::create_dir(root.join("src")).unwrap();
    fs::rename(root.join("main.rs"), root.join("src/main.rs")).unwrap();
    fs::rename(root.join("messages.rs"), root.join("src/messages.rs")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"generated_fixture\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\
         [dependencies]\nformatjs_icu_messageformat = \"=0.3.4\"\n",
    )
    .unwrap();
    let manifest = root.join("Cargo.toml");
    let package = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = if package.join("../../Cargo.lock").is_file() {
        package.join("../..")
    } else {
        package.to_owned()
    };
    fs::copy(workspace.join("Cargo.lock"), root.join("Cargo.lock")).unwrap();
    run(Command::new("rustfmt").current_dir(root).args([
        "--edition",
        "2024",
        "--check",
        "src/messages.rs",
    ]));
    let target = workspace.join("target");
    let cargo = env!("CARGO");
    run(Command::new(cargo)
        .current_dir(&workspace)
        .args(["clippy", "--offline", "--manifest-path"])
        .arg(&manifest)
        .arg("--target-dir")
        .arg(&target)
        .args(["--", "-D", "warnings"]));
    run(Command::new(cargo)
        .current_dir(&workspace)
        .args(["run", "--offline", "--locked", "--manifest-path"])
        .arg(&manifest)
        .arg("--target-dir")
        .arg(&target));
}

#[test]
fn arb_resources_match_their_schema() {
    let schema = json!({
        "type": "object",
        "required": ["@@locale"],
        "properties": {"@@locale": {"type": "string"}},
        "patternProperties": {
            "^[a-z][a-zA-Z0-9]*$": {"type": "string"},
            "^@[a-z][a-zA-Z0-9]*$": {
                "type": "object",
                "required": ["placeholders"],
                "properties": {
                    "description": {"type": "string"},
                    "placeholders": {
                        "type": "object",
                        "additionalProperties": {
                            "type": "object",
                            "required": ["type"],
                            "properties": {
                                "type": {"enum": ["String", "int", "num", "DateTime"]},
                                "format": {"type": "string"},
                                "optionalParameters": {"type": "object"}
                            },
                            "additionalProperties": false
                        }
                    }
                },
                "additionalProperties": false
            }
        },
        "additionalProperties": false
    });
    let validator = jsonschema::validator_for(&schema).unwrap();
    for (path, bytes) in compile().files() {
        if path.extension().is_some_and(|extension| extension == "arb") {
            let resource: Value = serde_json::from_slice(bytes).unwrap();
            validator
                .validate(&resource)
                .unwrap_or_else(|error| panic!("{path:?}: {error}"));
        }
    }
}

#[test]
#[ignore = "requires the native TypeScript 7 compiler"]
fn generated_declarations_pass_native_typescript() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_artifacts(root);
    fs::write(root.join("index.ts"), r#"
import type { Locale, MessageKey, MessageParams, MessageResource, Resources } from "./i18next/messages.js";
import type { MessageKey as WebKey } from "./surfaces/web/i18next/messages.js";

declare function format<Key extends MessageKey>(locale: Locale, key: Key, params: MessageParams[Key]): string;
declare const bundles: Resources;
const english: MessageResource = bundles.en;
const webKey: WebKey = "cart.notice";
format("en", webKey, { customer: english["common.save"], strong: (text) => text });
format("zh-Hans", "cart-summary", { amount: 11, count: 3, clock: new Date(), day: new Date(), state: "paid" });
// @ts-expect-error A date parameter requires a Date.
format("de", "cart-summary", { amount: 11, count: 3, clock: "now", day: new Date(), state: "paid" });
// @ts-expect-error The web projection excludes staff messages.
const privateKey: WebKey = "staff.edit";
"#).unwrap();
    let compiler = std::env::var_os("OXII18N_TSC").unwrap_or_else(|| "tsc".into());
    run(Command::new(compiler).current_dir(root).args([
        "--ignoreConfig",
        "--strict",
        "--noEmit",
        "--verbatimModuleSyntax",
        "--target",
        "ES2024",
        "--module",
        "ESNext",
        "--moduleResolution",
        "bundler",
        "index.ts",
    ]));
}

#[test]
#[ignore = "requires the Flutter SDK"]
fn generated_arb_passes_flutter_gen_l10n() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_artifacts(root);
    fs::write(root.join("pubspec.yaml"), "name: localization_fixture\nenvironment:\n  sdk: '>=3.0.0 <4.0.0'\nflutter:\n  generate: true\n").unwrap();
    fs::write(
        root.join("l10n.yaml"),
        "arb-dir: flutter\noutput-dir: lib\ntemplate-arb-file: app_en.arb\nuse-escaping: true\n",
    )
    .unwrap();
    run(Command::new("flutter").current_dir(root).arg("gen-l10n"));
    assert!(root.join("lib/app_localizations.dart").is_file());
}
