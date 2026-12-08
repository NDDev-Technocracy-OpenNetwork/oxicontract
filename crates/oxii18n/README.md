# oxii18n

Compile one TOML ICU MessageFormat catalog into typed Rust, TypeScript, and Flutter ARB files. Built by [NDDev](https://nddev.ai).

```rust
use oxii18n::{MessageCatalog, ValidatorOptions};
use std::path::Path;

let catalog = MessageCatalog::from_toml(r#"
schema_version = 1
default_locale = "en"
locales = ["en", "de"]

[surfaces.web]
include_prefixes = ["cart."]

[[messages]]
key = "cart.total"
description = "Number of items in the cart"
[messages.translations]
en = "{count, plural, one {# item} other {# items}}"
de = "{count, plural, one {# Artikel} other {# Artikel}}"
"#)?;

let artifacts = catalog.compile(ValidatorOptions::default())?;
assert!(artifacts.files().contains_key(Path::new("messages.rs")));
assert!(artifacts.files().contains_key(Path::new("surfaces/web/flutter/app_de.arb")));
# Ok::<(), oxii18n::Error>(())
```

The catalog accepts well-formed BCP 47 tags and matches them case-insensitively. Use `[locale_meta.<tag>]` to add a display label and an explicit `ltr` or `rtl` direction. Translation entries can also be written directly under `[[messages]]` as locale-to-string fields. The default locale defines the expected placeholder names and ICU types for every translation. Named surfaces include the union of their exact keys and literal prefixes.

Use `MessageCatalog::json_schema()` to inspect the input shape. Validation also checks references, translation coverage, nested ICU arguments, and names shared by generated targets. Message keys use ASCII letters and digits with dot, hyphen, or underscore separators. The default validator rejects keys whose final segment ends in `password`. Set `ValidatorOptions::lint_secret_like_keys` to `false` to allow those keys.

## Generated files

- `messages.rs` exposes `Locale`, `MessageKey`, raw ICU lookup, and per-key formatting functions. Parameterized messages use named Rust parameter structs and require the `formatjs_icu_messageformat` crate. Literal messages return a static string. For tags that ICU cannot parse, parameter formatting uses the default locale's rules and keeps the selected translation.
- `i18next/messages_<tag>.json` contains flat ICU resources. Use `i18next-icu` and set `keySeparator: false`. `i18next/messages.d.ts` declares the locale and key unions, message parameters, and resource types.
- `flutter/app_<locale>.arb` contains Dart names, descriptions, and typed placeholders. In `l10n.yaml`, enable `use-escaping: true` and point `template-arb-file` to the default locale's ARB. Flutter's `gen-l10n` works with the locale and ICU subset supported by its SDK. Declare a base locale such as `zh` for each language that has Flutter script or region variants. The emitter adapts language, script, and region tags, cardinal plurals, selects, and common number and date formats. Rich tags become literal markup. ARB preserves source ICU when Flutter has no corresponding syntax, for example ordinal plurals, plural offsets, and unsupported formatting styles. Those messages require an ICU runtime with the corresponding feature.
- `surfaces/<name>/` contains the projected i18next JSON, declarations, and Flutter ARB files.

Write the artifact bytes beneath a dedicated output directory. Call `artifacts.check_directory(path)` in CI to find missing, stale, and unexpected files.

## License

Apache License, Version 2.0. See [LICENSE](https://github.com/NDDev-Technocracy-OpenNetwork/oxicontract/blob/dev/crates/oxii18n/LICENSE) and [NOTICE](https://github.com/NDDev-Technocracy-OpenNetwork/oxicontract/blob/dev/crates/oxii18n/NOTICE).
