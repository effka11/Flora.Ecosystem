#![forbid(unsafe_code)]
//! Runtime i18n for the P5-1 read-only pages.
//!
//! Catalogs are the checked-in `i18n/<locale>/*.json` files parsed with the
//! closed MF1 subset from `flora-tokens`. The pilot renders plain text and
//! `{name}` placeholders; plural/selectordinal rendering stays in P4-1b.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use flora_tokens::{
    I18N_AR_COMMON, I18N_EN_COMMON, I18N_RU_COMMON, MessagePart, parse_catalog, parse_message,
};
use render_contracts::Direction;
use thiserror::Error;

/// Supported pilot locales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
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
    /// Plural rendering is not part of the P5-1 pilot.
    #[error("plural runtime is not available in P5-1: {0}")]
    UnsupportedPlural(String),
}

type Catalog = BTreeMap<String, Vec<MessagePart>>;

fn catalogs() -> &'static Result<BTreeMap<Locale, Catalog>, String> {
    static CATALOGS: OnceLock<Result<BTreeMap<Locale, Catalog>, String>> = OnceLock::new();
    CATALOGS.get_or_init(|| {
        let mut parsed = BTreeMap::new();
        parsed.insert(Locale::En, parse_locale(I18N_EN_COMMON)?);
        parsed.insert(Locale::Ru, parse_locale(I18N_RU_COMMON)?);
        parsed.insert(Locale::Ar, parse_locale(I18N_AR_COMMON)?);
        Ok(parsed)
    })
}

fn parse_locale(json: &str) -> Result<Catalog, String> {
    let catalog = parse_catalog(json).map_err(|error| error.to_string())?;
    let mut parsed = Catalog::new();
    for (key, source) in catalog {
        let (parts, _) = parse_message(&key, &source).map_err(|error| error.to_string())?;
        parsed.insert(key, parts);
    }
    Ok(parsed)
}

/// Renders one catalog message with `{name}` placeholders.
///
/// # Errors
///
/// Returns [`I18nError`] when the catalog is unavailable, the key/placeholder is
/// missing, or the message uses plural/selectordinal (P4-1b).
pub fn message(locale: Locale, key: &str, vars: &[(&str, &str)]) -> Result<String, I18nError> {
    let catalogs = catalogs()
        .as_ref()
        .map_err(|error| I18nError::Catalog(error.clone()))?;
    let catalog = catalogs
        .get(&locale)
        .ok_or_else(|| I18nError::MissingKey(key.to_string()))?;
    let parts = catalog
        .get(key)
        .ok_or_else(|| I18nError::MissingKey(key.to_string()))?;
    let mut out = String::new();
    render_parts(parts, key, vars, &mut out)?;
    Ok(out)
}

fn render_parts(
    parts: &[MessagePart],
    key: &str,
    vars: &[(&str, &str)],
    out: &mut String,
) -> Result<(), I18nError> {
    for part in parts {
        match part {
            MessagePart::Text(text) => out.push_str(text),
            MessagePart::Placeholder(name) => {
                let value = vars
                    .iter()
                    .find(|(candidate, _)| candidate == name)
                    .map(|(_, value)| *value)
                    .ok_or_else(|| I18nError::MissingPlaceholder(name.clone(), key.to_string()))?;
                out.push_str(value);
            }
            MessagePart::Plural { .. } => {
                return Err(I18nError::UnsupportedPlural(key.to_string()));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn renders_placeholders_in_every_locale() {
        for locale in [Locale::En, Locale::Ru, Locale::Ar] {
            let rendered =
                message(locale, "feed.page", &[("page", "2"), ("total", "3")]).expect("feed.page");
            assert!(
                rendered.contains('2') && rendered.contains('3'),
                "{rendered}"
            );
            assert!(!rendered.contains('{'), "{rendered}");
        }
        assert_eq!(
            message(Locale::Ru, "nav.feed", &[]).expect("nav.feed"),
            "Лента"
        );
    }

    #[test]
    fn missing_keys_placeholders_and_plurals_are_errors() {
        assert!(matches!(
            message(Locale::En, "does.not.exist", &[]),
            Err(I18nError::MissingKey(_))
        ));
        assert!(matches!(
            message(Locale::En, "feed.page", &[]),
            Err(I18nError::MissingPlaceholder(_, _))
        ));
        assert!(matches!(
            message(Locale::En, "chat.items.count", &[("count", "1")]),
            Err(I18nError::UnsupportedPlural(_))
        ));
    }
}
