//! ICU MessageFormat 1 subset: catalog loading, closed-construct validation,
//! key/plural parity and typed-key generation.
//!
//! The closed list is documented in `i18n/readme.md`: plain text, `{name}`
//! placeholders, `plural`/`selectordinal` with CLDR categories, `#` inside
//! plural cases. `select`, number/date/time arguments and markup are rejected.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use thiserror::Error;

/// Error produced while loading or validating i18n catalogs.
#[derive(Debug, Error)]
pub enum I18nError {
    /// The catalog JSON could not be decoded.
    #[error("i18n json: {0}")]
    Json(#[from] serde_json::Error),
    /// A message violates the closed MF1 subset.
    #[error("i18n message {key:?}: {message}")]
    Parse {
        /// Message key.
        key: String,
        /// Parser detail.
        message: String,
    },
    /// Cross-locale parity failed.
    #[error("i18n parity: {0}")]
    Parity(String),
}

/// One locale catalog: flat `key -> ICU message` map.
pub type Catalog = BTreeMap<String, String>;

/// Decodes one catalog file.
///
/// # Errors
///
/// Returns [`I18nError::Json`] when the file is not a flat JSON object.
pub fn parse_catalog(json: &str) -> Result<Catalog, I18nError> {
    let catalog: Catalog = serde_json::from_str(json)?;
    Ok(catalog)
}

/// Decodes and merges several catalog files of one locale.
///
/// # Errors
///
/// Returns [`I18nError::Json`] when a file is not a flat JSON object and
/// [`I18nError::Parity`] when different files define the same key.
pub fn parse_catalogs(json_docs: &[&str]) -> Result<Catalog, I18nError> {
    let mut merged = Catalog::new();
    for json in json_docs {
        for (key, source) in parse_catalog(json)? {
            if merged.insert(key.clone(), source).is_some() {
                return Err(I18nError::Parity(format!(
                    "duplicate i18n key {key:?} across catalog files"
                )));
            }
        }
    }
    Ok(merged)
}

/// Parsed message facts used by the parity gate.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessageFacts {
    /// Placeholder names, including plural selector variables.
    pub placeholders: BTreeSet<String>,
    /// Plural variable -> non-exact categories used in its cases.
    pub plural_categories: BTreeMap<String, BTreeSet<String>>,
}

/// One parsed message part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessagePart {
    /// Literal text.
    Text(String),
    /// `{name}` placeholder.
    Placeholder(String),
    /// `plural` / `selectordinal` argument.
    Plural {
        /// Selector variable.
        var: String,
        /// `true` for `selectordinal`.
        ordinal: bool,
        /// ICU `offset`.
        offset: u32,
        /// Selector -> case body.
        cases: BTreeMap<String, Vec<MessagePart>>,
    },
    /// `#` inside a plural/selectordinal case body.
    Pound,
}

/// Parses one message and returns its facts.
///
/// # Errors
///
/// Returns [`I18nError::Parse`] when the message leaves the closed subset.
pub fn parse_message(
    key: &str,
    source: &str,
) -> Result<(Vec<MessagePart>, MessageFacts), I18nError> {
    let mut parser = Parser::new(source);
    let parts = parser.parse_top().map_err(|message| I18nError::Parse {
        key: key.to_string(),
        message,
    })?;
    let mut facts = MessageFacts::default();
    collect_facts(&parts, &mut facts);
    Ok((parts, facts))
}

/// Validates a set of catalogs against each other.
///
/// The first catalog is the reference (`en` by convention). Key sets and
/// placeholder sets must match across locales, and every `plural` must carry
/// the CLDR categories required by its locale.
///
/// # Errors
///
/// Returns [`I18nError`] on parse errors or parity violations.
pub fn validate_catalogs(catalogs: &[(&str, &Catalog)]) -> Result<(), I18nError> {
    let Some((reference_locale, reference)) = catalogs.first().copied() else {
        return Err(I18nError::Parity("no catalogs".to_string()));
    };
    let mut facts_by_locale: BTreeMap<&str, BTreeMap<String, MessageFacts>> = BTreeMap::new();
    for (locale, catalog) in catalogs {
        let mut facts = BTreeMap::new();
        for (key, message) in catalog.iter() {
            let (_, message_facts) = parse_message(key, message)?;
            facts.insert(key.clone(), message_facts);
        }
        facts_by_locale.insert(locale, facts);
    }
    let reference_keys: BTreeSet<&String> = reference.keys().collect();
    for (locale, catalog) in catalogs {
        let keys: BTreeSet<&String> = catalog.keys().collect();
        if let Some(missing) = reference_keys.difference(&keys).next() {
            return Err(I18nError::Parity(format!(
                "{locale} is missing key {missing:?}"
            )));
        }
        if let Some(extra) = keys.difference(&reference_keys).next() {
            return Err(I18nError::Parity(format!(
                "{locale} has extra key {extra:?}"
            )));
        }
        let locale_facts = facts_by_locale
            .get(locale)
            .ok_or_else(|| I18nError::Parity(format!("no facts for {locale}")))?;
        for (key, reference_facts) in facts_by_locale
            .get(reference_locale)
            .ok_or_else(|| I18nError::Parity("no reference facts".to_string()))?
        {
            let facts = locale_facts
                .get(key)
                .ok_or_else(|| I18nError::Parity(format!("{locale} has no facts for {key:?}")))?;
            if facts.placeholders != reference_facts.placeholders {
                return Err(I18nError::Parity(format!(
                    "{locale} {key:?}: placeholders {:?} != {:?}",
                    facts.placeholders, reference_facts.placeholders
                )));
            }
            let required = required_plural_categories(locale);
            for (var, categories) in &facts.plural_categories {
                for category in required {
                    if !categories.contains(*category) {
                        return Err(I18nError::Parity(format!(
                            "{locale} {key:?}: plural {var:?} is missing category {category:?}"
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

/// CLDR plural categories required by the scaffold locales.
#[must_use]
pub fn required_plural_categories(locale: &str) -> &'static [&'static str] {
    match locale {
        "en" => &["one", "other"],
        "ru" => &["one", "few", "many", "other"],
        "ar" => &["zero", "one", "two", "few", "many", "other"],
        _ => &["other"],
    }
}

/// Renders `generated/i18n_keys.rs` from validated catalogs.
///
/// # Errors
///
/// Returns [`I18nError`] when catalogs fail parity or key names collide.
pub fn generate_i18n_rust(catalogs: &[(&str, &Catalog)]) -> Result<String, I18nError> {
    validate_catalogs(catalogs)?;
    let Some((_, reference)) = catalogs.first().copied() else {
        return Err(I18nError::Parity("no catalogs".to_string()));
    };
    let locales: BTreeSet<&str> = catalogs.iter().map(|(locale, _)| *locale).collect();
    let mut out = String::new();
    out.push_str("// @generated by flora-tokens-generate; sources: i18n/<locale>/*.json.\n");
    out.push_str("// Do not edit: `cargo test -p flora-tokens` fails on drift.\n\n");
    let _ = writeln!(
        out,
        "pub const LOCALES: [&str; {}] = [{}];",
        locales.len(),
        locales
            .iter()
            .map(|locale| format!("{locale:?}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let keys: Vec<&String> = reference.keys().collect();
    let _ = writeln!(
        out,
        "pub static ALL_KEYS: [&str; {}] = [{}];\n",
        keys.len(),
        keys.iter()
            .map(|key| format!("{key:?}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    for (key, name) in typed_key_bindings(reference)? {
        let _ = writeln!(out, "pub const {name}: &str = {key:?};");
    }
    Ok(out)
}

/// Renders `generated/i18n_keys.kt` from validated catalogs.
///
/// # Errors
///
/// Returns [`I18nError`] when catalogs fail parity or key names collide.
pub fn generate_i18n_kotlin(catalogs: &[(&str, &Catalog)]) -> Result<String, I18nError> {
    validate_catalogs(catalogs)?;
    let Some((_, reference)) = catalogs.first().copied() else {
        return Err(I18nError::Parity("no catalogs".to_string()));
    };
    let locales: BTreeSet<&str> = catalogs.iter().map(|(locale, _)| *locale).collect();
    let mut out = String::new();
    out.push_str("// @generated by flora-tokens-generate; sources: i18n/<locale>/*.json.\n");
    out.push_str("// Do not edit: `cargo test -p flora-tokens` fails on drift.\n\n");
    out.push_str("package social.flora.i18n\n\n");
    out.push_str("object FloraI18nKeys {\n");
    let _ = writeln!(
        out,
        "    val LOCALES: List<String> = listOf({})",
        quoted_list(locales.iter().copied())
    );
    let keys: Vec<&str> = reference.keys().map(String::as_str).collect();
    let _ = writeln!(
        out,
        "    val ALL_KEYS: List<String> = listOf({})",
        quoted_list(keys.iter().copied())
    );
    for (key, name) in typed_key_bindings(reference)? {
        let _ = writeln!(
            out,
            "    const val {name}: String = \"{}\"",
            escape_literal(key)
        );
    }
    out.push_str("}\n");
    Ok(out)
}

/// Renders `generated/i18n_keys.swift` from validated catalogs.
///
/// # Errors
///
/// Returns [`I18nError`] when catalogs fail parity or key names collide.
pub fn generate_i18n_swift(catalogs: &[(&str, &Catalog)]) -> Result<String, I18nError> {
    validate_catalogs(catalogs)?;
    let Some((_, reference)) = catalogs.first().copied() else {
        return Err(I18nError::Parity("no catalogs".to_string()));
    };
    let locales: BTreeSet<&str> = catalogs.iter().map(|(locale, _)| *locale).collect();
    let mut out = String::new();
    out.push_str("// @generated by flora-tokens-generate; sources: i18n/<locale>/*.json.\n");
    out.push_str("// Do not edit: `cargo test -p flora-tokens` fails on drift.\n");
    out.push_str("// Constant names mirror generated/i18n_keys.rs.\n\n");
    out.push_str("public enum FloraI18nKeys {\n");
    let _ = writeln!(
        out,
        "    public static let LOCALES: [String] = [{}]",
        quoted_list(locales.iter().copied())
    );
    let keys: Vec<&str> = reference.keys().map(String::as_str).collect();
    let _ = writeln!(
        out,
        "    public static let ALL_KEYS: [String] = [{}]",
        quoted_list(keys.iter().copied())
    );
    for (key, name) in typed_key_bindings(reference)? {
        let _ = writeln!(
            out,
            "    public static let {name}: String = \"{}\"",
            escape_literal(key)
        );
    }
    out.push_str("}\n");
    Ok(out)
}

/// Maps reference keys to unique constant names in sorted key order.
fn typed_key_bindings(reference: &Catalog) -> Result<Vec<(&str, String)>, I18nError> {
    let mut names = BTreeSet::new();
    let mut bindings = Vec::with_capacity(reference.len());
    for key in reference.keys() {
        let name = key_const_name(key);
        if !names.insert(name.clone()) {
            return Err(I18nError::Parity(format!(
                "key constant collision for {key:?} -> {name}"
            )));
        }
        bindings.push((key.as_str(), name));
    }
    Ok(bindings)
}

/// Escapes a value for a double-quoted Kotlin or Swift string literal.
fn escape_literal(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            other => escaped.push(other),
        }
    }
    escaped
}

fn quoted_list<'a>(values: impl IntoIterator<Item = &'a str>) -> String {
    values
        .into_iter()
        .map(|value| format!("\"{}\"", escape_literal(value)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `chat.items.count` -> `CHAT_ITEMS_COUNT`.
#[must_use]
pub fn key_const_name(key: &str) -> String {
    let mut name = String::with_capacity(key.len());
    let mut previous_underscore = true;
    for ch in key.chars() {
        if ch.is_ascii_alphanumeric() {
            name.push(ch.to_ascii_uppercase());
            previous_underscore = false;
        } else if !previous_underscore {
            name.push('_');
            previous_underscore = true;
        }
    }
    while name.ends_with('_') {
        name.pop();
    }
    if name
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_digit())
    {
        name.insert_str(0, "KEY_");
    }
    name
}

fn collect_facts(parts: &[MessagePart], facts: &mut MessageFacts) {
    for part in parts {
        match part {
            MessagePart::Text(_) => {}
            MessagePart::Pound => {}
            MessagePart::Placeholder(name) => {
                facts.placeholders.insert(name.clone());
            }
            MessagePart::Plural { var, cases, .. } => {
                facts.placeholders.insert(var.clone());
                let entry = facts.plural_categories.entry(var.clone()).or_default();
                for selector in cases.keys() {
                    if !selector.starts_with('=') {
                        entry.insert(selector.clone());
                    }
                }
                for body in cases.values() {
                    collect_facts(body, facts);
                }
            }
        }
    }
}

const ALLOWED_CATEGORIES: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn new(source: &str) -> Self {
        Self {
            chars: source.chars().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek();
        if ch.is_some() {
            self.pos += 1;
        }
        ch
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, expected: char) -> Result<(), String> {
        match self.bump() {
            Some(ch) if ch == expected => Ok(()),
            Some(ch) => Err(format!("expected {expected:?}, got {ch:?}")),
            None => Err(format!("expected {expected:?}, got end of message")),
        }
    }

    fn parse_top(&mut self) -> Result<Vec<MessagePart>, String> {
        let parts = self.parse_parts(false, false)?;
        if self.peek().is_some() {
            return Err(format!("unexpected trailing input at {}", self.pos));
        }
        Ok(parts)
    }

    fn parse_parts(
        &mut self,
        in_plural: bool,
        stop_at_brace: bool,
    ) -> Result<Vec<MessagePart>, String> {
        let mut parts = Vec::new();
        let mut text = String::new();
        loop {
            match self.peek() {
                None => {
                    if stop_at_brace {
                        return Err("unclosed case body".to_string());
                    }
                    push_text(&mut parts, &mut text);
                    return Ok(parts);
                }
                Some('}') => {
                    if !stop_at_brace {
                        return Err("unexpected '}'".to_string());
                    }
                    self.bump();
                    push_text(&mut parts, &mut text);
                    return Ok(parts);
                }
                Some('{') => {
                    push_text(&mut parts, &mut text);
                    self.bump();
                    parts.push(self.parse_argument()?);
                }
                Some('<' | '>') => {
                    return Err("markup is not allowed in messages".to_string());
                }
                Some('#') => {
                    if !in_plural {
                        return Err("'#' is only allowed inside plural cases".to_string());
                    }
                    push_text(&mut parts, &mut text);
                    parts.push(MessagePart::Pound);
                    self.bump();
                }
                Some(ch) => {
                    text.push(ch);
                    self.bump();
                }
            }
        }
    }

    fn parse_argument(&mut self) -> Result<MessagePart, String> {
        self.skip_ws();
        let var = self.parse_identifier()?;
        self.skip_ws();
        if self.peek() == Some('}') {
            self.bump();
            return Ok(MessagePart::Placeholder(var));
        }
        self.expect(',')?;
        self.skip_ws();
        let kind = self.parse_identifier()?;
        let ordinal = match kind.as_str() {
            "plural" => false,
            "selectordinal" => true,
            other => {
                return Err(format!(
                    "unsupported argument type {other:?}; only plural/selectordinal are allowed"
                ));
            }
        };
        self.expect(',')?;
        self.skip_ws();
        let mut offset = 0_u32;
        if self.starts_with_keyword("offset") {
            let _ = self.parse_identifier()?;
            self.expect(':')?;
            self.skip_ws();
            offset = self.parse_number()?;
            self.skip_ws();
            if self.peek() == Some(',') {
                self.bump();
                self.skip_ws();
            }
        }
        let mut cases = BTreeMap::new();
        loop {
            self.skip_ws();
            if self.peek().is_none() {
                return Err("unclosed plural argument".to_string());
            }
            if self.peek() == Some('}') {
                self.bump();
                break;
            }
            let selector = self.parse_selector()?;
            self.skip_ws();
            self.expect('{')?;
            let body = self.parse_parts(true, true)?;
            if cases.insert(selector.clone(), body).is_some() {
                return Err(format!("duplicate selector {selector:?}"));
            }
        }
        if !cases.contains_key("other") {
            return Err("plural/selectordinal requires an 'other' case".to_string());
        }
        Ok(MessagePart::Plural {
            var,
            ordinal,
            offset,
            cases,
        })
    }

    fn starts_with_keyword(&self, keyword: &str) -> bool {
        let mut index = self.pos;
        for expected in keyword.chars() {
            if self.chars.get(index).copied() != Some(expected) {
                return false;
            }
            index += 1;
        }
        !self
            .chars
            .get(index)
            .is_some_and(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
    }

    fn parse_selector(&mut self) -> Result<String, String> {
        if self.peek() == Some('=') {
            self.bump();
            let value = self.parse_number()?;
            return Ok(format!("={value}"));
        }
        let category = self.parse_identifier()?;
        if !ALLOWED_CATEGORIES.contains(&category.as_str()) {
            return Err(format!(
                "unknown category {category:?}; allowed: {ALLOWED_CATEGORIES:?}"
            ));
        }
        Ok(category)
    }

    fn parse_number(&mut self) -> Result<u32, String> {
        let mut value = 0_u32;
        let mut digits = 0;
        while let Some(ch) = self.peek() {
            let Some(digit) = ch.to_digit(10) else {
                break;
            };
            value = value
                .checked_mul(10)
                .and_then(|current| current.checked_add(digit))
                .ok_or_else(|| "number overflow".to_string())?;
            digits += 1;
            self.pos += 1;
        }
        if digits == 0 {
            return Err("expected a number".to_string());
        }
        Ok(value)
    }

    fn parse_identifier(&mut self) -> Result<String, String> {
        let Some(first) = self.peek() else {
            return Err("expected an identifier, got end of message".to_string());
        };
        if !(first.is_ascii_alphabetic() || first == '_') {
            return Err(format!(
                "identifier must start with an ASCII letter or '_', got {first:?}"
            ));
        }
        let mut name = String::new();
        while let Some(ch) = self.peek() {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                name.push(ch);
                self.pos += 1;
            } else {
                break;
            }
        }
        Ok(name)
    }
}

fn push_text(parts: &mut Vec<MessagePart>, text: &mut String) {
    if !text.is_empty() {
        parts.push(MessagePart::Text(std::mem::take(text)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plural_and_collects_facts() {
        let (_, facts) = parse_message(
            "chat.items.count",
            "{count, plural, =0 {No chats} one {# chat} other {# chats}}",
        )
        .expect("plural parses");
        assert_eq!(
            facts.placeholders,
            BTreeSet::from(["count".to_string()]),
            "plural variable is a placeholder"
        );
        let categories = facts
            .plural_categories
            .get("count")
            .expect("plural recorded");
        assert!(categories.contains("one"));
        assert!(categories.contains("other"));
        assert!(!categories.contains("=0"), "exact cases are not categories");
    }

    #[test]
    fn parses_selectordinal_with_offset() {
        let (parts, facts) = parse_message(
            "rank.place",
            "{place, selectordinal, offset:1 one {#st} two {#nd} few {#rd} other {#th}}",
        )
        .expect("selectordinal parses");
        assert!(facts.placeholders.contains("place"));
        let plural = parts
            .iter()
            .find_map(|part| match part {
                MessagePart::Plural { offset, cases, .. } => Some((*offset, cases)),
                _ => None,
            })
            .expect("plural part");
        assert_eq!(plural.0, 1);
        assert!(
            plural.1["one"].contains(&MessagePart::Pound),
            "# is a structured node inside a case body"
        );
    }

    #[test]
    fn rejects_unsupported_constructs() {
        for (message, needle) in [
            (
                "{kind, select, a {A} other {B}}",
                "unsupported argument type",
            ),
            ("{count, number}", "unsupported argument type"),
            ("<b>bold</b>", "markup"),
            ("# outside", "only allowed inside plural"),
            ("{count, plural, one {# one}}", "'other' case"),
            (
                "{count, plural, lots {# many} other {#}}",
                "unknown category",
            ),
            (
                "{count, plural, one {#} other {#}",
                "unclosed plural argument",
            ),
        ] {
            let error = parse_message("k", message).expect_err(message);
            assert!(
                format!("{error}").contains(needle),
                "message {message:?}: {error}"
            );
        }
    }

    #[test]
    fn kotlin_and_swift_generators_render_typed_keys() {
        let en = Catalog::from([
            ("common.save".to_string(), "Save".to_string()),
            ("a11y.skip".to_string(), "Skip to content".to_string()),
        ]);
        let ru = Catalog::from([
            ("common.save".to_string(), "Сохранить".to_string()),
            ("a11y.skip".to_string(), "Перейти к содержимому".to_string()),
        ]);
        let catalogs = [("en", &en), ("ru", &ru)];

        let kotlin = generate_i18n_kotlin(&catalogs).expect("kotlin keys");
        assert!(kotlin.contains("package social.flora.i18n"));
        assert!(kotlin.contains("object FloraI18nKeys {"));
        assert!(kotlin.contains("val LOCALES: List<String> = listOf(\"en\", \"ru\")"));
        assert!(
            kotlin.contains("val ALL_KEYS: List<String> = listOf(\"a11y.skip\", \"common.save\")")
        );
        assert!(kotlin.contains("const val COMMON_SAVE: String = \"common.save\""));

        let swift = generate_i18n_swift(&catalogs).expect("swift keys");
        assert!(swift.contains("public enum FloraI18nKeys {"));
        assert!(swift.contains("public static let LOCALES: [String] = [\"en\", \"ru\"]"));
        assert!(
            swift.contains(
                "public static let ALL_KEYS: [String] = [\"a11y.skip\", \"common.save\"]"
            )
        );
        assert!(swift.contains("public static let COMMON_SAVE: String = \"common.save\""));

        let bindings = typed_key_bindings(&en).expect("bindings");
        assert_eq!(bindings.len(), en.len());
        for (key, name) in bindings {
            assert!(
                kotlin.contains(&format!("const val {name}: String = \"{key}\"")),
                "kotlin constant {name}"
            );
            assert!(
                swift.contains(&format!("public static let {name}: String = \"{key}\"")),
                "swift constant {name}"
            );
        }
    }

    #[test]
    fn kotlin_and_swift_generators_report_key_constant_collisions() {
        let en = Catalog::from([
            ("a.b".to_string(), "A".to_string()),
            ("a-b".to_string(), "B".to_string()),
        ]);
        let catalogs = [("en", &en)];
        for error in [
            generate_i18n_kotlin(&catalogs).expect_err("kotlin collision"),
            generate_i18n_swift(&catalogs).expect_err("swift collision"),
        ] {
            assert!(format!("{error}").contains("key constant collision"));
        }
    }

    #[test]
    fn key_const_names_are_stable() {
        assert_eq!(key_const_name("common.save"), "COMMON_SAVE");
        assert_eq!(key_const_name("chat.items.count"), "CHAT_ITEMS_COUNT");
        assert_eq!(key_const_name("3d.view"), "KEY_3D_VIEW");
        assert_eq!(key_const_name("trailing."), "TRAILING");
    }

    #[test]
    fn parity_reports_missing_category() {
        let en = Catalog::from([(
            "chat.items.count".to_string(),
            "{count, plural, one {# chat} other {# chats}}".to_string(),
        )]);
        let ru = Catalog::from([(
            "chat.items.count".to_string(),
            "{count, plural, one {# чат} other {# чата}}".to_string(),
        )]);
        let error =
            validate_catalogs(&[("en", &en), ("ru", &ru)]).expect_err("ru plural incomplete");
        assert!(format!("{error}").contains("missing category"));
    }
}
