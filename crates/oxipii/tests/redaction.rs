//! Runtime redaction and identifier detection tests.

use oxipii::{CompiledRedactor, PersonalDataContract, REDACTED, normalize_key};
use proptest::prelude::*;
use serde_json::json;

fn contract() -> PersonalDataContract {
    PersonalDataContract::from_toml(include_str!("fixtures/personal-data.toml")).unwrap()
}

#[test]
fn matches_exact_keys_and_delimited_tokens_without_substring_matches() {
    let mut c = contract();
    c.telemetry_boundary
        .allowed_key_overrides
        .push("USER".into());
    c.telemetry_boundary.forbidden_key_tokens.push("a_a".into());
    let redactor = CompiledRedactor::from_contract(&c).unwrap();
    assert_eq!(
        normalize_key("  Reader.EMAILAddress__"),
        "reader_email_address"
    );
    for key in [
        "readerEmail",
        "AccessToken",
        "USER",
        "some_userId",
        "xa_a_a",
    ] {
        assert!(redactor.is_forbidden_key(key), "{key:?}");
    }
    for key in [
        "tokenCount",
        "username",
        "tokenized",
        "organization_id",
        "request_id",
        "cursor",
    ] {
        assert!(!redactor.is_forbidden_key(key), "{key:?}");
    }
}

#[test]
fn scrubs_json_recursively_and_preserves_scalar_types() {
    let redactor = CompiledRedactor::from_contract(&contract()).unwrap();
    let input = json!({
        "user": {"name": "Example"},
        "organization_id": 42,
        "request_id": "req-84",
        "cursor": "next",
        "items": [{
            "readerEmail": "test@example.org",
            "access_token": null,
            "message": "Bearer demo-value, test@example.org, +12025550123, ISBN 978-0-306-40615-7",
            "jwt": "eyJdemo.aWQ.signature",
            "done": true
        }]
    });
    assert_eq!(
        redactor.redact_json(&input),
        json!({
            "user": REDACTED,
            "organization_id": 42,
            "request_id": "req-84",
            "cursor": "next",
            "items": [{
                "readerEmail": REDACTED,
                "access_token": REDACTED,
                "message": "Bearer <redacted>, <email>, <phone>, ISBN 978-0-306-40615-7",
                "jwt": "<jwt>",
                "done": true
            }]
        })
    );
}

#[test]
fn applies_value_rules_in_order_with_literal_replacements() {
    let mut c = contract();
    c.telemetry_boundary.value_families[0].replacement = "test@example.org $1".into();
    let redactor = CompiledRedactor::from_contract(&c).unwrap();
    assert_eq!(redactor.scrub_text("Bearer demo"), "<email> $1");
}

#[test]
fn heuristic_is_configurable_and_preserves_common_non_personal_identifiers() {
    let mut c = contract();
    let redactor = CompiledRedactor::from_contract(&c).unwrap();
    for input in ["mail: reader@example.org", "telephone: +12025550123"] {
        assert!(redactor.contains_personal_identifier(input));
    }
    for input in [
        "ISBN 978-0-306-40615-7",
        "ISBN 0306406152",
        "2026",
        "550e8400-e29b-41d4-a716-446655440000",
        "req-123456789012",
        "ref+1234567890",
        "+1234567890123456",
        "+123456789-0123",
    ] {
        assert!(!redactor.contains_personal_identifier(input), "{input:?}");
    }
    c.telemetry_boundary.identifier_heuristic.email = false;
    c.telemetry_boundary.identifier_heuristic.e164_phone = false;
    let redactor = CompiledRedactor::from_contract(&c).unwrap();
    assert!(!redactor.contains_personal_identifier("reader@example.org +12025550123"));
}

proptest! {
    #[test]
    fn normalization_is_idempotent_and_has_canonical_separators(input in any::<String>()) {
        let output = normalize_key(&input);
        prop_assert!(!output.starts_with('_') && !output.ends_with('_') && !output.contains("__"));
        prop_assert!(output.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'));
        prop_assert_eq!(&output, &normalize_key(&output));
    }

    #[test]
    fn json_redaction_hides_forbidden_subtrees_without_changing_safe_scalars(
        secret in any::<String>(),
        count in any::<u32>(),
        key in "[a-z]{1,12}",
    ) {
        let redactor = CompiledRedactor::from_contract(&contract()).unwrap();
        let field = format!("{key}_access_token");
        let input = json!({ "rows": [{ (field.clone()): [{ "safe": secret }], "count": count }] });
        let output = redactor.redact_json(&input);
        prop_assert_eq!(&output["rows"][0][&field], REDACTED);
        prop_assert_eq!(&output["rows"][0]["count"], &json!(count));
        prop_assert_eq!(&redactor.redact_json(&output), &output);
    }
}
