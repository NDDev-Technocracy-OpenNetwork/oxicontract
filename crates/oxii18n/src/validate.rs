use std::collections::{BTreeMap, BTreeSet};

use formatjs_icu_messageformat::{IcuMessageFormat, MessageFormatElement, PluralType};

use crate::{
    Error, MessageCatalog, MessageError,
    names::{arb_key, dart_parameter, dart_reserved, surface_name, valid_locale},
};

/// Rules that can be tuned for a particular consumer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ValidatorOptions {
    /// Reject keys whose final segment ends in `password`, ignoring ASCII case.
    pub lint_secret_like_keys: bool,
}

impl Default for ValidatorOptions {
    fn default() -> Self {
        Self {
            lint_secret_like_keys: true,
        }
    }
}

/// The ICU node type associated with a placeholder.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlaceholderKind {
    /// Plain string interpolation.
    Argument,
    /// Locale-aware number formatting.
    Number,
    /// Locale-aware date formatting.
    Date,
    /// Locale-aware time formatting.
    Time,
    /// String selector.
    Select,
    /// Cardinal plural selector.
    Plural,
    /// Ordinal plural selector.
    SelectOrdinal,
    /// Rich-text tag.
    Tag,
}

/// A catalog with consistent locale coverage and ICU types, ready for code generation.
pub struct ValidatedCatalog<'a> {
    pub(crate) catalog: &'a MessageCatalog,
    pub(crate) locales: BTreeMap<String, &'a str>,
    pub(crate) default_locale: String,
    pub(crate) messages: BTreeMap<&'a str, CheckedMessage<'a>>,
}

impl ValidatedCatalog<'_> {
    /// Returns the inferred names and kinds for a message, sorted by placeholder name.
    #[must_use]
    pub fn placeholders(&self, key: &str) -> Option<&BTreeMap<String, PlaceholderKind>> {
        self.messages.get(key).map(|message| &message.placeholders)
    }
}

pub(crate) struct CheckedMessage<'a> {
    pub(crate) description: Option<&'a str>,
    pub(crate) arb_key: String,
    pub(crate) placeholders: BTreeMap<String, PlaceholderKind>,
    pub(crate) translations: BTreeMap<String, Translation<'a>>,
}

pub(crate) struct Translation<'a> {
    pub(crate) source: &'a str,
    pub(crate) format: IcuMessageFormat,
}

pub(crate) fn validate(
    catalog: &MessageCatalog,
    options: ValidatorOptions,
) -> Result<ValidatedCatalog<'_>, Error> {
    if catalog.schema_version != 1 {
        return Err(Error::SchemaVersion(catalog.schema_version));
    }

    let mut locales = BTreeMap::new();
    if catalog.locales.is_empty() {
        return Err(Error::EmptyLocales);
    }
    for locale in &catalog.locales {
        if !valid_locale(locale) {
            return Err(Error::InvalidLocale(locale.clone()));
        }
        if locales
            .insert(locale.to_ascii_lowercase(), locale.as_str())
            .is_some()
        {
            return Err(Error::DuplicateLocale(locale.clone()));
        }
    }
    let default_locale = catalog.default_locale.to_ascii_lowercase();
    if !locales.contains_key(&default_locale) {
        return Err(Error::MissingDefaultLocale(catalog.default_locale.clone()));
    }

    let mut metadata_locales = BTreeSet::new();
    for locale in catalog.locale_meta.keys() {
        let folded = locale.to_ascii_lowercase();
        if !locales.contains_key(&folded) {
            return Err(Error::UndeclaredLocaleMeta(locale.clone()));
        }
        if !metadata_locales.insert(folded) {
            return Err(Error::DuplicateLocale(locale.clone()));
        }
    }

    let mut messages = BTreeMap::new();
    let mut arb_keys = BTreeMap::new();
    let mut sorted: Vec<_> = catalog.messages.iter().collect();
    sorted.sort_unstable_by(|left, right| left.key.cmp(&right.key));
    for message in sorted {
        let key = message.key.as_str();
        if messages.contains_key(key) {
            return Err(Error::DuplicateKey(key.to_owned()));
        }
        let identifier = arb_key(key).ok_or_else(|| Error::InvalidKey(key.to_owned()))?;
        if options.lint_secret_like_keys
            && key
                .rsplit(['.', '-', '_'])
                .next()
                .is_some_and(|part| part.to_ascii_lowercase().ends_with("password"))
        {
            return Err(Error::SecretLikeKey(key.to_owned()));
        }
        if dart_reserved(&identifier) {
            return Err(Error::ReservedArbKey {
                key: key.to_owned(),
                identifier,
            });
        }
        if let Some(first) = arb_keys.insert(identifier.clone(), key) {
            return Err(Error::ArbCollision {
                first: first.to_owned(),
                second: key.to_owned(),
                identifier,
            });
        }

        let mut translations = BTreeMap::new();
        let mut signatures = BTreeMap::new();
        for (locale, source) in &message.translations {
            let folded = locale.to_ascii_lowercase();
            if !locales.contains_key(&folded) {
                return Err(translation_error(key, locale, MessageError::Undeclared));
            }
            if translations.contains_key(&folded) {
                return Err(translation_error(key, locale, MessageError::Duplicate));
            }
            let (format, signature) =
                parse(source).map_err(|error| translation_error(key, locale, error))?;
            translations.insert(folded.clone(), Translation { source, format });
            signatures.insert(folded, signature);
        }

        let Some(placeholders) = signatures.remove(&default_locale) else {
            return Err(translation_error(
                key,
                locales[&default_locale],
                MessageError::Missing,
            ));
        };
        for (folded, locale) in &locales {
            if folded == &default_locale {
                continue;
            }
            let actual = signatures
                .get(folded)
                .ok_or_else(|| translation_error(key, locale, MessageError::Missing))?;
            compare(&placeholders, actual)
                .map_err(|error| translation_error(key, locale, error))?;
        }

        messages.insert(
            key,
            CheckedMessage {
                description: message.description.as_deref(),
                arb_key: identifier,
                placeholders,
                translations,
            },
        );
    }

    for (name, surface) in &catalog.surfaces {
        if !surface_name(name) {
            return Err(Error::InvalidSurface(name.clone()));
        }
        if surface.include_keys.is_empty() && surface.include_prefixes.is_empty() {
            return Err(Error::EmptySurface(name.clone()));
        }
        for key in &surface.include_keys {
            if !messages.contains_key(key.as_str()) {
                return Err(unmatched_selector(name, key));
            }
        }
        for prefix in &surface.include_prefixes {
            if prefix.is_empty() || !messages.keys().any(|key| key.starts_with(prefix)) {
                return Err(unmatched_selector(name, prefix));
            }
        }
    }

    Ok(ValidatedCatalog {
        catalog,
        locales,
        default_locale,
        messages,
    })
}

fn unmatched_selector(surface: &str, selector: &str) -> Error {
    Error::UnmatchedSelector {
        surface: surface.to_owned(),
        selector: selector.to_owned(),
    }
}

fn translation_error(key: &str, locale: &str, source: MessageError) -> Error {
    Error::Translation {
        key: key.to_owned(),
        locale: locale.to_owned(),
        source,
    }
}

fn parse(
    source: &str,
) -> Result<(IcuMessageFormat, BTreeMap<String, PlaceholderKind>), MessageError> {
    if source.trim().is_empty() {
        return Err(MessageError::Empty);
    }

    // The formatter's parser requires an "other" arm on every selector, including nested ones.
    let format = IcuMessageFormat::try_new(source)?;
    let mut signature = BTreeMap::new();
    visit(format.get_ast(), &mut signature)?;
    Ok((format, signature))
}

fn visit(
    nodes: &[MessageFormatElement],
    signature: &mut BTreeMap<String, PlaceholderKind>,
) -> Result<(), MessageError> {
    use MessageFormatElement as Node;
    use PlaceholderKind as Kind;

    for node in nodes {
        let (name, kind) = match node {
            Node::Literal(_) | Node::Pound(_) => continue,
            Node::Argument(node) => (&node.value, Kind::Argument),
            Node::Number(node) => (&node.value, Kind::Number),
            Node::Date(node) => (&node.value, Kind::Date),
            Node::Time(node) => (&node.value, Kind::Time),
            Node::Select(node) => (&node.value, Kind::Select),
            Node::Plural(node) => (
                &node.value,
                match node.plural_type {
                    PluralType::Cardinal => Kind::Plural,
                    PluralType::Ordinal => Kind::SelectOrdinal,
                },
            ),
            Node::Tag(node) => (&node.value, Kind::Tag),
        };

        if !dart_parameter(name) {
            return Err(MessageError::InvalidPlaceholder(name.clone()));
        }
        if let Some(expected) = signature.insert(name.clone(), kind)
            && expected != kind
        {
            return Err(kind_error(name, expected, kind));
        }

        match node {
            Node::Select(node) => {
                for option in node.options.values() {
                    visit(&option.value, signature)?;
                }
            }
            Node::Plural(node) => {
                for option in node.options.values() {
                    visit(&option.value, signature)?;
                }
            }
            Node::Tag(node) => visit(&node.children, signature)?,
            _ => {}
        }
    }
    Ok(())
}

fn compare(
    expected: &BTreeMap<String, PlaceholderKind>,
    actual: &BTreeMap<String, PlaceholderKind>,
) -> Result<(), MessageError> {
    for (name, expected_kind) in expected {
        let actual_kind = actual
            .get(name)
            .ok_or_else(|| MessageError::MissingPlaceholder(name.clone()))?;
        if actual_kind != expected_kind {
            return Err(kind_error(name, *expected_kind, *actual_kind));
        }
    }
    if let Some(name) = actual.keys().find(|name| !expected.contains_key(*name)) {
        return Err(MessageError::ExtraPlaceholder(name.clone()));
    }
    Ok(())
}

fn kind_error(name: &str, expected: PlaceholderKind, actual: PlaceholderKind) -> MessageError {
    MessageError::PlaceholderKind {
        name: name.to_owned(),
        expected,
        actual,
    }
}
