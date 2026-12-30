#![forbid(unsafe_code)]
//! Shipped-catalog structural gate (P4-1b, wave 110b).
//!
//! The runtime formatter (`flora_ui::i18n`) resolves messages from
//! `i18n/<locale>/*.json` (`common.json` + `mobile.json`); a key, placeholder,
//! or plural variable that exists in one locale but not the others turns into a
//! missing-key or missing-placeholder error only at request time. This
//! integration test loads the checked-in files directly (not the `flora-tokens`
//! embedded copies) and fails `cargo test -p flora-ui` on drift.
//!
//! Case sets and CLDR plural categories stay locale-specific: `en` uses
//! `one/other`, `ru` adds `few/many`, `ar` adds `zero/two`, so only placeholder
//! names and plural variables are compared across locales.

use std::collections::{BTreeMap, BTreeSet};

use flora_tokens::MessagePart;
use flora_ui::i18n::{Catalog, parse_catalog, parse_catalogs};

const EN_COMMON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../i18n/en/common.json"
));
const RU_COMMON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../i18n/ru/common.json"
));
const AR_COMMON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../i18n/ar/common.json"
));
const EN_MOBILE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../i18n/en/mobile.json"
));
const RU_MOBILE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../i18n/ru/mobile.json"
));
const AR_MOBILE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../i18n/ar/mobile.json"
));

/// The shipped pilot locales and their raw catalog files.
const SHIPPED: [(&str, &[&str]); 3] = [
    ("en", &[EN_COMMON, EN_MOBILE]),
    ("ru", &[RU_COMMON, RU_MOBILE]),
    ("ar", &[AR_COMMON, AR_MOBILE]),
];

/// Structural facts of one message: placeholder names and plural variables.
#[derive(Debug, Default, PartialEq, Eq)]
struct Signature {
    /// `{name}` placeholders, including those inside plural case bodies.
    placeholders: BTreeSet<String>,
    /// `plural`/`selectordinal` variables and their kind.
    plurals: BTreeSet<(String, bool)>,
}

/// Parses every shipped catalog, failing with the locale and parser message.
fn parse_shipped() -> BTreeMap<&'static str, Catalog> {
    SHIPPED
        .iter()
        .map(|(locale, docs)| {
            let catalog = parse_catalogs(docs)
                .unwrap_or_else(|error| panic!("{locale} catalog must parse: {error}"));
            (*locale, catalog)
        })
        .collect()
}

/// Collects placeholders and plural variables from `parts` and their cases.
fn collect_signature(parts: &[MessagePart], signature: &mut Signature) {
    for part in parts {
        match part {
            MessagePart::Text(_) | MessagePart::Pound => {}
            MessagePart::Placeholder(name) => {
                signature.placeholders.insert(name.clone());
            }
            MessagePart::Plural {
                var,
                ordinal,
                cases,
                ..
            } => {
                signature.plurals.insert((var.clone(), *ordinal));
                for body in cases.values() {
                    collect_signature(body, signature);
                }
            }
        }
    }
}

/// Builds the per-key structural signature of one catalog.
fn signatures(catalog: &Catalog) -> BTreeMap<String, Signature> {
    catalog
        .iter()
        .map(|(key, parts)| {
            let mut signature = Signature::default();
            collect_signature(parts, &mut signature);
            (key.clone(), signature)
        })
        .collect()
}

/// Missing and extra keys of `other` relative to the `reference` catalog.
fn key_parity_violations(reference: &Catalog, other: &Catalog) -> Vec<String> {
    let reference_keys: BTreeSet<&str> = reference.keys().map(String::as_str).collect();
    let other_keys: BTreeSet<&str> = other.keys().map(String::as_str).collect();
    let mut violations = Vec::new();

    let missing: Vec<&str> = reference_keys.difference(&other_keys).copied().collect();
    if !missing.is_empty() {
        violations.push(format!("missing keys {missing:?}"));
    }
    let extra: Vec<&str> = other_keys.difference(&reference_keys).copied().collect();
    if !extra.is_empty() {
        violations.push(format!("extra keys {extra:?}"));
    }
    violations
}

/// Placeholder differences per key between two locales.
fn placeholder_violations(
    reference: &BTreeMap<String, Signature>,
    other: &BTreeMap<String, Signature>,
) -> Vec<String> {
    let mut violations = Vec::new();
    for (key, reference_signature) in reference {
        let Some(other_signature) = other.get(key) else {
            // Key drift is reported by the key-set check.
            continue;
        };
        if reference_signature.placeholders != other_signature.placeholders {
            violations.push(format!(
                "{key}: expected placeholders {:?}, found {:?}",
                reference_signature.placeholders, other_signature.placeholders
            ));
        }
    }
    violations
}

/// Plural variable differences per key between two locales.
fn plural_violations(
    reference: &BTreeMap<String, Signature>,
    other: &BTreeMap<String, Signature>,
) -> Vec<String> {
    let mut violations = Vec::new();
    for (key, reference_signature) in reference {
        let Some(other_signature) = other.get(key) else {
            // Key drift is reported by the key-set check.
            continue;
        };
        if reference_signature.plurals != other_signature.plurals {
            violations.push(format!(
                "{key}: expected plurals {:?}, found {:?}",
                reference_signature.plurals, other_signature.plurals
            ));
        }
    }
    violations
}

#[test]
fn shipped_catalogs_parse_and_share_one_key_set() {
    let catalogs = parse_shipped();
    for (locale, catalog) in &catalogs {
        assert!(!catalog.is_empty(), "{locale} catalog must not be empty");
    }

    let reference = &catalogs["en"];
    let mut violations = Vec::new();
    for locale in ["ru", "ar"] {
        for violation in key_parity_violations(reference, &catalogs[locale]) {
            violations.push(format!("{locale}: {violation}"));
        }
    }
    assert!(
        violations.is_empty(),
        "shipped catalogs must share one key set (en is the reference): {}",
        violations.join("; ")
    );
}

#[test]
fn shipped_catalogs_share_placeholder_sets_per_key() {
    let catalogs = parse_shipped();
    let reference = signatures(&catalogs["en"]);
    let mut violations = Vec::new();
    for locale in ["ru", "ar"] {
        let localized = signatures(&catalogs[locale]);
        for violation in placeholder_violations(&reference, &localized) {
            violations.push(format!("{locale}: {violation}"));
        }
    }
    assert!(
        violations.is_empty(),
        "shipped catalogs must share placeholder names per key (en is the reference): {}",
        violations.join("; ")
    );
}

#[test]
fn shipped_catalogs_share_plural_variables_per_key() {
    let catalogs = parse_shipped();
    let reference = signatures(&catalogs["en"]);
    let mut violations = Vec::new();
    for locale in ["ru", "ar"] {
        let localized = signatures(&catalogs[locale]);
        for violation in plural_violations(&reference, &localized) {
            violations.push(format!("{locale}: {violation}"));
        }
    }
    assert!(
        violations.is_empty(),
        "shipped catalogs must share plural variables per key (en is the reference): {}",
        violations.join("; ")
    );
}

#[test]
fn synthetic_catalog_pair_exposes_key_placeholder_and_plural_drift() {
    let reference = parse_catalog(
        r#"{
            "title": "{name} - Flora",
            "welcome": "Hello, {name}!",
            "count": "{count, plural, one {# chat} other {# chats}}"
        }"#,
    )
    .expect("synthetic reference catalog parses");
    let broken = parse_catalog(
        r#"{
            "welcome": "Hello!",
            "count": "{total, plural, one {# chat} other {# chats}}"
        }"#,
    )
    .expect("synthetic broken catalog parses");

    let key_violations = key_parity_violations(&reference, &broken);
    assert!(
        key_violations
            .iter()
            .any(|violation| violation.contains("title")),
        "a key missing from one catalog must be reported: {key_violations:?}"
    );

    let reference_signatures = signatures(&reference);
    let broken_signatures = signatures(&broken);

    let placeholders = placeholder_violations(&reference_signatures, &broken_signatures);
    assert!(
        placeholders
            .iter()
            .any(|violation| violation.contains("welcome") && violation.contains("name")),
        "a missing placeholder must be reported with its key: {placeholders:?}"
    );

    let plurals = plural_violations(&reference_signatures, &broken_signatures);
    assert!(
        plurals
            .iter()
            .any(|violation| violation.contains("count") && violation.contains("total")),
        "a drifted plural variable must be reported with its key: {plurals:?}"
    );

    assert!(
        key_parity_violations(&reference, &reference).is_empty()
            && placeholder_violations(&reference_signatures, &reference_signatures).is_empty()
            && plural_violations(&reference_signatures, &reference_signatures).is_empty(),
        "identical catalogs must compare clean"
    );
}
