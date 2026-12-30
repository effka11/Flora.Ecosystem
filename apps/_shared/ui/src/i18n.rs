#![forbid(unsafe_code)]
//! Runtime ICU MessageFormat 1 subset renderer for shell-owned pages (P4-1b).
//!
//! The parser and catalogs live in `flora-tokens`; this module owns locale
//! selection and runtime rendering: plain text, `{name}`, `plural`,
//! `selectordinal`, `offset`, `#`, and the `ru -> en` fallback. Unsupported
//! constructs are rejected at parse time, so the renderer never evaluates
//! user-controlled format strings.

use std::collections::BTreeMap;

use flora_tokens::MessagePart;
use render_contracts::Direction;
use thiserror::Error;

/// Supported pilot locales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Locale {
    /// English (fallback).
    En,
    /// Russian.
    Ru,
    /// Arabic (RTL).
    Ar,
}

impl Locale {
    /// BCP-47 tag used in `<html lang>` and `Content-Language`.
    #[must_use]
    pub const fn lang(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ru => "ru",
            Self::Ar => "ar",
        }
    }

    /// Document direction.
    #[must_use]
    pub const fn dir(self) -> Direction {
        match self {
            Self::En | Self::Ru => Direction::Ltr,
            Self::Ar => Direction::Rtl,
        }
    }

    /// `og:locale` value.
    #[must_use]
    pub const fn og_locale(self) -> &'static str {
        match self {
            Self::En => "en_US",
            Self::Ru => "ru_RU",
            Self::Ar => "ar_AR",
        }
    }

    /// Locale used when a key is absent; only `ru -> en` is defined by
    /// `i18n/readme.md`.
    #[must_use]
    pub const fn fallback(self) -> Option<Self> {
        match self {
            Self::Ru => Some(Self::En),
            Self::En | Self::Ar => None,
        }
    }

    /// Picks the best supported locale from `Accept-Language`; English wins
    /// when the header is missing or names no supported language.
    #[must_use]
    pub fn negotiate(header: Option<&str>) -> Self {
        let Some(header) = header else {
            return Self::En;
        };
        let mut candidates: Vec<(f32, usize, Self)> = Vec::new();
        for (index, item) in header.split(',').enumerate() {
            let mut parts = item.trim().split(';');
            let tag = parts.next().unwrap_or("").trim().to_ascii_lowercase();
            let mut quality = 1.0_f32;
            for parameter in parts {
                if let Some(value) = parameter.trim().strip_prefix("q=") {
                    quality = value.parse().unwrap_or(0.0);
                }
            }
            if quality <= 0.0 {
                continue;
            }
            let primary = tag.split('-').next().unwrap_or("");
            let locale = match primary {
                "en" | "*" => Some(Self::En),
                "ru" => Some(Self::Ru),
                "ar" => Some(Self::Ar),
                _ => None,
            };
            if let Some(locale) = locale {
                candidates.push((quality, index, locale));
            }
        }
        candidates.sort_by(|left, right| {
            right
                .0
                .partial_cmp(&left.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(left.1.cmp(&right.1))
        });
        candidates
            .first()
            .map_or(Self::En, |(_, _, locale)| *locale)
    }
}

/// Parsed message parts for one locale, keyed by catalog key.
pub type Catalog = BTreeMap<String, Vec<MessagePart>>;

/// Message lookup/rendering failure.
#[derive(Debug, Error)]
pub enum I18nError {
    /// Embedded catalog could not be parsed.
    #[error("i18n catalog: {0}")]
    Catalog(String),
    /// The key is absent from the locale catalog.
    #[error("missing i18n key {0:?}")]
    MissingKey(String),
    /// A placeholder has no value.
    #[error("missing placeholder {0:?} in {1:?}")]
    MissingPlaceholder(String, String),
    /// A plural/selectordinal argument is not numeric.
    #[error("invalid number for {0:?} in {1:?}")]
    InvalidNumber(String, String),
    /// `#` appeared outside a plural case (a parser invariant violation).
    #[error("'#' outside plural in {0:?}")]
    PoundOutsidePlural(String),
}

/// Parses one catalog file into runtime message parts.
///
/// # Errors
///
/// Returns [`I18nError::Catalog`] for invalid JSON or a message outside the
/// closed MF1 subset.
pub fn parse_catalog(json: &str) -> Result<Catalog, I18nError> {
    parse_catalogs(&[json])
}

/// Parses and merges several catalog files of one locale.
///
/// # Errors
///
/// Returns [`I18nError::Catalog`] for invalid JSON, a message outside the
/// closed MF1 subset, or a key defined in more than one file.
pub fn parse_catalogs(json_docs: &[&str]) -> Result<Catalog, I18nError> {
    let mut catalog = Catalog::new();
    for json in json_docs {
        let raw = flora_tokens::parse_catalog(json)
            .map_err(|error| I18nError::Catalog(error.to_string()))?;
        for (key, source) in raw {
            let (parts, _) = flora_tokens::parse_message(&key, &source)
                .map_err(|error| I18nError::Catalog(error.to_string()))?;
            if catalog.insert(key.clone(), parts).is_some() {
                return Err(I18nError::Catalog(format!(
                    "duplicate i18n key {key:?} across catalog files"
                )));
            }
        }
    }
    Ok(catalog)
}

/// Renders one message from a parsed catalog.
///
/// # Errors
///
/// Returns [`I18nError`] when the key/argument is missing, a plural argument is
/// not numeric, or a stray `#` reaches the renderer.
pub fn render(
    locale: Locale,
    catalog: &Catalog,
    key: &str,
    args: &[(&str, &str)],
) -> Result<String, I18nError> {
    let parts = catalog
        .get(key)
        .ok_or_else(|| I18nError::MissingKey(key.to_string()))?;
    let mut out = String::new();
    render_parts(locale, parts, key, args, None, &mut out)?;
    Ok(out)
}

/// Renders with the documented `ru -> en` fallback.
///
/// The fallback message is rendered with English plural rules, because the
/// fallback catalog is English; the page language stays the requested locale.
///
/// # Errors
///
/// Returns [`I18nError`] when neither catalog has the key or rendering fails.
pub fn render_with_fallback(
    locale: Locale,
    catalog: &Catalog,
    fallback: Option<&Catalog>,
    key: &str,
    args: &[(&str, &str)],
) -> Result<String, I18nError> {
    match render(locale, catalog, key, args) {
        Err(I18nError::MissingKey(_)) => match (locale.fallback(), fallback) {
            (Some(fallback_locale), Some(fallback_catalog)) => {
                render(fallback_locale, fallback_catalog, key, args)
            }
            _ => Err(I18nError::MissingKey(key.to_string())),
        },
        other => other,
    }
}

fn render_parts(
    locale: Locale,
    parts: &[MessagePart],
    key: &str,
    args: &[(&str, &str)],
    plural: Option<f64>,
    out: &mut String,
) -> Result<(), I18nError> {
    for part in parts {
        match part {
            MessagePart::Text(text) => out.push_str(text),
            MessagePart::Pound => match plural {
                Some(value) => out.push_str(&format_number(value)),
                None => return Err(I18nError::PoundOutsidePlural(key.to_string())),
            },
            MessagePart::Placeholder(name) => {
                let value = lookup(args, name)
                    .ok_or_else(|| I18nError::MissingPlaceholder(name.clone(), key.to_string()))?;
                out.push_str(value);
            }
            MessagePart::Plural {
                var,
                ordinal,
                offset,
                cases,
            } => {
                let raw = lookup(args, var)
                    .ok_or_else(|| I18nError::MissingPlaceholder(var.clone(), key.to_string()))?;
                let value: f64 = raw
                    .parse()
                    .map_err(|_| I18nError::InvalidNumber(var.clone(), key.to_string()))?;
                let effective = value - f64::from(*offset);
                let body = exact_case(cases, value)
                    .and_then(|selector| cases.get(selector))
                    .or_else(|| {
                        cases
                            .get(plural_category(locale, *ordinal, effective))
                            .or_else(|| cases.get("other"))
                    })
                    .ok_or_else(|| I18nError::MissingKey(key.to_string()))?;
                render_parts(locale, body, key, args, Some(effective), out)?;
            }
        }
    }
    Ok(())
}

fn lookup<'a>(args: &'a [(&str, &str)], name: &str) -> Option<&'a str> {
    args.iter()
        .find(|(candidate, _)| *candidate == name)
        .map(|(_, value)| *value)
}

fn exact_case(cases: &BTreeMap<String, Vec<MessagePart>>, value: f64) -> Option<&str> {
    cases
        .keys()
        .filter_map(|selector| {
            selector
                .strip_prefix('=')
                .and_then(|exact| exact.parse::<f64>().ok())
                .filter(|exact| *exact == value)
                .map(|_| selector.as_str())
        })
        .next()
}

/// CLDR plural/ordinal category for the closed `en`/`ru`/`ar` set.
///
/// Fractions fall back to `other`; ordinal rules exist for English and fall
/// back to `other` for Russian and Arabic (the same CLDR categories).
#[must_use]
pub fn plural_category(locale: Locale, ordinal: bool, value: f64) -> &'static str {
    let value = value.abs();
    if !value.is_finite() {
        return "other";
    }
    let integral = value.fract() == 0.0;
    if ordinal {
        return ordinal_category(locale, value, integral);
    }
    if !integral {
        return "other";
    }
    let count = value as u64;
    match locale {
        Locale::En => {
            if count == 1 {
                "one"
            } else {
                "other"
            }
        }
        Locale::Ru => {
            let modulo10 = count % 10;
            let modulo100 = count % 100;
            if modulo10 == 1 && modulo100 != 11 {
                "one"
            } else if (2..=4).contains(&modulo10) && !(12..=14).contains(&modulo100) {
                "few"
            } else if modulo10 == 0 || (5..=9).contains(&modulo10) || (11..=14).contains(&modulo100)
            {
                "many"
            } else {
                "other"
            }
        }
        Locale::Ar => {
            let modulo100 = count % 100;
            if count == 0 {
                "zero"
            } else if count == 1 {
                "one"
            } else if count == 2 {
                "two"
            } else if (3..=10).contains(&modulo100) {
                "few"
            } else if (11..=99).contains(&modulo100) {
                "many"
            } else {
                "other"
            }
        }
    }
}

fn ordinal_category(locale: Locale, value: f64, integral: bool) -> &'static str {
    if locale != Locale::En || !integral {
        return "other";
    }
    let count = value as u64;
    let modulo10 = count % 10;
    let modulo100 = count % 100;
    if modulo10 == 1 && modulo100 != 11 {
        "one"
    } else if modulo10 == 2 && modulo100 != 12 {
        "two"
    } else if modulo10 == 3 && modulo100 != 13 {
        "few"
    } else {
        "other"
    }
}

fn format_number(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    format!("{value}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use flora_tokens::{I18N_AR_COMMON, I18N_EN_COMMON, I18N_RU_COMMON};

    fn catalog(message: &str) -> Catalog {
        let (parts, _) = flora_tokens::parse_message("k", message).expect("message parses");
        Catalog::from([("k".to_string(), parts)])
    }

    #[test]
    fn negotiates_supported_locales_by_quality() {
        assert_eq!(Locale::negotiate(None), Locale::En);
        assert_eq!(
            Locale::negotiate(Some("ru-RU,ru;q=0.9,en;q=0.8")),
            Locale::Ru
        );
        assert_eq!(Locale::negotiate(Some("ar;q=0.9,ru;q=0.8")), Locale::Ar);
        assert_eq!(Locale::negotiate(Some("de-DE,fr;q=0.5")), Locale::En);
        assert_eq!(Locale::negotiate(Some("ru;q=0,en;q=0.1")), Locale::En);
        assert_eq!(Locale::negotiate(Some("*;q=0.2")), Locale::En);
    }

    #[test]
    fn plural_categories_match_cldr_for_supported_locales() {
        assert_eq!(plural_category(Locale::En, false, 1.0), "one");
        assert_eq!(plural_category(Locale::En, false, 2.0), "other");
        assert_eq!(plural_category(Locale::Ru, false, 1.0), "one");
        assert_eq!(plural_category(Locale::Ru, false, 2.0), "few");
        assert_eq!(plural_category(Locale::Ru, false, 5.0), "many");
        assert_eq!(plural_category(Locale::Ru, false, 11.0), "many");
        assert_eq!(plural_category(Locale::Ru, false, 21.0), "one");
        assert_eq!(plural_category(Locale::Ru, false, 22.0), "few");
        assert_eq!(plural_category(Locale::Ru, false, 25.0), "many");
        assert_eq!(plural_category(Locale::Ru, false, 1.5), "other");
        assert_eq!(plural_category(Locale::Ar, false, 0.0), "zero");
        assert_eq!(plural_category(Locale::Ar, false, 1.0), "one");
        assert_eq!(plural_category(Locale::Ar, false, 2.0), "two");
        assert_eq!(plural_category(Locale::Ar, false, 3.0), "few");
        assert_eq!(plural_category(Locale::Ar, false, 11.0), "many");
        assert_eq!(plural_category(Locale::Ar, false, 100.0), "other");
        assert_eq!(plural_category(Locale::En, true, 1.0), "one");
        assert_eq!(plural_category(Locale::En, true, 2.0), "two");
        assert_eq!(plural_category(Locale::En, true, 3.0), "few");
        assert_eq!(plural_category(Locale::En, true, 4.0), "other");
        assert_eq!(plural_category(Locale::En, true, 11.0), "other");
        assert_eq!(plural_category(Locale::En, true, 21.0), "one");
        assert_eq!(plural_category(Locale::Ru, true, 1.0), "other");
    }

    #[test]
    fn renders_real_catalog_plurals_in_every_locale() {
        let en = parse_catalog(I18N_EN_COMMON).expect("en");
        let ru = parse_catalog(I18N_RU_COMMON).expect("ru");
        let ar = parse_catalog(I18N_AR_COMMON).expect("ar");
        for (count, expected) in [("0", "No chats"), ("1", "1 chat"), ("2", "2 chats")] {
            assert_eq!(
                render(Locale::En, &en, "chat.items.count", &[("count", count)]).expect("en"),
                expected
            );
        }
        for (count, expected) in [
            ("1", "1 чат"),
            ("2", "2 чата"),
            ("5", "5 чатов"),
            ("21", "21 чат"),
            ("22", "22 чата"),
            ("25", "25 чатов"),
        ] {
            assert_eq!(
                render(Locale::Ru, &ru, "chat.items.count", &[("count", count)]).expect("ru"),
                expected
            );
        }
        for (count, expected) in [
            ("0", "لا محادثات"),
            ("1", "محادثة واحدة"),
            ("2", "محادثتان"),
            ("3", "3 محادثات"),
            ("11", "11 محادثة"),
            ("100", "100 محادثة"),
        ] {
            assert_eq!(
                render(Locale::Ar, &ar, "chat.items.count", &[("count", count)]).expect("ar"),
                expected
            );
        }
    }

    #[test]
    fn renders_offset_exact_cases_and_pound() {
        let catalog = catalog(
            "{count, plural, offset:1 =0 {nobody} =1 {you} one {you and # friend} other {you and # friends}}",
        );
        assert_eq!(
            render(Locale::En, &catalog, "k", &[("count", "0")]).expect("zero"),
            "nobody"
        );
        assert_eq!(
            render(Locale::En, &catalog, "k", &[("count", "1")]).expect("one exact"),
            "you"
        );
        assert_eq!(
            render(Locale::En, &catalog, "k", &[("count", "2")]).expect("one residual"),
            "you and 1 friend"
        );
        assert_eq!(
            render(Locale::En, &catalog, "k", &[("count", "3")]).expect("other residual"),
            "you and 2 friends"
        );
    }

    #[test]
    fn renders_english_ordinals() {
        let catalog = catalog("{place, selectordinal, one {#st} two {#nd} few {#rd} other {#th}}");
        for (value, expected) in [
            ("1", "1st"),
            ("2", "2nd"),
            ("3", "3rd"),
            ("4", "4th"),
            ("11", "11th"),
            ("21", "21st"),
            ("22", "22nd"),
            ("23", "23rd"),
        ] {
            assert_eq!(
                render(Locale::En, &catalog, "k", &[("place", value)]).expect("ordinal"),
                expected
            );
        }
    }

    #[test]
    fn fallback_uses_english_rules_for_english_catalog() {
        let en = catalog("{count, plural, one {# item} other {# items}}");
        let ru = Catalog::new();
        assert_eq!(
            render_with_fallback(Locale::Ru, &ru, Some(&en), "k", &[("count", "1")])
                .expect("fallback"),
            "1 item"
        );
    }

    #[test]
    fn missing_keys_arguments_and_bad_numbers_are_errors() {
        let catalog = catalog("{count, plural, one {# item} other {# items}}");
        assert!(matches!(
            render(Locale::En, &catalog, "missing", &[]),
            Err(I18nError::MissingKey(_))
        ));
        assert!(matches!(
            render(Locale::En, &catalog, "k", &[]),
            Err(I18nError::MissingPlaceholder(_, _))
        ));
        assert!(matches!(
            render(Locale::En, &catalog, "k", &[("count", "many")]),
            Err(I18nError::InvalidNumber(_, _))
        ));
        let stray = Catalog::from([("k".to_string(), vec![MessagePart::Pound])]);
        assert!(matches!(
            render(Locale::En, &stray, "k", &[]),
            Err(I18nError::PoundOutsidePlural(_))
        ));
    }

    #[test]
    fn locale_metadata_is_stable() {
        assert_eq!(Locale::Ru.lang(), "ru");
        assert_eq!(Locale::Ar.dir().as_str(), "rtl");
        assert_eq!(Locale::En.og_locale(), "en_US");
        assert_eq!(Locale::Ru.fallback(), Some(Locale::En));
        assert_eq!(Locale::Ar.fallback(), None);
    }
}
