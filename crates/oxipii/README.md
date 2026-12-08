# oxipii

Define personal-data handling in one TOML file. Compile it into an ordered erasure plan,
a data subject access request (DSAR) export manifest, and runtime redaction rules.
Built by [NDDev](https://nddev.ai).

## Define a contract

This contract removes order records before the user they reference. It restricts tables
to the declared schema and scrubs email from telemetry keys and text.

```toml
schema_version = 1
jurisdiction = "EU"
legal_framework = "GDPR"
residency = "EU"

[[stores]]
id = "database"
kind = "relational"
allowed_schemas = ["public"]

[subject_kinds.user]
placeholder = "former_user"
own_identifier_param = "user_id"
parameters = [{ name = "user_id", description = "ID of the requesting user" }]

[relations]
foreign_keys = [{ child = "public.orders", parent = "public.users" }]

[telemetry_boundary]
forbidden_key_tokens = ["email", "token"]
forbidden_subject_keys = ["user"]

[[telemetry_boundary.value_families]]
id = "email"
pattern = '(?i)\b[a-z0-9.+_-]+@[a-z0-9.-]+\.[a-z]{2,}\b'
replacement = "<email>"

[[fields]]
id = "orders"
store = "database"
table = "public.orders"
columns = ["user_id", "order_id"]
match = { user = "user_id = $user_id" }
pii_class = "transaction"
legal_basis = "contract"
residency = "EU"
retention_days = 0
erasure_action = "delete_row"
export_policy = "include"
telemetry_action = "redact"

[[fields]]
id = "users"
store = "database"
table = "public.users"
columns = ["user_id", "email"]
match = { user = "user_id = $user_id" }
pii_class = "identity"
legal_basis = "contract"
residency = "EU"
retention_days = 0
erasure_action = "delete_row"
export_policy = "include"
telemetry_action = "prohibit"
```

Each field names its store, target table or collection, columns, and action. Use
canonical lowercase names for identifiers and optionally qualify a table with its
schema. Physical or logical relationships order the relevant child table's fields
before the parent table's fields. Tables referenced by a relation must have declared
fields. Object steps sharing a source table precede relational row removals and
updates to object-key columns.

Predicates support column comparisons to `$parameters` and `IS [NOT] NULL`, combined
with `AND`, `OR`, or parentheses. Every branch must constrain a column by equality to
a declared parameter. Literal values and arbitrary SQL are outside the predicate
grammar. A field without a subject selector requires positive retention and goes into
the retention purge list. A repoint target can supply a placeholder and replacement
parameter, default to the active subject's settings, or name that subject directly.
A collision handler is required when repointing a declared distinct column pair to
the same placeholder.

## Compile and check files

```rust
use oxipii::{CompiledRedactor, PersonalDataContract};
use serde_json::json;

# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let source = r#"schema_version = 1
# jurisdiction = "EU"
# legal_framework = "GDPR"
# residency = "EU"
# stores = []
# fields = []
# [telemetry_boundary]
# forbidden_key_tokens = ["email"]
# "#;
# let contract = PersonalDataContract::from_toml(source)?;
# // In an application, read the version-controlled file instead.
# /*
let source = std::fs::read_to_string("personal-data.toml")?;
let contract = PersonalDataContract::from_toml(&source)?;
# */
let artifacts = contract.compile()?.with_schemas()?;
assert!(artifacts.files().contains_key(std::path::Path::new("erasure-plan.json")));

let redactor = CompiledRedactor::from_contract(&contract)?;
let payload = json!({"readerEmail": "reader@example.org", "request_id": "req-42"});
assert_eq!(
    redactor.redact_json(&payload),
    json!({"readerEmail": "<redacted>", "request_id": "req-42"})
);
# Ok(())
# }
```

Save the files by their relative paths from `files()`, then call `check_directory()`
in CI to detect missing, stale, or unexpected files. To use redaction without loading
TOML at runtime, deserialize `redaction-rules.json` into `RedactionRulesArtifact` and
pass it to `CompiledRedactor::from_rules`.

## Redact tracing output

Enable the `tracing` feature to integrate with `tracing-subscriber`. Set
`RedactingJsonFormat` as the event formatter and its `span_fields()` as the field
formatter. JSON events include level, target, message, event fields, and span fields.
For existing text formatters, `RedactingMakeWriter` applies regex rules to each
complete line and to the final partial line on flush or drop.

## Scope and limits

The compiler checks declared dependencies and keeps the written order. The application
owns authorization, subject values, parameter binding and dialect-specific quoting,
action execution, collision handlers, retention scheduling, and the accuracy of the
store and relationship inventory. Apply the field-level telemetry policy before
logging. Revisit that inventory when tables or object keys change.

The redactor applies declared key and value rules. Use its identifier heuristic as a
signal for common email and E.164 phone formats. Add value families for the formats your
applications emit. Logs can still contain personal data when an allowed field carries
a value outside the configured patterns, or when another sink receives the original
event. The text writer matches within a line between flushes. For structured JSON,
redact before serialization. In tracing, debug-rendered values are treated as text.

## License

Apache License, Version 2.0. See the repository's [LICENSE](https://github.com/NDDev-Technocracy-OpenNetwork/oxicontract/blob/main/LICENSE)
and [NOTICE](https://github.com/NDDev-Technocracy-OpenNetwork/oxicontract/blob/main/NOTICE).
When redistributing or building upon this work, please credit NDDev and link back to
[the oxicontract repository](https://github.com/NDDev-Technocracy-OpenNetwork/oxicontract).
