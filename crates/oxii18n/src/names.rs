use std::collections::BTreeSet;

pub(crate) fn arb_key(key: &str) -> Option<String> {
    if !key.as_bytes().first()?.is_ascii_alphabetic() {
        return None;
    }

    let mut result = String::with_capacity(key.len());
    for (index, part) in key.split(['.', '-', '_']).enumerate() {
        let mut chars = part.chars();
        let first = chars.next()?;
        if !part.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return None;
        }
        result.push(if index == 0 {
            first.to_ascii_lowercase()
        } else {
            first.to_ascii_uppercase()
        });
        result.extend(chars);
    }
    Some(result)
}

pub(crate) fn dart_parameter(name: &str) -> bool {
    name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && !dart_reserved(name)
}

pub(crate) fn dart_reserved(name: &str) -> bool {
    // Also reserve Object members and names defined by Flutter's generated localization class.
    matches!(
        name,
        "abstract"
            | "as"
            | "assert"
            | "async"
            | "await"
            | "base"
            | "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "continue"
            | "covariant"
            | "default"
            | "deferred"
            | "do"
            | "dynamic"
            | "else"
            | "enum"
            | "export"
            | "extends"
            | "extension"
            | "external"
            | "factory"
            | "false"
            | "final"
            | "finally"
            | "for"
            | "Function"
            | "get"
            | "hide"
            | "if"
            | "implements"
            | "import"
            | "in"
            | "interface"
            | "is"
            | "late"
            | "library"
            | "mixin"
            | "new"
            | "null"
            | "of"
            | "on"
            | "operator"
            | "part"
            | "required"
            | "rethrow"
            | "return"
            | "sealed"
            | "set"
            | "show"
            | "static"
            | "super"
            | "switch"
            | "sync"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "type"
            | "typedef"
            | "var"
            | "void"
            | "when"
            | "while"
            | "with"
            | "yield"
            | "augment"
            | "macro"
            | "hashCode"
            | "noSuchMethod"
            | "runtimeType"
            | "toString"
            | "delegate"
            | "localeName"
            | "localizationsDelegates"
            | "supportedLocales"
    )
}

pub(crate) fn surface_name(name: &str) -> bool {
    name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
        && !matches!(name, "con" | "prn" | "aux" | "nul")
        && !(name.len() == 4
            && (name.starts_with("com") || name.starts_with("lpt"))
            && name.as_bytes()[3].is_ascii_digit())
}

// RFC 5646 tag structure. The catalog can also use new or private-use subtags,
// so it does not depend on a snapshot of the language subtag registry.
pub(crate) fn valid_locale(tag: &str) -> bool {
    let lower = tag.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "en-gb-oed"
            | "i-ami"
            | "i-bnn"
            | "i-default"
            | "i-enochian"
            | "i-hak"
            | "i-klingon"
            | "i-lux"
            | "i-mingo"
            | "i-navajo"
            | "i-pwn"
            | "i-tao"
            | "i-tay"
            | "i-tsu"
            | "sgn-be-fr"
            | "sgn-be-nl"
            | "sgn-ch-de"
            | "art-lojban"
            | "cel-gaulish"
            | "no-bok"
            | "no-nyn"
            | "zh-guoyu"
            | "zh-hakka"
            | "zh-min"
            | "zh-min-nan"
            | "zh-xiang"
    ) {
        return true;
    }

    let mut parts = lower.split('-').peekable();
    let language = parts.next().unwrap_or_default();
    let alpha = |part: &str| part.bytes().all(|byte| byte.is_ascii_alphabetic());
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let alnum = |part: &str| part.bytes().all(|byte| byte.is_ascii_alphanumeric());
    if language == "x" {
        return parts.peek().is_some()
            && parts.all(|part| (1..=8).contains(&part.len()) && alnum(part));
    }
    if !(2..=8).contains(&language.len()) || !alpha(language) {
        return false;
    }

    if language.len() <= 3 {
        for _ in 0..3 {
            if parts
                .next_if(|part| part.len() == 3 && alpha(part))
                .is_none()
            {
                break;
            }
        }
    }
    parts.next_if(|part| part.len() == 4 && alpha(part));
    parts.next_if(|part| (part.len() == 2 && alpha(part)) || (part.len() == 3 && digits(part)));

    let mut variants = BTreeSet::new();
    while let Some(variant) = parts.next_if(|part| {
        alnum(part)
            && ((5..=8).contains(&part.len())
                || (part.len() == 4 && part.as_bytes()[0].is_ascii_digit()))
    }) {
        if !variants.insert(variant) {
            return false;
        }
    }

    let mut extensions = BTreeSet::new();
    while let Some(singleton) = parts.next() {
        if singleton == "x" {
            return parts.peek().is_some()
                && parts.all(|part| (1..=8).contains(&part.len()) && alnum(part));
        }
        if singleton.len() != 1 || !alnum(singleton) || !extensions.insert(singleton) {
            return false;
        }
        let extension = |part: &&str| (2..=8).contains(&part.len()) && alnum(part);
        if parts.next_if(extension).is_none() {
            return false;
        }
        while parts.next_if(extension).is_some() {}
    }
    true
}

pub(crate) fn title_case(value: &str) -> String {
    let mut chars = value.chars();
    chars
        .next()
        .into_iter()
        .map(|first| first.to_ascii_uppercase())
        .chain(chars)
        .collect()
}
