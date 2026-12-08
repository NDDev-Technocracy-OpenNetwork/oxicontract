//! Public API checks for the catalog compiler and generated artifacts.

use std::{fs, path::Path};

use oxii18n::{
    ArtifactSet, Direction, Error, MessageCatalog, MessageError, PlaceholderKind, ValidatorOptions,
};
use proptest::prelude::*;
use serde_json::{Value, json};

fn catalog() -> MessageCatalog {
    MessageCatalog::from_toml(include_str!("fixtures/catalog.toml")).unwrap()
}

fn validate(input: &MessageCatalog) -> Result<(), Error> {
    input.validate(ValidatorOptions::default()).map(|_| ())
}

fn json_artifact(artifacts: &ArtifactSet, path: &str) -> Value {
    serde_json::from_slice(&artifacts[Path::new(path)]).unwrap()
}

#[test]
fn loads_both_toml_shapes_and_exports_the_input_schema() {
    let catalog = catalog();
    assert_eq!(catalog.locale_meta["ar"].direction, Some(Direction::Rtl));
    assert_eq!(catalog.messages[0].translations["zh-Hans"], "保存");
    let schema = serde_json::to_value(MessageCatalog::json_schema()).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    assert!(validator.is_valid(&serde_json::to_value(catalog).unwrap()));
    assert!(validator.is_valid(&json!({
        "schema_version": 1, "default_locale": "en", "locales": ["en"],
        "messages": [{"key": "demo.save", "en": "Save"}]
    })));
    assert!(!validator.is_valid(&json!({
        "schema_version": 2, "default_locale": "en", "locales": ["en"], "messages": []
    })));
    assert!(matches!(
        MessageCatalog::from_toml("schema_version = 1\nunknown = true"),
        Err(Error::Toml(_))
    ));
}

#[test]
fn validates_well_formed_tags_and_rejects_case_folded_duplicates() {
    let mut input = catalog();
    for tag in [
        "en-GB",
        "zh-Hant-TW",
        "es-419",
        "de-CH-1901",
        "sl-rozaj-biske",
        "en-u-nu-latn",
        "i-klingon",
        "x-demo",
    ] {
        input.locales.push(tag.to_owned());
        for message in &mut input.messages {
            message
                .translations
                .insert(tag.to_owned(), message.translations["en"].clone());
        }
    }
    validate(&input).unwrap();
    for tag in [
        "en--IE",
        "q",
        "en-u",
        "en-u-nu-latn-u-ca",
        "sl-rozaj-rozaj",
        "../en",
    ] {
        let mut input = input.clone();
        input.locales.push(tag.to_owned());
        assert!(
            matches!(validate(&input), Err(Error::InvalidLocale(_))),
            "{tag}"
        );
    }
    input.locales.push("EN".to_owned());
    assert!(matches!(validate(&input), Err(Error::DuplicateLocale(_))));
}

#[test]
fn rejects_missing_undeclared_and_empty_translations() {
    let mut input = catalog();
    input.messages[0].translations.remove("ar");
    assert!(matches!(
        validate(&input),
        Err(Error::Translation {
            source: MessageError::Missing,
            ..
        })
    ));
    input.messages[0]
        .translations
        .insert("ar".to_owned(), "  ".to_owned());
    assert!(matches!(
        validate(&input),
        Err(Error::Translation {
            source: MessageError::Empty,
            ..
        })
    ));
    input.messages[0]
        .translations
        .insert("aa".to_owned(), "Save".to_owned());
    assert!(matches!(
        validate(&input),
        Err(Error::Translation {
            source: MessageError::Undeclared,
            ..
        })
    ));
}

#[test]
fn checks_nested_placeholders_by_name_and_kind() {
    let mut input = catalog();
    let checked = input.validate(ValidatorOptions::default()).unwrap();
    let placeholders = checked.placeholders("cart-summary").unwrap();
    assert_eq!(placeholders["count"], PlaceholderKind::Plural);
    assert_eq!(placeholders["state"], PlaceholderKind::Select);
    assert_eq!(placeholders["day"], PlaceholderKind::Date);
    assert_eq!(placeholders["clock"], PlaceholderKind::Time);
    assert_eq!(placeholders["amount"], PlaceholderKind::Number);
    assert_eq!(
        checked.placeholders("cart.notice").unwrap()["strong"],
        PlaceholderKind::Tag
    );

    let original = input.messages[1].translations["de"].clone();
    input.messages[1]
        .translations
        .insert("de".to_owned(), original.replace("state,", "status,"));
    assert!(matches!(validate(&input), Err(Error::Translation {
        source: MessageError::MissingPlaceholder(name), ..
    }) if name == "state"));
    input.messages[1].translations.insert(
        "de".to_owned(),
        original.replace("{amount, number, integer}", "{amount}"),
    );
    assert!(matches!(
        validate(&input),
        Err(Error::Translation {
            source: MessageError::PlaceholderKind {
                expected: PlaceholderKind::Number,
                actual: PlaceholderKind::Argument,
                ..
            },
            ..
        })
    ));
    input.messages[1]
        .translations
        .insert("de".to_owned(), format!("{original} {{extra}}"));
    assert!(matches!(validate(&input), Err(Error::Translation {
        source: MessageError::ExtraPlaceholder(name), ..
    }) if name == "extra"));
}

#[test]
fn requires_other_in_all_selector_types() {
    for pattern in [
        "{count, plural, one {One}}",
        "{count, selectordinal, one {First}}",
        "{state, select, paid {Paid}}",
        "{count, plural, other {{state, select, paid {Paid}}}}",
        "{count, plural, other {{count, select, other {Paid}}}}",
    ] {
        let mut input = catalog();
        for translation in input.messages[0].translations.values_mut() {
            *translation = pattern.to_owned();
        }
        assert!(
            matches!(
                validate(&input),
                Err(Error::Translation {
                    source: MessageError::Icu(_) | MessageError::PlaceholderKind { .. },
                    ..
                })
            ),
            "{pattern}"
        );
    }
}

#[test]
fn rejects_bad_keys_dart_identifiers_and_empty_surface_selectors() {
    let mut input = catalog();
    input.messages[0].key = "staff.edit".into();
    assert!(matches!(validate(&input), Err(Error::DuplicateKey(_))));
    input.messages[0].key = "staff-edit".into();
    assert!(matches!(validate(&input), Err(Error::ArbCollision { .. })));
    input.messages[0].key = "class".into();
    assert!(matches!(
        validate(&input),
        Err(Error::ReservedArbKey { .. })
    ));
    input.messages[0].key = "common.save".into();
    input.messages[0]
        .translations
        .insert("en".into(), "{switch}".into());
    assert!(matches!(validate(&input), Err(Error::Translation {
        source: MessageError::InvalidPlaceholder(name), ..
    }) if name == "switch"));
    input.messages[0]
        .translations
        .insert("en".into(), "Save".into());
    input
        .surfaces
        .get_mut("web")
        .unwrap()
        .include_prefixes
        .push("typo.".into());
    assert!(matches!(
        validate(&input),
        Err(Error::UnmatchedSelector { .. })
    ));

    let mut input = catalog();
    input.messages[3].key = "account.resetPassword".into();
    assert!(matches!(validate(&input), Err(Error::SecretLikeKey(_))));
    input
        .validate(ValidatorOptions {
            lint_secret_like_keys: false,
        })
        .unwrap();
}

#[test]
fn emits_sorted_deterministic_outputs_and_isolated_projections() {
    let input = catalog();
    let compiled = input.compile(ValidatorOptions::default()).unwrap();
    let mut reordered = input.clone();
    reordered.locales.reverse();
    reordered.messages.reverse();
    assert_eq!(
        compiled,
        reordered.compile(ValidatorOptions::default()).unwrap()
    );

    let files = compiled.files();
    let ar = json_artifact(files, "flutter/app_ar.arb");
    assert_eq!(ar["@@locale"], "ar");
    assert_eq!(
        ar["@cartSummary"]["description"],
        "Date, amount, and count shown after checkout"
    );
    let placeholders = &ar["@cartSummary"]["placeholders"];
    assert_eq!(placeholders["count"]["type"], "int");
    assert_eq!(placeholders["state"]["type"], "String");
    assert_eq!(placeholders["amount"]["type"], "num");
    assert_eq!(placeholders["day"]["type"], "DateTime");
    assert_eq!(placeholders["clock"]["type"], "DateTime");
    assert_eq!(
        json_artifact(files, "flutter/app_zh_Hans.arb")["@@locale"],
        "zh_Hans"
    );

    let json = json_artifact(files, "surfaces/web/i18next/messages_en.json");
    assert!(json.get("cart.notice").is_some());
    assert!(json.get("staff.edit").is_none());
    assert_eq!(json["common.save"], "Save '{draft}'");
    let arb = json_artifact(files, "surfaces/web/flutter/app_en.arb");
    assert!(arb.get("cartNotice").is_some());
    assert!(arb.get("staffEdit").is_none());
    let ts = std::str::from_utf8(&files[Path::new("surfaces/web/i18next/messages.d.ts")]).unwrap();
    assert!(ts.contains("readonly \"strong\": (children: string) => string;"));
    assert!(!ts.contains("staff.edit"));
}

#[test]
fn detects_missing_stale_and_unexpected_artifacts() {
    let directory = tempfile::tempdir().unwrap();
    let compiled = catalog().compile(ValidatorOptions::default()).unwrap();
    let root = directory.path().join("new");
    assert_eq!(
        compiled.check_directory(&root).unwrap().missing.len(),
        compiled.files().len()
    );

    for (path, bytes) in compiled.files() {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    assert!(compiled.check_directory(&root).unwrap().is_clean());
    fs::remove_file(root.join("messages.rs")).unwrap();
    fs::write(root.join("unmanaged.txt"), b"unexpected").unwrap();
    fs::write(root.join("flutter/app_en.arb"), b"stale").unwrap();
    let report = compiled.check_directory(root).unwrap();
    assert_eq!(report.missing, [Path::new("messages.rs")]);
    assert_eq!(report.stale, [Path::new("flutter/app_en.arb")]);
    assert_eq!(report.unexpected, [Path::new("unmanaged.txt")]);
}

proptest! {
    #[test]
    fn arb_normalization_is_idempotent_and_collisions_are_rejected(
        left in "[a-z][a-z0-9]{1,10}", right in "[a-z][a-z0-9]{1,10}",
        separator in prop::sample::select(vec!['.', '-', '_'])
    ) {
        let mut input = catalog();
        input.surfaces.clear();
        let key = format!("{left}{separator}{right}");
        input.messages[0].key = key;
        let compiled = input.compile(ValidatorOptions::default()).unwrap();
        let output = json_artifact(compiled.files(), "flutter/app_en.arb");
        let expected = format!("{left}{}{}", right[..1].to_ascii_uppercase(), &right[1..]);
        prop_assert_eq!(&output[&expected], &json!("Save '{draft}'"));
        input.messages[0].key = expected.clone();
        let compiled = input.compile(ValidatorOptions::default()).unwrap();
        let output = json_artifact(compiled.files(), "flutter/app_en.arb");
        prop_assert_eq!(&output[&expected], &json!("Save '{draft}'"));
        input.messages[1].key = format!("{left}.{right}");
        let result = validate(&input);
        prop_assert!(matches!(result, Err(Error::ArbCollision { .. })), "{result:?}");
    }

    #[test]
    fn json_and_arb_round_trip_unicode(text in "[^{}<>']{1,80}") {
        prop_assume!(!text.trim().is_empty());
        let mut input = catalog();
        for translation in input.messages[0].translations.values_mut() {
            translation.clone_from(&text);
        }
        let compiled = input.compile(ValidatorOptions::default()).unwrap();
        let json = json_artifact(compiled.files(), "i18next/messages_en.json");
        let arb = json_artifact(compiled.files(), "flutter/app_en.arb");
        prop_assert_eq!(json["common.save"].as_str(), Some(text.as_str()));
        prop_assert_eq!(arb["commonSave"].as_str(), Some(text.as_str()));
    }
}
