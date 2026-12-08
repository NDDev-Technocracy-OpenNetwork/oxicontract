# oxicontract

Compile application contracts into portable artifacts from version-controlled TOML. Built by [NDDev](https://nddev.ai).

| Crate | Purpose | Status |
| --- | --- | --- |
| [oxii18n](crates/oxii18n) | Compile ICU MessageFormat catalogs for Rust, TypeScript, and Flutter. | v0.1 |
| [oxipii](crates/oxipii) | Compile privacy contracts for erasure, data export, and log redaction. | v0.1 |
| [oxicontract](crates/oxicontract) | Generate, check, and bundle contract artifacts from one CLI. | v0.1 |

## Quickstart

From the repository root, use the example workspace with both contracts.

~~~sh
cargo build --locked -p oxicontract
work=$(mktemp -d)
cp crates/oxicontract/examples/data/*.toml "$work/"
target/debug/oxicontract generate --root "$work"
target/debug/oxicontract check --root "$work"
cp -r "$work/generated/i18n/flutter" "$work/consumer"
target/debug/oxicontract check-projection --root "$work" \
    --artifact generated/i18n/flutter --consumer consumer
target/debug/oxicontract bundle --root "$work" --source-commit "$(git rev-parse HEAD)"
target/debug/oxicontract verify-bundle --directory "$work/dist/release"
~~~

Use generate and check to keep committed outputs current. Use check-projection to compare offline consumer files and directories, and bundle and verify-bundle to build and verify releases. Use schema to print a JSON Schema, or i18n and pii to work with a single input. The [CLI reference](crates/oxicontract/README.md) covers manifests, custom artifacts, and command options.

Run just setup to fetch locked dependencies and advisory databases, then run just verify to check, test, build, document, and package the workspace.

## License

Apache License, Version 2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
When redistributing or building upon this work, please credit NDDev and link back to https://github.com/NDDev-Technocracy-OpenNetwork/oxicontract.
