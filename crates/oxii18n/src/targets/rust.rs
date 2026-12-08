use std::fmt::Write;

use formatjs_icu_messageformat::{Locale as IcuLocale, MessageFormatElement};

use crate::{PlaceholderKind, ValidatedCatalog, names::title_case, validate::CheckedMessage};

impl ValidatedCatalog<'_> {
    /// Emits a standalone Rust module with typed message parameters and lookup functions.
    ///
    /// Add `formatjs_icu_messageformat` as a dependency when the module formats parameters.
    #[must_use]
    pub fn emit_rust_module(&self) -> String {
        let mut output =
            String::from("//! Generated from the message catalog.\n#![forbid(unsafe_code)]\n\n");

        output.push_str("/// A locale declared in the catalog.\n");
        output.push_str("#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]\npub enum Locale {\n");
        for (folded, locale) in &self.locales {
            let _ = writeln!(
                output,
                "    /// Locale {locale}.\n    {},",
                locale_variant(folded)
            );
        }
        output.push_str("}\n\nimpl Locale {\n");
        let _ = writeln!(
            output,
            "    /// The default locale declared in the catalog."
        );
        let _ = writeln!(
            output,
            "    pub const DEFAULT: Self = Self::{};\n",
            locale_variant(&self.default_locale)
        );
        output.push_str("    /// The original language tag.\n    #[must_use]\n");
        output.push_str("    pub const fn tag(self) -> &'static str {\n        match self {\n");
        for (folded, locale) in &self.locales {
            let _ = writeln!(
                output,
                "            Self::{} => {locale:?},",
                locale_variant(folded)
            );
        }
        output.push_str("        }\n    }\n");
        let format_locale = write_icu_locale(&mut output, self);
        output.push_str("}\n\n");

        output.push_str("/// A message declared in the catalog.\n");
        output.push_str(
            "#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]\npub enum MessageKey {\n",
        );
        for (key, message) in &self.messages {
            let _ = writeln!(
                output,
                "    /// Catalog key `{key}`.\n    {},",
                key_variant(message)
            );
        }
        output.push_str("}\n\n");

        output.push_str("/// Looks up the raw ICU template for a locale and key.\n#[must_use]\n");
        output
            .push_str("pub const fn template(locale: Locale, key: MessageKey) -> &'static str {\n");
        if self.messages.is_empty() {
            output.push_str("    let _ = locale;\n    match key {}\n}\n");
        } else {
            output.push_str("    match (locale, key) {\n");
            for message in self.messages.values() {
                let variant = key_variant(message);
                for (folded, translation) in &message.translations {
                    let locale = locale_variant(folded);
                    let source = translation.source;
                    let line =
                        format!("        (Locale::{locale}, MessageKey::{variant}) => {source:?},");
                    if line.chars().count() <= 100 {
                        let _ = writeln!(output, "{line}");
                    } else {
                        let _ = writeln!(
                            output,
                            "        (Locale::{locale}, MessageKey::{variant}) => {{\n            {source:?}\n        }}"
                        );
                    }
                }
            }
            output.push_str("    }\n}\n");
        }

        for (key, message) in &self.messages {
            write_formatter(&mut output, key, message, format_locale);
        }
        output
    }
}

fn write_icu_locale(output: &mut String, catalog: &ValidatedCatalog<'_>) -> &'static str {
    if catalog
        .messages
        .values()
        .all(|message| message.placeholders.is_empty())
    {
        return "tag";
    }

    let unsupported: Vec<_> = catalog
        .locales
        .iter()
        .filter(|(_, tag)| tag.parse::<IcuLocale>().is_err())
        .map(|(folded, _)| locale_variant(folded))
        .collect();
    if unsupported.is_empty() {
        return "tag";
    }

    let fallback = catalog.locales[&catalog.default_locale];
    let fallback = if fallback.parse::<IcuLocale>().is_ok() {
        fallback
    } else {
        "und"
    };
    output.push_str("\n    fn icu_tag(self) -> &'static str {\n        match self {\n");
    for variant in &unsupported {
        let _ = writeln!(output, "            Self::{variant} => {fallback:?},");
    }
    if unsupported.len() < catalog.locales.len() {
        output.push_str("            _ => self.tag(),\n");
    }
    output.push_str("        }\n    }\n");
    "icu_tag"
}

fn locale_variant(folded: &str) -> String {
    format!(
        "Tag{}",
        folded
            .split('-')
            .map(|part| {
                if part.as_bytes()[0].is_ascii_digit() {
                    // A subtag can have at most eight characters.
                    format!("Numbered{part}")
                } else {
                    title_case(part)
                }
            })
            .collect::<String>()
    )
}

fn key_variant(message: &CheckedMessage<'_>) -> String {
    format!("Key{}", title_case(&message.arb_key))
}

fn rust_suffix(name: &str) -> String {
    let mut identifier = String::new();
    for (index, character) in name.chars().enumerate() {
        if index != 0 && character.is_ascii_uppercase() {
            identifier.push('_');
        }
        identifier.push(character.to_ascii_lowercase());
    }
    identifier
}

fn parameter_identifier(name: &str) -> String {
    // The prefix avoids Rust's special identifiers. The source spelling remains in the ICU map.
    format!("arg_{name}")
}

fn rust_value(kind: PlaceholderKind) -> (&'static str, &'static str) {
    match kind {
        PlaceholderKind::Argument | PlaceholderKind::Select => ("&'a str", "from"),
        PlaceholderKind::Number => ("f64", "Number"),
        PlaceholderKind::Plural | PlaceholderKind::SelectOrdinal => ("i64", "Integer"),
        PlaceholderKind::Date | PlaceholderKind::Time => {
            ("formatjs_icu_messageformat::DateTimeValue", "DateTime")
        }
        PlaceholderKind::Tag => ("formatjs_icu_messageformat::TagFunction<String>", "Tag"),
    }
}

fn write_formatter(
    output: &mut String,
    key: &str,
    message: &CheckedMessage<'_>,
    format_locale: &str,
) {
    let suffix = rust_suffix(&message.arb_key);
    if message.placeholders.is_empty() {
        let _ = writeln!(
            output,
            "\n/// Formats `{key}` without allocating.\n#[must_use]\npub const fn format_{suffix}(locale: Locale) -> &'static str {{"
        );
        output.push_str("    match locale {\n");
        for (folded, translation) in &message.translations {
            let text: String = translation
                .format
                .get_ast()
                .iter()
                .filter_map(|node| {
                    if let MessageFormatElement::Literal(literal) = node {
                        Some(literal.value.as_str())
                    } else {
                        None
                    }
                })
                .collect();
            let _ = writeln!(
                output,
                "        Locale::{} => {text:?},",
                locale_variant(folded)
            );
        }
        output.push_str("    }\n}\n");
        return;
    }

    let params = format!("{}Params", key_variant(message));
    let borrows = message
        .placeholders
        .values()
        .any(|kind| matches!(kind, PlaceholderKind::Argument | PlaceholderKind::Select));
    let (definition_lifetime, argument_lifetime) =
        if borrows { ("<'a>", "<'_>") } else { ("", "") };
    let _ = writeln!(
        output,
        "\n/// Parameters for `{key}`.\n#[allow(non_snake_case)]\npub struct {params}{definition_lifetime} {{"
    );
    for (name, kind) in &message.placeholders {
        let (ty, _) = rust_value(*kind);
        let _ = writeln!(
            output,
            "    /// Value for ICU placeholder `{name}`.\n    pub {}: {ty},",
            parameter_identifier(name)
        );
    }

    let variant = key_variant(message);
    output.push_str("}\n\n");
    let _ = writeln!(
        output,
        "/// Formats `{key}` with the selected locale.\n///\n/// # Errors\n///\n/// Returns a formatting error for invalid values or locale data."
    );
    let _ = writeln!(
        output,
        "pub fn format_{suffix}(\n    locale: Locale,\n    params: {params}{argument_lifetime},\n) -> formatjs_icu_messageformat::Result<String> {{"
    );
    output.push_str("    use formatjs_icu_messageformat::{IcuMessageFormat, Value, Values};\n\n");
    output.push_str("    let values: Values = Values::from([\n");
    for (name, kind) in &message.placeholders {
        let (_, value) = rust_value(*kind);
        let parameter = parameter_identifier(name);
        let line = format!("        ({name:?}.to_owned(), Value::{value}(params.{parameter})),");
        if line.chars().count() <= 100 {
            let _ = writeln!(output, "{line}");
        } else {
            let _ = writeln!(
                output,
                "        (\n            {name:?}.to_owned(),\n            Value::{value}(params.{parameter}),\n        ),"
            );
        }
    }
    output.push_str("    ]);\n");
    let _ = writeln!(
        output,
        "    IcuMessageFormat::try_new(template(locale, MessageKey::{variant}))?"
    );
    let _ = writeln!(
        output,
        "        .format_to_string(locale.{format_locale}(), &values)\n}}"
    );
}
