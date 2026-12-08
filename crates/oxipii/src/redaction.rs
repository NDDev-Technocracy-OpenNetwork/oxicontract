use std::{collections::BTreeSet, sync::LazyLock};

use regex::{NoExpand, Regex};
use serde_json::Value;

use crate::{
    Error, IdentifierHeuristic, PersonalDataContract, RedactionRulesArtifact, TelemetryBoundary,
    ValueFamily, error::invalid,
};

/// Replacement for a value under a forbidden key.
pub const REDACTED: &str = "<redacted>";

/// Converts an ASCII key to lowercase underscore-separated words.
///
/// Separators include non-ASCII characters and punctuation. Camel case and
/// acronym boundaries are split, so `ReaderEMAILAddress` becomes `reader_email_address`.
#[must_use]
pub fn normalize_key(key: &str) -> String {
    let mut normalized = String::with_capacity(key.len());
    let mut bytes = key.bytes().peekable();
    let mut previous = 0u8;
    while let Some(byte) = bytes.next() {
        if byte.is_ascii_alphanumeric() {
            let word_boundary = !previous.is_ascii_alphanumeric()
                || (byte.is_ascii_uppercase()
                    && (previous.is_ascii_lowercase()
                        || previous.is_ascii_digit()
                        || (previous.is_ascii_uppercase()
                            && bytes.peek().is_some_and(u8::is_ascii_lowercase))));
            if word_boundary && !normalized.is_empty() {
                normalized.push('_');
            }
            normalized.push(char::from(byte.to_ascii_lowercase()));
        }
        previous = byte;
    }
    normalized
}

#[derive(Clone, Debug)]
pub(crate) struct KeyRules {
    pub(crate) tokens: BTreeSet<String>,
    pub(crate) subject_keys: BTreeSet<String>,
    pub(crate) overrides: BTreeSet<String>,
}

impl KeyRules {
    pub(crate) fn new(
        tokens: &[String],
        subjects: &[String],
        overrides: &[String],
    ) -> Result<Self, Error> {
        fn names(source: &[String]) -> Result<BTreeSet<String>, Error> {
            source
                .iter()
                .map(|key| {
                    let normalized = normalize_key(key);
                    if normalized.is_empty() {
                        return Err(invalid(
                            "telemetry_boundary",
                            format!("key {key:?} has no ASCII words"),
                        ));
                    }
                    Ok(normalized)
                })
                .collect()
        }
        Ok(Self {
            tokens: names(tokens)?,
            subject_keys: names(subjects)?,
            overrides: names(overrides)?,
        })
    }

    pub(crate) fn from_boundary(boundary: &TelemetryBoundary) -> Result<Self, Error> {
        Self::new(
            &boundary.forbidden_key_tokens,
            &boundary.forbidden_subject_keys,
            &boundary.allowed_key_overrides,
        )
    }

    pub(crate) fn forbidden(&self, key: &str) -> bool {
        let key = normalize_key(key);
        if self.subject_keys.contains(&key) {
            return true;
        }
        if self.overrides.contains(&key) {
            return false;
        }
        std::iter::once(key.as_str())
            .chain(key.match_indices('_').map(|(index, _)| &key[index + 1..]))
            .any(|suffix| {
                self.tokens.iter().any(|token| {
                    suffix
                        .strip_prefix(token)
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
                })
            })
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Pattern {
    regex: Regex,
    replacement: String,
}

pub(crate) fn compile_patterns(families: &[ValueFamily]) -> Result<Vec<Pattern>, Error> {
    let mut ids = BTreeSet::new();
    families
        .iter()
        .map(|family| {
            if family.id.trim().is_empty() || !ids.insert(&family.id) {
                return Err(invalid(
                    "telemetry_boundary",
                    format!("empty or duplicate value family ID {:?}", family.id),
                ));
            }
            let regex = Regex::new(&family.pattern).map_err(|source| Error::Regex {
                family: family.id.clone(),
                source,
            })?;
            Ok(Pattern {
                regex,
                replacement: family.replacement.clone(),
            })
        })
        .collect()
}

/// A reusable, immutable key and text redactor.
#[derive(Clone, Debug)]
pub struct CompiledRedactor {
    keys: KeyRules,
    patterns: Vec<Pattern>,
    identifier_patterns: IdentifierPatterns,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct IdentifierPatterns {
    email: Option<&'static Regex>,
    phone: Option<&'static Regex>,
}

static EMAIL: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b[a-z0-9.!#$%&'*+/=?^_{}|~-]+@[a-z0-9](?:[a-z0-9-]*[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]*[a-z0-9])?)*\.[a-z]{2,63}\b",
    )
});
static PHONE: LazyLock<Result<Regex, regex::Error>> =
    LazyLock::new(|| Regex::new(r"\+[1-9][0-9]{7,14}\b"));

impl IdentifierPatterns {
    pub(crate) fn compile(heuristic: IdentifierHeuristic) -> Result<Self, Error> {
        fn enabled_pattern(
            enabled: bool,
            family: &str,
            pattern: &'static LazyLock<Result<Regex, regex::Error>>,
        ) -> Result<Option<&'static Regex>, Error> {
            enabled
                .then(|| {
                    pattern.as_ref().map_err(|source| Error::Regex {
                        family: family.to_owned(),
                        source: source.clone(),
                    })
                })
                .transpose()
        }

        Ok(Self {
            email: enabled_pattern(heuristic.email, "email heuristic", &EMAIL)?,
            phone: enabled_pattern(heuristic.e164_phone, "E.164 phone heuristic", &PHONE)?,
        })
    }
}

impl CompiledRedactor {
    /// Builds a redactor from a validated personal-data contract.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [PersonalDataContract::validate].
    pub fn from_contract(contract: &PersonalDataContract) -> Result<Self, Error> {
        Ok(contract.validate()?.redactor())
    }

    /// Builds a redactor from versioned rules deserialized from a compiled artifact.
    ///
    /// # Errors
    ///
    /// Returns an error for an unsupported version, invalid key rule, or invalid regex.
    pub fn from_rules(rules: &RedactionRulesArtifact) -> Result<Self, Error> {
        if rules.schema_version != 1 {
            return Err(Error::SchemaVersion(rules.schema_version));
        }
        Ok(Self::new(
            KeyRules::new(
                &rules.forbidden_key_tokens,
                &rules.forbidden_subject_keys,
                &rules.allowed_key_overrides,
            )?,
            compile_patterns(&rules.value_families)?,
            IdentifierPatterns::compile(rules.identifier_heuristic)?,
        ))
    }

    pub(crate) fn new(
        keys: KeyRules,
        patterns: Vec<Pattern>,
        identifier_patterns: IdentifierPatterns,
    ) -> Self {
        Self {
            keys,
            patterns,
            identifier_patterns,
        }
    }

    /// Tests a key after normalizing it. Exact subject keys take precedence over overrides.
    #[must_use]
    pub fn is_forbidden_key(&self, key: &str) -> bool {
        self.keys.forbidden(key)
    }

    /// Applies value-family replacements in declaration order.
    ///
    /// Each replacement is literal. Identifier detection is available separately through
    /// [Self::contains_personal_identifier].
    #[must_use]
    pub fn scrub_text(&self, text: &str) -> String {
        self.patterns.iter().fold(text.to_owned(), |text, pattern| {
            match pattern
                .regex
                .replace_all(&text, NoExpand(&pattern.replacement))
            {
                std::borrow::Cow::Borrowed(_) => text,
                std::borrow::Cow::Owned(replaced) => replaced,
            }
        })
    }

    /// Detects configured common personal identifiers in text.
    ///
    /// Phone detection requires a leading plus and 8 to 15 digits. Ordinary ISBNs, years,
    /// UUIDs, and request IDs are outside these heuristics.
    #[must_use]
    pub fn contains_personal_identifier(&self, text: &str) -> bool {
        self.identifier_patterns
            .email
            .is_some_and(|pattern| pattern.is_match(text))
            || self.identifier_patterns.phone.is_some_and(|pattern| {
                pattern.find_iter(text).any(|phone| {
                    !text[..phone.start()]
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '+')
                        && !text.as_bytes()[phone.end()..]
                            .get(0..2)
                            .is_some_and(|suffix| suffix[0] == b'-' && suffix[1].is_ascii_digit())
                })
            })
    }

    /// Redacts forbidden object values and scrubs strings in objects and arrays.
    #[must_use]
    pub fn redact_json(&self, value: &Value) -> Value {
        match value {
            Value::Object(object) => Value::Object(
                object
                    .iter()
                    .map(|(key, value)| {
                        let value = if self.is_forbidden_key(key) {
                            Value::String(REDACTED.into())
                        } else {
                            self.redact_json(value)
                        };
                        (key.clone(), value)
                    })
                    .collect(),
            ),
            Value::Array(items) => {
                Value::Array(items.iter().map(|item| self.redact_json(item)).collect())
            }
            Value::String(text) => Value::String(self.scrub_text(text)),
            value => value.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_identifier_patterns_detect_email_and_e164() -> Result<(), Error> {
        let redactor = CompiledRedactor::new(
            KeyRules::new(&[], &[], &[])?,
            Vec::new(),
            IdentifierPatterns::compile(IdentifierHeuristic {
                email: true,
                e164_phone: true,
            })?,
        );

        assert!(redactor.contains_personal_identifier("mail: reader@example.org"));
        assert!(redactor.contains_personal_identifier("phone: +12025550123"));
        Ok(())
    }
}
