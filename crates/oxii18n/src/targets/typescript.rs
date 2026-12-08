use std::{collections::BTreeMap, fmt::Write};

use crate::{ArtifactSet, Error, PlaceholderKind, ValidatedCatalog, validate::CheckedMessage};

use super::json_bytes;

impl ValidatedCatalog<'_> {
    /// Emits flat i18next ICU resources for every locale and named projection.
    ///
    /// Configure i18next with `keySeparator: false` to look up keys with dots.
    ///
    /// # Errors
    ///
    /// Returns [Error::Json] if a resource cannot be serialized.
    pub fn emit_i18next_json(&self) -> Result<ArtifactSet, Error> {
        let mut files = ArtifactSet::new();
        for (prefix, surface) in self.projections() {
            let messages = self.projected_messages(surface);
            for (folded, locale) in &self.locales {
                let resource: BTreeMap<_, _> = messages
                    .iter()
                    .map(|(&key, message)| (key, message.translations[folded].source))
                    .collect();
                let path = prefix
                    .join("i18next")
                    .join(format!("messages_{locale}.json"));
                files.insert(path, json_bytes(&resource)?);
            }
        }
        Ok(files)
    }

    /// Emits TypeScript declarations for the full catalog and each named projection.
    #[must_use]
    pub fn emit_typescript_dts(&self) -> ArtifactSet {
        self.projections()
            .map(|(prefix, surface)| {
                let declarations = declarations(
                    self.locales.values().copied(),
                    &self.projected_messages(surface),
                );
                (
                    prefix.join("i18next/messages.d.ts"),
                    declarations.into_bytes(),
                )
            })
            .collect()
    }
}

fn declarations<'a>(
    locales: impl Iterator<Item = &'a str>,
    messages: &BTreeMap<&str, &CheckedMessage<'_>>,
) -> String {
    // Validated locales, keys, and placeholder names need no string escaping.
    let mut output = String::from("// Generated from the message catalog.\n");
    write_union(&mut output, "Locale", locales);
    write_union(&mut output, "MessageKey", messages.keys().copied());
    output.push_str("\nexport interface MessageParams {\n");
    for (&key, message) in messages {
        if message.placeholders.is_empty() {
            let _ = writeln!(output, "  readonly \"{key}\": Record<string, never>;");
            continue;
        }
        let _ = writeln!(output, "  readonly \"{key}\": {{");
        for (name, kind) in &message.placeholders {
            let _ = writeln!(output, "    readonly \"{name}\": {};", ts_type(*kind));
        }
        output.push_str("  };\n");
    }
    output.push_str(
        "}\n\nexport type MessageResource = Readonly<Record<MessageKey, string>>;\n\
         export type Resources = Readonly<Record<Locale, MessageResource>>;\n",
    );
    output
}

fn write_union<'a>(output: &mut String, name: &str, values: impl Iterator<Item = &'a str>) {
    let mut values = values.peekable();
    if values.peek().is_none() {
        let _ = writeln!(output, "export type {name} = never;");
        return;
    }
    let _ = writeln!(output, "export type {name} =");
    while let Some(value) = values.next() {
        let suffix = if values.peek().is_none() { ";" } else { "" };
        let _ = writeln!(output, "  | \"{value}\"{suffix}");
    }
}

fn ts_type(kind: PlaceholderKind) -> &'static str {
    match kind {
        PlaceholderKind::Argument | PlaceholderKind::Select => "string",
        PlaceholderKind::Number | PlaceholderKind::Plural | PlaceholderKind::SelectOrdinal => {
            "number"
        }
        PlaceholderKind::Date | PlaceholderKind::Time => "Date",
        PlaceholderKind::Tag => "(children: string) => string",
    }
}
