# oxicontract

Compile checked-in application contracts into portable artifacts. Built by [NDDev](https://nddev.ai).

## Quickstart

Install with `cargo install oxicontract --locked`, or use `cargo run --locked -p oxicontract --` from the source workspace.

Save this as oxicontract.toml alongside your message catalog and personal-data contract.

~~~toml
schema_version = 1

[i18n]
catalog = "messages.toml"
output_dir = "generated/i18n"

[pii]
contract = "personal-data.toml"
output_dir = "generated/pii"
emit_schemas = true
~~~

See the [message catalog](https://docs.rs/oxii18n) and [personal-data contract](https://docs.rs/oxipii) formats for sample inputs. Either section can be omitted.

~~~sh
oxicontract generate
oxicontract check
oxicontract check-projection --artifact generated/i18n/flutter --consumer apps/mobile/lib/l10n
oxicontract bundle
oxicontract verify-bundle --directory dist/release
(cd dist/release && sha256sum --check SHA256SUMS)
~~~

The projection command checks files already copied to the consumer. Pass the actual generated directory for your project. Commit the manifest and its sources before bundling. For an exported source tree, supply the corresponding Git commit using --source-commit.

| Command | Behavior |
| --- | --- |
| generate | Compile the inputs and write their artifacts. |
| check | Report missing, stale, and unexpected generated files. |
| check-projection | Compare files or directories from the compiled snapshot with offline consumers. |
| bundle | Write contracts.tar.gz, release.json, and SHA256SUMS. |
| verify-bundle | Verify both release checksums, archive structure, and all member digests. |
| schema | Print the workspace JSON Schema. Select another schema with --kind. |
| i18n validate SOURCE, pii validate SOURCE | Validate an individual TOML contract. |
| i18n compile SOURCE --out DIR, pii compile SOURCE --out DIR | Compile one contract without a manifest. |

Manifest-based commands accept --root and --config. Manifest paths are POSIX paths relative to the workspace root. i18n.lint_secret_like_keys defaults to true. pii.emit_schemas defaults to false. Output directories for i18n and PII are dedicated to their generated artifacts. Remove unexpected files reported by check.

Repeat --artifact and --consumer in corresponding order to check multiple projections. Relative consumer paths start at the workspace root. JSON and ARB compare by value. TOML consumers can add table keys when all projected values still match. Other files compare byte for byte. Projected directories require the same file membership.

## Custom artifacts

A custom artifact accepts a JSON or TOML source and can validate it against a JSON Schema. Schema references must resolve offline. The default format is json. canonical-json produces RFC 8785 JSON. passthrough validates the document and emits its original bytes. Without output, the path is generated/custom/ID.json or the original extension for passthrough. An explicit output is checked by file, so it can live alongside hand-written files.

~~~toml
[[custom_artifacts]]
id = "shipping"
source = "contracts/shipping.toml"
schema = "contracts/shipping.schema.json"
output = "generated/shipping.json"
format = "canonical-json"

[bundle]
output_dir = "dist/release"
include_sources = ["contracts/README.md"]
~~~

A release contains the manifest, declared inputs and schemas, extra source files, and freshly compiled artifacts. Git checks the bundled source files for modifications unless --allow-dirty is set. For byte-identical releases, use the same input bytes and source commit. SHA256SUMS verifies integrity. To pin the expected revision, pass --source-commit to verify-bundle.

## Rust API

~~~rust
let manifest = oxicontract::Config::from_toml("schema_version = 1")?;
let schema = oxicontract::Config::json_schema();
assert_eq!(schema.as_value()["properties"]["schema_version"]["minimum"], 1);
# let _ = manifest;
# Ok::<(), oxicontract::Error>(())
~~~

## License

Apache License, Version 2.0. See [LICENSE](https://github.com/NDDev-Technocracy-OpenNetwork/oxicontract/blob/main/LICENSE) and [NOTICE](https://github.com/NDDev-Technocracy-OpenNetwork/oxicontract/blob/main/NOTICE).
When redistributing or building upon this work, please credit NDDev and link back to <https://github.com/NDDev-Technocracy-OpenNetwork/oxicontract>.
