//! Tests for the versioned privacy contract and compiled artifacts.

use oxipii::{
    CompiledRedactor, Error, OrderConstraint, PersonalDataContract, Relation, TelemetryAction,
};
use proptest::prelude::*;

fn contract() -> PersonalDataContract {
    PersonalDataContract::from_toml(include_str!("fixtures/personal-data.toml")).unwrap()
}

fn assert_invalid(contract: &PersonalDataContract, detail: &str) {
    let error = contract.validate().unwrap_err();
    assert!(matches!(error, Error::Invalid { .. }), "{error}");
    assert!(error.to_string().contains(detail), "{error}");
}

#[test]
fn compiles_complete_contract_and_validates_each_schema() {
    let mut contract = contract();
    contract
        .subject_kinds
        .insert("employee".into(), contract.subject_kinds["user"].clone());
    contract.fields[1]
        .matches
        .insert("employee".into(), "user_id = $user_id".into());

    let checked = contract.validate().unwrap();
    let plan = checked.to_erasure_plan();
    assert_eq!(
        plan.subjects["user"]
            .iter()
            .map(|step| step.field_id.as_str())
            .collect::<Vec<_>>(),
        ["attachments", "orders", "users", "identities"]
    );
    assert_eq!(plan.subjects["employee"].len(), 1);
    assert_eq!(plan.subjects["employee"][0].position, 1);
    assert_eq!(plan.retention_purges[0].field_id, "snapshots");
    assert!(plan.retention_purges[0].selector.is_none());
    assert_eq!(
        plan.subjects["user"][3].repoint["user_id"].placeholder,
        "former_user"
    );
    assert_eq!(
        plan.subjects["user"][3].repoint["user_id"].replaced_parameter,
        "user_id"
    );
    assert_eq!(
        plan.subjects["user"][1]
            .selector
            .as_ref()
            .unwrap()
            .parameters,
        ["tenant_id", "user_id"]
    );
    let export = checked.to_export_manifest();
    assert_eq!(export.fields[0].export_policy, "download");
    assert_eq!(
        export.fields[1].subjects["user"].parameters,
        ["tenant_id", "user_id"]
    );
    assert!(export.fields[4].subjects.is_empty());
    let rules = checked.to_redaction_rules();
    assert_eq!(
        rules.forbidden_key_tokens,
        ["email", "owner_id", "token", "user_id"]
    );
    assert_eq!(
        rules.fields[3].pseudonym_column.as_deref(),
        Some("public_id")
    );
    assert_eq!(rules.value_families[0].id, "bearer");

    let files = checked.compile().unwrap().with_schemas().unwrap();
    assert_eq!(
        files.files(),
        contract.compile().unwrap().with_schemas().unwrap().files()
    );
    assert_eq!(files.files().len(), 7);
    for name in ["erasure-plan", "export-manifest", "redaction-rules"] {
        let schema: serde_json::Value = serde_json::from_slice(
            &files.files()[std::path::Path::new(&format!("{name}.schema.json"))],
        )
        .unwrap();
        let artifact: serde_json::Value =
            serde_json::from_slice(&files.files()[std::path::Path::new(&format!("{name}.json"))])
                .unwrap();
        jsonschema::validate(&schema, &artifact).unwrap();
    }
    jsonschema::validate(
        &serde_json::to_value(PersonalDataContract::json_schema()).unwrap(),
        &serde_json::to_value(&contract).unwrap(),
    )
    .unwrap();
    let serialized = &files.files()[std::path::Path::new("redaction-rules.json")];
    let embedded_rules = serde_json::from_slice(serialized).unwrap();
    assert!(
        CompiledRedactor::from_rules(&embedded_rules)
            .unwrap()
            .is_forbidden_key("readerEmail")
    );
}

#[test]
fn drift_reports_missing_stale_and_extra_files() {
    let compiled = contract().compile().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("generated");
    assert_eq!(compiled.check_directory(&root).unwrap().missing.len(), 3);
    std::fs::create_dir(&root).unwrap();
    for (path, bytes) in compiled.files() {
        std::fs::write(root.join(path), bytes).unwrap();
    }
    assert!(compiled.check_directory(&root).unwrap().is_clean());
    std::fs::remove_file(root.join("erasure-plan.json")).unwrap();
    std::fs::write(root.join("redaction-rules.json"), "{}").unwrap();
    std::fs::write(root.join("extra.json"), "{}").unwrap();
    let report = compiled.check_directory(&root).unwrap();
    assert_eq!(
        report.missing,
        [std::path::PathBuf::from("erasure-plan.json")]
    );
    assert_eq!(
        report.stale,
        [std::path::PathBuf::from("redaction-rules.json")]
    );
    assert_eq!(report.unexpected, [std::path::PathBuf::from("extra.json")]);
}

#[test]
fn cycles_name_the_actual_cycle_and_exclude_downstream_fields() {
    let mut c = contract();
    c.relations.foreign_keys.extend([
        Relation {
            child: "public.users".into(),
            parent: "public.orders".into(),
        },
        Relation {
            child: "public.users".into(),
            parent: "public.identities".into(),
        },
    ]);
    let Error::Cycle { fields } = c.validate().unwrap_err() else {
        panic!("expected a cycle")
    };
    assert_eq!(fields, ["orders", "users", "orders"]);
}

#[test]
fn rejects_out_of_order_dependencies() {
    let mut c = contract();
    c.fields.swap(1, 2);
    assert!(matches!(c.validate(), Err(Error::Order {
        constraint: OrderConstraint::ForeignKey, before, after
    }) if before == "orders" && after == "users"));
    c.relations.logical_references = std::mem::take(&mut c.relations.foreign_keys);
    assert!(matches!(
        c.validate(),
        Err(Error::Order {
            constraint: OrderConstraint::LogicalReference,
            ..
        })
    ));

    let mut c = contract();
    c.fields.swap(0, 2);
    c.relations.foreign_keys.clear();
    assert!(matches!(c.validate(), Err(Error::Order {
        constraint: OrderConstraint::ObjectKey, before, after
    }) if before == "attachments" && after == "users"));

    c.fields[0].erasure_action = "null_immediately".into();
    c.fields[0].columns = vec!["profile_object_key".into()];
    assert!(matches!(
        c.validate(),
        Err(Error::Order {
            constraint: OrderConstraint::ObjectKey,
            ..
        })
    ));
}

#[test]
fn rejects_incompatible_row_actions_and_coupled_columns() {
    let mut c = contract();
    let mut part = c.fields[1].clone();
    part.id = "order_links".into();
    part.columns = vec!["user_id".into()];
    c.fields.insert(2, part);
    assert_invalid(&c, "coupled columns");
    c.fields[2].erasure_action = "null_immediately".into();
    assert_invalid(&c, "row-removing and row-keeping");
    c.fields[2].columns = vec!["employee_id".into()];
    c.relations
        .allow_mixed_row_actions
        .push("public.orders".into());
    c.validate().unwrap();
}

#[test]
fn rejects_repoint_read_after_write_and_distinct_column_collision() {
    let mut c = contract();
    let mut reader = c.fields[3].clone();
    reader.id = "identity_notes".into();
    reader.columns = vec!["notes".into()];
    reader.telemetry_action = TelemetryAction::Prohibit;
    reader.pseudonym_column = None;
    reader.repoint.clear();
    reader.erasure_action = "null_immediately".into();
    c.fields.insert(4, reader);
    assert!(matches!(c.validate(), Err(Error::Order {
        constraint: OrderConstraint::ReadBeforeRepoint, before, after
    }) if before == "identity_notes" && after == "identities"));
    c.fields.swap(3, 4);
    c.validate().unwrap();

    c.fields[4].repoint.insert("owner_id".into(), "user".into());
    assert_invalid(&c, "on_repoint_collision");
    c.fields[4].on_repoint_collision = Some("clear_owner".into());
    c.validate().unwrap();
    c.fields[4].repoint.insert("outside".into(), "user".into());
    assert_invalid(&c, "is outside columns");
}

#[test]
fn rejects_unbound_predicates_and_accepts_bounded_conditions() {
    let mut c = contract();
    for expression in [
        "1 = 1",
        "user_id IS NULL",
        "user_id = '$user_id'",
        "user_id = $user_id OR owner_id IS NULL",
        "user_id != $user_id",
        "user_id = $user_id; DELETE",
        "user_id = $user_id -- example",
    ] {
        *c.fields[2].matches.get_mut("user").unwrap() = expression.into();
        assert!(
            matches!(c.validate(), Err(Error::Invalid { .. })),
            "{expression:?}"
        );
    }
    *c.fields[2].matches.get_mut("user").unwrap() = "user_id = $unknown".into();
    assert_invalid(&c, "undeclared subject parameter");
    *c.fields[2].matches.get_mut("user").unwrap() =
        "(user_id = $user_id OR owner_id = $user_id) AND removed_at IS NOT NULL".into();
    c.validate().unwrap();

    c.fields[2].matches.clear();
    assert_invalid(&c, "positive retention_days");
    c.fields[2]
        .matches
        .insert("employee".into(), "user_id = $user_id".into());
    assert_invalid(&c, "undeclared subject kind");
}

#[test]
fn checks_identifiers_store_membership_regex_and_unknown_keys() {
    let mut c = contract();
    c.fields[0].store = "database".into();
    assert_invalid(&c, "requires an object store");
    c.fields[0].store = "attachments".into();
    c.fields[1].table = "other.orders".into();
    assert_invalid(&c, "schema outside");
    c.fields[1].table = "public.orders".into();
    c.fields[1].columns = vec!["id; select".into()];
    assert_invalid(&c, "invalid or duplicate column");
    c.fields[1].columns = vec!["order_id".into()];
    c.fields[1].id = c.fields[0].id.clone();
    assert_invalid(&c, "duplicate field ID");
    c.telemetry_boundary.value_families[0].pattern = "(".into();
    assert!(matches!(c.validate(), Err(Error::Regex { family, .. }) if family == "bearer"));
    let unknown = include_str!("fixtures/personal-data.toml").replace(
        "schema_version = 1",
        "schema_version = 1\nunknown_key = true",
    );
    assert!(matches!(
        PersonalDataContract::from_toml(&unknown),
        Err(Error::Toml(_))
    ));
}

#[test]
fn rejects_pseudonym_link_leaks_and_forbidden_pseudonyms() {
    let mut c = contract();
    c.telemetry_boundary
        .allowed_key_overrides
        .push("ownerId".into());
    assert_invalid(&c, "linking column \"owner_id\" must be forbidden");
    c.telemetry_boundary.allowed_key_overrides.pop();
    c.telemetry_boundary
        .forbidden_key_tokens
        .push("public_id".into());
    assert_invalid(&c, "must be decoupled and allowed");
    c.relations.pseudonym_references.clear();
    assert_invalid(&c, "needs a pseudonym reference");
}

proptest! {
    #[test]
    fn dag_validation_is_deterministic_and_verifies_the_declared_order(reverse in prop::collection::vec(any::<bool>(), 0..24)) {
        let mut c = contract();
        c.fields.clear();
        c.relations = Default::default();
        let base = contract().fields[1].clone();
        for (i, &flip) in reverse.iter().enumerate() {
            let mut first = base.clone();
            let mut second = base.clone();
            first.id = format!("child_{i}");
            first.table.clone_from(&first.id);
            second.id = format!("parent_{i}");
            second.table.clone_from(&second.id);
            c.relations.foreign_keys.push(Relation { child: first.table.clone(), parent: second.table.clone() });
            if flip {
                c.fields.extend([second, first]);
            } else {
                c.fields.extend([first, second]);
            }
        }
        c.stores[0].allowed_schemas = None;
        if let Some(first) = reverse.iter().position(|&flip| flip) {
            let error = c.validate().unwrap_err().to_string();
            prop_assert_eq!(error.as_str(), format!("field \"child_{first}\" must precede \"parent_{first}\" (foreign key)"));
            prop_assert_eq!(error, c.validate().unwrap_err().to_string());
        } else {
            prop_assert_eq!(c.compile().unwrap(), c.compile().unwrap());
        }
    }
}

#[test]
fn readme_contract_compiles() {
    let example = include_str!("../README.md")
        .split_once("```toml\n")
        .and_then(|(_, rest)| rest.split_once("\n```"))
        .map(|(source, _)| source)
        .unwrap();
    let contract = PersonalDataContract::from_toml(example).unwrap();
    let plan = contract.to_erasure_plan().unwrap();
    assert_eq!(plan.subjects["user"][0].table, "public.orders");
    assert_eq!(plan.subjects["user"][1].table, "public.users");
}
