#![forbid(unsafe_code)]
//! Runtime i18n adapter shared by the SSR view and the hydrated Leptos body.
//!
//! Catalogs are the checked-in `i18n/<locale>/*.json` files; parsing and
//! MF1 rendering live in `flora-ui::i18n` (P4-1b). The adapter keeps one
//! once-per-process catalog cache per artifact.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use flora_tokens::{I18N_AR_COMMON, I18N_EN_COMMON, I18N_RU_COMMON};
use flora_ui::i18n::Catalog;
pub use flora_ui::i18n::{I18nError, Locale};

/// Parses a persisted BCP-47 primary tag (the hydration payload field).
#[must_use]
pub fn locale_from_code(code: &str) -> Option<Locale> {
    match code {
        "en" => Some(Locale::En),
        "ru" => Some(Locale::Ru),
        "ar" => Some(Locale::Ar),
        _ => None,
    }
}

fn catalogs() -> &'static Result<BTreeMap<Locale, Catalog>, String> {
    static CATALOGS: OnceLock<Result<BTreeMap<Locale, Catalog>, String>> = OnceLock::new();
    CATALOGS.get_or_init(|| {
        let mut parsed = BTreeMap::new();
        parsed.insert(
            Locale::En,
            flora_ui::i18n::parse_catalog(I18N_EN_COMMON).map_err(|error| error.to_string())?,
        );
        parsed.insert(
            Locale::Ru,
            flora_ui::i18n::parse_catalog(I18N_RU_COMMON).map_err(|error| error.to_string())?,
        );
        parsed.insert(
            Locale::Ar,
            flora_ui::i18n::parse_catalog(I18N_AR_COMMON).map_err(|error| error.to_string())?,
        );
        Ok(parsed)
    })
}

/// Renders one catalog message with `{name}` placeholders and MF1 plurals.
///
/// # Errors
///
/// Returns [`I18nError`] when the catalog is unavailable, the key/placeholder is
/// missing, or a plural argument is not numeric.
pub fn message(locale: Locale, key: &str, vars: &[(&str, &str)]) -> Result<String, I18nError> {
    let catalogs = catalogs()
        .as_ref()
        .map_err(|error| I18nError::Catalog(error.clone()))?;
    let catalog = catalogs
        .get(&locale)
        .ok_or_else(|| I18nError::MissingKey(key.to_string()))?;
    flora_ui::i18n::render_with_fallback(locale, catalog, catalogs.get(&Locale::En), key, vars)
}

/// Returns the raw catalog source of one message, placeholders intact
/// (`"Unread: {count}"`).
///
/// The notifications live script re-renders the same sentence with a counter
/// the server did not know at render time, so it needs the template rather than
/// one formatted value. Readers of this function must pass every placeholder
/// themselves; a plural message is not a template and the caller must format it
/// with [`message`].
///
/// # Errors
///
/// Returns [`I18nError::MissingKey`] when the key is absent and
/// [`I18nError::Catalog`] when the checked-in catalog is not valid JSON.
pub fn template(locale: Locale, key: &str) -> Result<String, I18nError> {
    let raw = match locale {
        Locale::En => I18N_EN_COMMON,
        Locale::Ru => I18N_RU_COMMON,
        Locale::Ar => I18N_AR_COMMON,
    };
    let catalog: serde_json::Value =
        serde_json::from_str(raw).map_err(|error| I18nError::Catalog(error.to_string()))?;
    catalog
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| I18nError::MissingKey(key.to_string()))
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
    fn renders_mf1_plurals_in_every_locale() {
        assert_eq!(
            message(Locale::En, "chat.items.count", &[("count", "1")]).expect("en"),
            "1 chat"
        );
        assert_eq!(
            message(Locale::Ru, "chat.items.count", &[("count", "2")]).expect("ru"),
            "2 чата"
        );
        assert_eq!(
            message(Locale::Ar, "chat.items.count", &[("count", "0")]).expect("ar"),
            "لا محادثات"
        );
    }

    #[test]
    fn missing_keys_and_placeholders_are_errors() {
        assert!(matches!(
            message(Locale::En, "does.not.exist", &[]),
            Err(I18nError::MissingKey(_))
        ));
        assert!(matches!(
            message(Locale::En, "feed.page", &[]),
            Err(I18nError::MissingPlaceholder(_, _))
        ));
    }
}
