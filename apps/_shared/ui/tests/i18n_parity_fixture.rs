#![forbid(unsafe_code)]
//! Parity fixture gate for the mobile i18n catalogs.
//!
//! `i18n/parity_samples.json` pins rendered output for plain text, placeholders,
//! CLDR plural categories, `selectordinal`, `offset`/`#`, the documented
//! `ru -> en` fallback, and error cases. The Kotlin formatter in
//! `apps/mobile/android/core/ui` reads the same fixture, so both runtimes are
//! checked against one set of expected strings.

use std::collections::BTreeMap;

use flora_tokens::{
    I18N_AR_COMMON, I18N_AR_MOBILE, I18N_EN_COMMON, I18N_EN_MOBILE, I18N_RU_COMMON, I18N_RU_MOBILE,
    parse_message,
};
use flora_ui::i18n::{Catalog, I18nError, Locale, parse_catalogs, render_with_fallback};
use serde::Deserialize;

const FIXTURE: &str = include_str!("../../../../i18n/parity_samples.json");

#[derive(Debug, Deserialize)]
struct Fixture {
    version: u32,
    messages: BTreeMap<String, BTreeMap<String, String>>,
    samples: Vec<Sample>,
    errors: Vec<ErrorSample>,
}

#[derive(Debug, Deserialize)]
struct Sample {
    locale: String,
    key: String,
    #[serde(default)]
    args: BTreeMap<String, String>,
    expected: String,
}

#[derive(Debug, Deserialize)]
struct ErrorSample {
    locale: String,
    key: String,
    #[serde(default)]
    args: BTreeMap<String, String>,
    error: String,
}

fn locale(name: &str) -> Locale {
    match name {
        "en" => Locale::En,
        "ru" => Locale::Ru,
        "ar" => Locale::Ar,
        other => panic!("unsupported fixture locale {other:?}"),
    }
}

fn extra_messages(fixture: &Fixture, locale: &str) -> BTreeMap<String, String> {
    fixture
        .messages
        .iter()
        .filter_map(|(key, by_locale)| {
            by_locale
                .get(locale)
                .map(|message| (key.clone(), message.clone()))
        })
        .collect()
}

fn merged_catalog(common: &str, mobile: &str, extra: &BTreeMap<String, String>) -> Catalog {
    let mut catalog = parse_catalogs(&[common, mobile]).expect("shipped catalogs parse");
    for (key, source) in extra {
        let (parts, _) = parse_message(key, source).expect("fixture message is inside MF1 subset");
        assert!(
            catalog.insert(key.clone(), parts).is_none(),
            "fixture message {key:?} collides with a shipped key"
        );
    }
    catalog
}

fn error_name(error: &I18nError) -> &'static str {
    match error {
        I18nError::Catalog(_) => "Catalog",
        I18nError::MissingKey(_) => "MissingKey",
        I18nError::MissingPlaceholder(_, _) => "MissingPlaceholder",
        I18nError::InvalidNumber(_, _) => "InvalidNumber",
        I18nError::PoundOutsidePlural(_) => "PoundOutsidePlural",
    }
}

#[test]
fn fixture_matches_rust_runtime_renderer() {
    let fixture: Fixture = serde_json::from_str(FIXTURE).expect("fixture is valid JSON");
    assert_eq!(fixture.version, 1, "fixture schema version");

    let en = merged_catalog(
        I18N_EN_COMMON,
        I18N_EN_MOBILE,
        &extra_messages(&fixture, "en"),
    );
    let ru = merged_catalog(
        I18N_RU_COMMON,
        I18N_RU_MOBILE,
        &extra_messages(&fixture, "ru"),
    );
    let ar = merged_catalog(
        I18N_AR_COMMON,
        I18N_AR_MOBILE,
        &extra_messages(&fixture, "ar"),
    );

    let catalogs = [("en", &en), ("ru", &ru), ("ar", &ar)];

    for sample in &fixture.samples {
        let requested = locale(&sample.locale);
        let catalog = catalogs
            .iter()
            .find(|(name, _)| *name == sample.locale)
            .map(|(_, catalog)| *catalog)
            .unwrap_or_else(|| panic!("no catalog for {}", sample.locale));
        let args: Vec<(&str, &str)> = sample
            .args
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let fallback = (requested == Locale::Ru).then_some(&en);
        let rendered = render_with_fallback(requested, catalog, fallback, &sample.key, &args)
            .unwrap_or_else(|error| {
                panic!(
                    "{} {} {:?}: {error}",
                    sample.locale, sample.key, sample.args
                )
            });
        assert_eq!(
            rendered, sample.expected,
            "{} {} {:?}",
            sample.locale, sample.key, sample.args
        );
    }

    for sample in &fixture.errors {
        let requested = locale(&sample.locale);
        let catalog = catalogs
            .iter()
            .find(|(name, _)| *name == sample.locale)
            .map(|(_, catalog)| *catalog)
            .unwrap_or_else(|| panic!("no catalog for {}", sample.locale));
        let args: Vec<(&str, &str)> = sample
            .args
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let fallback = (requested == Locale::Ru).then_some(&en);
        let error = render_with_fallback(requested, catalog, fallback, &sample.key, &args)
            .expect_err("fixture error sample must fail");
        assert_eq!(
            error_name(&error),
            sample.error,
            "{} {} {:?}: {error}",
            sample.locale,
            sample.key,
            sample.args
        );
    }
}
