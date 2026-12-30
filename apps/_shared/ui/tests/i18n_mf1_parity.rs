#![forbid(unsafe_code)]
//! Runtime parity matrix for the closed MF1 subset served by `flora_ui::i18n`
//! (P4-1b): CLDR plural/ordinal categories and exact rendered output for
//! `en`/`ru`/`ar`, plus the documented `ru -> en` fallback and the rejection of
//! constructs outside the subset.
//!
//! Catalogs are built the same way the runtime builds them: `flora-tokens`
//! parses a message into parts, or `flora_ui::i18n::parse_catalog` parses a
//! catalog file.

use flora_tokens::parse_message;
use flora_ui::i18n::{Catalog, I18nError, Locale, parse_catalog, render, render_with_fallback};

/// Parses one message into a single-key catalog.
fn catalog(key: &str, message: &str) -> Catalog {
    let (parts, _) = parse_message(key, message).expect("message is inside the closed MF1 subset");
    Catalog::from([(key.to_string(), parts)])
}

/// Parses one message into the catalog key `k` used by the render helper.
fn single(message: &str) -> Catalog {
    catalog("k", message)
}

fn render_key(locale: Locale, catalog: &Catalog, key: &str, args: &[(&str, &str)]) -> String {
    render(locale, catalog, key, args).expect("message renders")
}

/// Renders the `count` argument of the single-key catalog `k`.
fn render_count(locale: Locale, catalog: &Catalog, count: &str) -> String {
    render_key(locale, catalog, "k", &[("count", count)])
}

#[test]
fn catalog_parsing_rejects_constructs_outside_the_closed_mf1_subset() {
    let valid = r#"{"k": "Hello, {name}!"}"#;
    let parsed = parse_catalog(valid).expect("plain text and placeholders are allowed");
    assert_eq!(
        render_key(Locale::En, &parsed, "k", &[("name", "Flora")]),
        "Hello, Flora!"
    );

    let rejected = [
        r#"{"k": "{n, select, other {x}}"}"#,
        r#"{"k": "{n, number}"}"#,
        r#"{"k": "{d, date}"}"#,
        r#"{"k": "{t, time}"}"#,
        r#"{"k": "<b>bold</b>"}"#,
        r#"{"k": "text # text"}"#,
        r#"{"k": "{count, plural, one {# item}}"}"#,
    ];
    for source in rejected {
        assert!(
            matches!(parse_catalog(source), Err(I18nError::Catalog(_))),
            "expected I18nError::Catalog for {source}"
        );
    }
}

#[test]
fn english_cardinal_plural_matches_cldr() {
    let catalog = single("{count, plural, one {category=one} other {category=other}}");
    for (count, expected) in [
        ("0", "category=other"),
        ("1", "category=one"),
        ("2", "category=other"),
    ] {
        assert_eq!(render_count(Locale::En, &catalog, count), expected);
    }
}

#[test]
fn russian_cardinal_plural_matches_cldr() {
    let catalog = single(
        "{count, plural, one {category=one} few {category=few} many {category=many} other {category=other}}",
    );
    for (count, expected) in [
        ("1", "category=one"),
        ("2", "category=few"),
        ("4", "category=few"),
        ("5", "category=many"),
        ("11", "category=many"),
        ("21", "category=one"),
        ("22", "category=few"),
        ("25", "category=many"),
        ("101", "category=one"),
        ("111", "category=many"),
        ("1.5", "category=other"),
    ] {
        assert_eq!(render_count(Locale::Ru, &catalog, count), expected);
    }
}

#[test]
fn arabic_cardinal_plural_matches_cldr() {
    let catalog = single(
        "{count, plural, zero {category=zero} one {category=one} two {category=two} few {category=few} many {category=many} other {category=other}}",
    );
    for (count, expected) in [
        ("0", "category=zero"),
        ("1", "category=one"),
        ("2", "category=two"),
        ("3", "category=few"),
        ("10", "category=few"),
        ("11", "category=many"),
        ("99", "category=many"),
        ("100", "category=other"),
        ("101", "category=other"),
        ("103", "category=few"),
    ] {
        assert_eq!(render_count(Locale::Ar, &catalog, count), expected);
    }
}

#[test]
fn pound_prints_the_effective_number_without_a_fraction() {
    let offset = single("{count, plural, offset:2 one {one:#} other {other:#}}");
    assert_eq!(render_count(Locale::En, &offset, "3"), "one:1");
    assert_eq!(render_count(Locale::En, &offset, "4"), "other:2");

    let arabic = single(
        "{count, plural, zero {zero:#} one {one:#} two {two:#} few {few:#} many {many:#} other {other:#}}",
    );
    assert_eq!(render_count(Locale::Ar, &arabic, "0"), "zero:0");
    assert_eq!(render_count(Locale::Ar, &arabic, "3"), "few:3");
    assert_eq!(render_count(Locale::Ar, &arabic, "100"), "other:100");

    let plain = single("{count, plural, one {#} other {#}}");
    assert_eq!(render_count(Locale::En, &plain, "1.0"), "1");
    assert_eq!(render_count(Locale::En, &plain, "2.5"), "2.5");
}

#[test]
fn exact_cases_override_cldr_categories() {
    let english =
        single("{count, plural, =1 {exact one} =2 {exact two} one {rule one} other {rule other}}");
    assert_eq!(render_count(Locale::En, &english, "1"), "exact one");
    assert_eq!(render_count(Locale::En, &english, "2"), "exact two");
    assert_eq!(render_count(Locale::En, &english, "3"), "rule other");

    let arabic = single(
        "{count, plural, =2 {exact two} one {rule one} two {rule two} few {rule few} many {rule many} other {rule other}}",
    );
    assert_eq!(render_count(Locale::Ar, &arabic, "2"), "exact two");
    assert_eq!(render_count(Locale::Ar, &arabic, "1"), "rule one");
    assert_eq!(render_count(Locale::Ar, &arabic, "3"), "rule few");
}

#[test]
fn english_selectordinal_matches_cldr() {
    let catalog = single("{place, selectordinal, one {#st} two {#nd} few {#rd} other {#th}}");
    for (value, expected) in [
        ("1", "1st"),
        ("2", "2nd"),
        ("3", "3rd"),
        ("4", "4th"),
        ("11", "11th"),
        ("12", "12th"),
        ("13", "13th"),
        ("21", "21st"),
        ("22", "22nd"),
        ("23", "23rd"),
    ] {
        assert_eq!(
            render_key(Locale::En, &catalog, "k", &[("place", value)]),
            expected
        );
    }
}

#[test]
fn russian_and_arabic_ordinals_fall_back_to_other() {
    let russian = single(
        "{place, selectordinal, one {category=one} two {category=two} few {category=few} many {category=many} other {category=other}}",
    );
    for value in ["1", "2", "3", "5", "11", "21", "22", "23"] {
        assert_eq!(
            render_key(Locale::Ru, &russian, "k", &[("place", value)]),
            "category=other"
        );
    }

    let arabic = single(
        "{place, selectordinal, one {category=one} two {category=two} few {category=few} many {category=many} other {category=other}}",
    );
    for value in ["1", "2", "3", "10", "11", "99", "100", "103"] {
        assert_eq!(
            render_key(Locale::Ar, &arabic, "k", &[("place", value)]),
            "category=other"
        );
    }
}

#[test]
fn full_case_sets_render_exact_strings() {
    let english = single("{count, plural, one {# chat} other {# chats}}");
    for (count, expected) in [("1", "1 chat"), ("2", "2 chats"), ("0", "0 chats")] {
        assert_eq!(render_count(Locale::En, &english, count), expected);
    }

    let russian = single("{count, plural, one {# чат} few {# чата} many {# чатов} other {# чата}}");
    for (count, expected) in [
        ("1", "1 чат"),
        ("2", "2 чата"),
        ("5", "5 чатов"),
        ("11", "11 чатов"),
        ("21", "21 чат"),
        ("22", "22 чата"),
        ("25", "25 чатов"),
        ("101", "101 чат"),
        ("111", "111 чатов"),
        ("1.5", "1.5 чата"),
    ] {
        assert_eq!(render_count(Locale::Ru, &russian, count), expected);
    }

    let arabic = single(
        "{count, plural, zero {لا محادثات} one {محادثة واحدة} two {محادثتان} few {# محادثات} many {# محادثة} other {# محادثة}}",
    );
    for (count, expected) in [
        ("0", "لا محادثات"),
        ("1", "محادثة واحدة"),
        ("2", "محادثتان"),
        ("3", "3 محادثات"),
        ("10", "10 محادثات"),
        ("11", "11 محادثة"),
        ("99", "99 محادثة"),
        ("100", "100 محادثة"),
        ("101", "101 محادثة"),
        ("103", "103 محادثات"),
    ] {
        assert_eq!(render_count(Locale::Ar, &arabic, count), expected);
    }
}

#[test]
fn placeholders_and_plain_text_render_verbatim() {
    let plain = single("Save changes");
    assert_eq!(render_key(Locale::Ar, &plain, "k", &[]), "Save changes");

    let greeting = single("Hello, {name}!");
    assert_eq!(
        render_key(Locale::En, &greeting, "k", &[("name", "Egor")]),
        "Hello, Egor!"
    );

    let russian = single("Привет, {name}. Как дела?");
    assert_eq!(
        render_key(Locale::Ru, &russian, "k", &[("name", "Егор")]),
        "Привет, Егор. Как дела?"
    );

    let arabic = single("مرحبا، {name}!");
    assert_eq!(
        render_key(Locale::Ar, &arabic, "k", &[("name", "Flora")]),
        "مرحبا، Flora!"
    );

    let two = single("{first} {last} ({first})");
    assert_eq!(
        render_key(
            Locale::En,
            &two,
            "k",
            &[("first", "Ada"), ("last", "Lovelace")]
        ),
        "Ada Lovelace (Ada)"
    );

    let nested = single("{count, plural, one {{name} has # file} other {{name} has # files}}");
    assert_eq!(
        render_key(Locale::En, &nested, "k", &[("count", "1"), ("name", "Ada")]),
        "Ada has 1 file"
    );
    assert_eq!(
        render_key(Locale::En, &nested, "k", &[("count", "2"), ("name", "Ada")]),
        "Ada has 2 files"
    );
}

#[test]
fn fallback_renders_the_english_catalog_with_english_rules() {
    let english = single("{count, plural, one {# item} other {# items}}");
    let russian = Catalog::new();
    for (count, expected) in [
        ("1", "1 item"),
        ("2", "2 items"),
        ("5", "5 items"),
        ("21", "21 items"),
    ] {
        assert_eq!(
            render_with_fallback(
                Locale::Ru,
                &russian,
                Some(&english),
                "k",
                &[("count", count)]
            )
            .expect("fallback renders the English catalog"),
            expected
        );
    }

    let localized = single("{count, plural, one {# предмет} other {# предметов}}");
    assert_eq!(
        render_with_fallback(
            Locale::Ru,
            &localized,
            Some(&english),
            "k",
            &[("count", "1")]
        )
        .expect("present key wins over the fallback"),
        "1 предмет"
    );
}

#[test]
fn fallback_is_limited_to_russian_and_absent_keys_are_errors() {
    let english = single("{count, plural, one {# item} other {# items}}");

    let arabic = Catalog::new();
    assert!(matches!(
        render_with_fallback(Locale::Ar, &arabic, Some(&english), "k", &[("count", "1")]),
        Err(I18nError::MissingKey(_))
    ));

    assert!(matches!(
        render_with_fallback(Locale::Ru, &arabic, Some(&english), "absent", &[]),
        Err(I18nError::MissingKey(_))
    ));

    let empty = Catalog::new();
    assert!(matches!(
        render_with_fallback(Locale::En, &empty, Some(&english), "k", &[]),
        Err(I18nError::MissingKey(_))
    ));
}

#[test]
fn missing_placeholders_and_non_numeric_plural_arguments_are_errors() {
    let plural = single("{count, plural, one {one} other {other}}");
    assert!(matches!(
        render(Locale::En, &plural, "k", &[]),
        Err(I18nError::MissingPlaceholder(name, key)) if name == "count" && key == "k"
    ));
    assert!(matches!(
        render(Locale::Ru, &plural, "k", &[("count", "много")]),
        Err(I18nError::InvalidNumber(name, key)) if name == "count" && key == "k"
    ));

    let greeting = single("Hi, {name}!");
    assert!(matches!(
        render(Locale::En, &greeting, "k", &[]),
        Err(I18nError::MissingPlaceholder(name, _)) if name == "name"
    ));
}
