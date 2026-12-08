use std::{collections::BTreeMap, fmt::Write};

use formatjs_icu_messageformat::{MessageFormatElement, PluralType};
use serde_json::{Value, json};

use crate::{ArtifactSet, Error, PlaceholderKind, ValidatedCatalog, names::title_case};

use super::json_bytes;

impl ValidatedCatalog<'_> {
    /// Emits Flutter ARB resources for each locale and named projection.
    ///
    /// Enable `use-escaping` in `l10n.yaml`. For ICU features without a Flutter spelling,
    /// the ARB preserves the source message for use by another ICU runtime.
    ///
    /// # Errors
    ///
    /// Returns [Error::Json] if a resource cannot be serialized.
    pub fn emit_flutter_arb(&self) -> Result<ArtifactSet, Error> {
        let mut files = ArtifactSet::new();
        for (prefix, surface) in self.projections() {
            let messages = self.projected_messages(surface);
            for (folded, locale) in &self.locales {
                let tag = flutter_tag(locale);
                let mut resource = BTreeMap::from([("@@locale".to_owned(), json!(tag))]);
                for message in messages.values() {
                    let translation = &message.translations[folded];
                    let mut placeholders: BTreeMap<_, _> = message
                        .placeholders
                        .iter()
                        .map(|(name, &kind)| (name.clone(), json!({ "type": dart_type(kind) })))
                        .collect();

                    let mut output = String::new();
                    if render(
                        &mut output,
                        translation.format.get_ast(),
                        None,
                        &mut placeholders,
                    )
                    .is_none()
                    {
                        output = translation.source.to_owned();
                        for value in placeholders.values_mut() {
                            value
                                .as_object_mut()
                                .expect("placeholder metadata is an object")
                                .remove("format");
                            value
                                .as_object_mut()
                                .expect("placeholder metadata is an object")
                                .remove("optionalParameters");
                        }
                    } else {
                        // Flutter accepts markup as literal text and has no rich-text callbacks.
                        for (name, kind) in &message.placeholders {
                            if *kind == PlaceholderKind::Tag {
                                placeholders.remove(name);
                            }
                        }
                    }

                    let mut metadata = BTreeMap::from([("placeholders", json!(placeholders))]);
                    if let Some(description) = message.description {
                        metadata.insert("description", json!(description));
                    }
                    resource.insert(message.arb_key.clone(), json!(output));
                    resource.insert(format!("@{}", message.arb_key), json!(metadata));
                }
                let path = prefix.join("flutter").join(format!("app_{tag}.arb"));
                files.insert(path, json_bytes(&resource)?);
            }
        }
        Ok(files)
    }
}

fn flutter_tag(locale: &str) -> String {
    let mut parts = locale.split('-').peekable();
    let language = parts.next().unwrap_or_default().to_ascii_lowercase();
    if !(2..=3).contains(&language.len()) {
        return locale.to_owned();
    }
    let script = parts
        .next_if(|part| part.len() == 4 && part.bytes().all(|byte| byte.is_ascii_alphabetic()));
    let region = parts.next_if(|part| {
        (part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_alphabetic()))
            || (part.len() == 3 && part.bytes().all(|byte| byte.is_ascii_digit()))
    });

    if parts.next().is_some() {
        return locale.to_owned();
    }

    let mut tag = language;
    if let Some(script) = script {
        tag.push('_');
        tag.push_str(&title_case(&script.to_ascii_lowercase()));
    }
    if let Some(region) = region {
        tag.push('_');
        tag.push_str(&region.to_ascii_uppercase());
    }
    tag
}

fn dart_type(kind: PlaceholderKind) -> &'static str {
    match kind {
        PlaceholderKind::Argument | PlaceholderKind::Select | PlaceholderKind::Tag => "String",
        PlaceholderKind::Plural | PlaceholderKind::SelectOrdinal => "int",
        PlaceholderKind::Number => "num",
        PlaceholderKind::Date | PlaceholderKind::Time => "DateTime",
    }
}

fn render(
    output: &mut String,
    nodes: &[MessageFormatElement],
    plural: Option<&str>,
    placeholders: &mut BTreeMap<String, Value>,
) -> Option<()> {
    use MessageFormatElement as Node;

    for node in nodes {
        match node {
            Node::Literal(node) => {
                let mut literal = node.value.chars().peekable();
                while let Some(character) = literal.next() {
                    match character {
                        '\'' => output.push_str("''"),
                        '{' | '}' => {
                            output.push('\'');
                            output.push(character);
                            while let Some(&next) = literal.peek() {
                                if next == '\'' {
                                    break;
                                }
                                output.push(next);
                                literal.next();
                            }
                            output.push('\'');
                        }
                        _ => output.push(character),
                    }
                }
            }
            Node::Pound(_) => write!(output, "{{{}}}", plural?).unwrap(),
            Node::Argument(node) => write!(output, "{{{}}}", node.value).unwrap(),
            Node::Number(node) => {
                let metadata = match node
                    .style
                    .as_ref()
                    .and_then(|style| serde_json::to_value(style).ok())
                {
                    None => json!({ "type": "num", "format": "decimalPattern" }),
                    Some(Value::String(style)) => match style.as_str() {
                        "integer" => json!({
                            "type": "num", "format": "decimalPatternDigits",
                            "optionalParameters": { "decimalDigits": 0 }
                        }),
                        "percent" => json!({ "type": "num", "format": "percentPattern" }),
                        "currency" => json!({ "type": "num", "format": "currency" }),
                        _ => return None,
                    },
                    _ => return None,
                };
                let existing = placeholders.get_mut(&node.value)?;
                if existing.get("format").is_some() && *existing != metadata {
                    return None;
                }
                *existing = metadata;
                write!(output, "{{{}}}", node.value).unwrap();
            }
            Node::Date(node) => {
                let style = node
                    .style
                    .as_ref()
                    .map(serde_json::to_value)
                    .transpose()
                    .ok()?;
                let format = match style.as_ref().and_then(Value::as_str) {
                    None if style.is_none() => "yMd",
                    Some("short") => "yMd",
                    Some("medium") => "yMMMd",
                    Some("long") => "yMMMMd",
                    Some("full") => "yMMMMEEEEd",
                    _ => return None,
                };
                write!(output, "{{{}, date, ::{format}}}", node.value).unwrap();
            }
            Node::Time(node) => {
                let style = node
                    .style
                    .as_ref()
                    .map(serde_json::to_value)
                    .transpose()
                    .ok()?;
                let format = match style.as_ref().and_then(Value::as_str) {
                    None if style.is_none() => "jms",
                    Some("short") => "jm",
                    Some("medium") => "jms",
                    Some("long" | "full") => "jmsz",
                    _ => return None,
                };
                write!(output, "{{{}, time, ::{format}}}", node.value).unwrap();
            }
            Node::Select(node) => {
                write!(output, "{{{}, select,", node.value).unwrap();
                for (name, option) in node.options.iter().filter(|(name, _)| *name != "other") {
                    if !name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                    {
                        return None;
                    }
                    write!(output, " {name} {{").unwrap();
                    render(output, &option.value, None, placeholders)?;
                    output.push('}');
                }
                output.push_str(" other {");
                render(
                    output,
                    &node.options.get("other")?.value,
                    None,
                    placeholders,
                )?;
                output.push_str("}}");
            }
            Node::Plural(node) => {
                if node.plural_type != PluralType::Cardinal || node.offset != 0 {
                    return None;
                }
                write!(output, "{{{}, plural,", node.value).unwrap();
                for (rule, option) in &node.options {
                    let rule = rule.as_str();
                    if rule.starts_with('=') && !matches!(rule, "=0" | "=1" | "=2") {
                        return None;
                    }
                    write!(output, " {rule} {{").unwrap();
                    render(output, &option.value, Some(&node.value), placeholders)?;
                    output.push('}');
                }
                output.push('}');
            }
            Node::Tag(node) => {
                write!(output, "<{}>", node.value).unwrap();
                render(output, &node.children, plural, placeholders)?;
                write!(output, "</{}>", node.value).unwrap();
            }
        }
    }

    Some(())
}
