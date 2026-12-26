//! Theme palette SoT tests: JSON <-> generated Kotlin parity and validation.

use flora_tokens::{
    ColorsDoc, DESIGN_COLORS_JSON, DESIGN_GRID_JSON, DesignError, GridDoc, THEME_IDS,
    generate_design_kotlin,
};
use serde_json::Value;

struct KotlinTheme {
    id: String,
    is_dark: bool,
    tokens: Vec<(String, String)>,
}

#[test]
fn themes_json_matches_generated_kotlin() {
    let colors = ColorsDoc::parse(DESIGN_COLORS_JSON).expect("colors.json");
    let ids: Vec<&str> = colors
        .themes
        .iter()
        .map(|theme| theme.id.as_str())
        .collect();
    assert_eq!(ids, THEME_IDS);

    let kotlin = include_str!("../generated/design_tokens.kt");
    assert_eq!(
        kotlin.replace("\r\n", "\n"),
        generate_design_kotlin(
            &GridDoc::parse(DESIGN_GRID_JSON).expect("grid.json"),
            &colors
        )
        .replace("\r\n", "\n"),
        "design_tokens.kt is stale; run `cargo run -p flora-tokens --bin flora-tokens-generate`"
    );

    let generated = parse_kotlin_themes(kotlin);
    assert_eq!(generated.len(), colors.themes.len());
    for (doc, rendered) in colors.themes.iter().zip(&generated) {
        assert_eq!(doc.id, rendered.id);
        assert_eq!(doc.is_dark, rendered.is_dark);
        assert_eq!(rendered.tokens.as_slice(), doc.tokens.entries());
        assert!(!rendered.tokens.is_empty(), "theme {}", doc.id);
        for (name, hex) in &rendered.tokens {
            assert!(is_lower_hex(hex), "{} {name}: {hex}", doc.id);
        }
    }
}

#[test]
fn validation_rejects_missing_theme() {
    let mut value = colors_value();
    value["themes"]
        .as_array_mut()
        .expect("themes array")
        .retain(|theme| theme["id"] != "light");
    let error = parse_colors(&value).expect_err("missing light theme");
    assert!(
        matches!(
            &error,
            DesignError::Invalid(message)
                if message.contains("missing theme") && message.contains("light")
        ),
        "{error}"
    );
}

#[test]
fn validation_rejects_bad_theme_hex() {
    for bad in ["#0A0A0A", "dde2e8", "#12345", "#gggggg", "#0a0a0a0"] {
        let mut value = colors_value();
        theme_tokens_mut(&mut value, "dark").insert("bg".to_owned(), Value::String(bad.into()));
        let error = parse_colors(&value).expect_err("bad hex must fail");
        assert!(
            matches!(&error, DesignError::Invalid(message) if message.contains("hex")),
            "{bad}: {error}"
        );
    }
}

#[test]
fn validation_rejects_mismatched_theme_token_keys() {
    let mut value = colors_value();
    theme_tokens_mut(&mut value, "flora").remove("gridLineFine");
    let error = parse_colors(&value).expect_err("missing token in flora");
    assert!(
        matches!(&error, DesignError::Invalid(message) if message.contains("token keys differ")),
        "{error}"
    );

    let mut value = colors_value();
    theme_tokens_mut(&mut value, "light")
        .insert("extra".to_owned(), Value::String("#ffffff".into()));
    let error = parse_colors(&value).expect_err("extra token in light");
    assert!(
        matches!(&error, DesignError::Invalid(message) if message.contains("token keys differ")),
        "{error}"
    );
}

#[test]
fn validation_rejects_invalid_theme_metadata() {
    let mut value = colors_value();
    theme_mut(&mut value, "flora").insert("isDark".to_owned(), Value::String("yes".into()));
    let error = parse_colors(&value).expect_err("non-bool isDark");
    assert!(matches!(error, DesignError::Json(_)), "{error}");

    let mut value = colors_value();
    *theme_tokens_mut(&mut value, "flora") = serde_json::Map::new();
    let error = parse_colors(&value).expect_err("empty tokens");
    assert!(
        matches!(&error, DesignError::Invalid(message) if message.contains("must not be empty")),
        "{error}"
    );

    let mut value = colors_value();
    theme_mut(&mut value, "flora").insert("id".to_owned(), Value::String("midnight".into()));
    let error = parse_colors(&value).expect_err("unknown theme id");
    assert!(
        matches!(&error, DesignError::Invalid(message) if message.contains("unknown theme id")),
        "{error}"
    );

    let mut value = colors_value();
    theme_mut(&mut value, "light").insert("id".to_owned(), Value::String("dark".into()));
    let error = parse_colors(&value).expect_err("duplicate theme id");
    assert!(
        matches!(&error, DesignError::Invalid(message) if message.contains("duplicate theme id")),
        "{error}"
    );
}

fn colors_value() -> Value {
    serde_json::from_str(DESIGN_COLORS_JSON).expect("colors.json value")
}

fn parse_colors(value: &Value) -> Result<ColorsDoc, DesignError> {
    ColorsDoc::parse(&value.to_string())
}

fn theme_mut<'a>(value: &'a mut Value, id: &str) -> &'a mut serde_json::Map<String, Value> {
    value["themes"]
        .as_array_mut()
        .expect("themes array")
        .iter_mut()
        .find(|theme| theme["id"] == id)
        .and_then(Value::as_object_mut)
        .expect("theme object")
}

fn theme_tokens_mut<'a>(value: &'a mut Value, id: &str) -> &'a mut serde_json::Map<String, Value> {
    theme_mut(value, id)
        .get_mut("tokens")
        .expect("tokens field")
        .as_object_mut()
        .expect("tokens object")
}

fn parse_kotlin_themes(source: &str) -> Vec<KotlinTheme> {
    let mut themes = Vec::new();
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        if line.trim() != "val FLORA_THEME_PALETTES: Map<String, FloraThemePalette> = linkedMapOf("
        {
            continue;
        }
        loop {
            let line = lines.next().expect("palette entry or map close");
            let trimmed = line.trim();
            if trimmed == ")" {
                return themes;
            }
            let id = trimmed
                .strip_prefix('"')
                .and_then(|rest| rest.strip_suffix("\" to FloraThemePalette("))
                .unwrap_or_else(|| panic!("unexpected palette line {trimmed:?}"));
            let id_line = lines.next().expect("id line").trim();
            assert_eq!(id_line, format!("id = \"{id}\","));
            let is_dark_line = lines.next().expect("isDark line").trim();
            let is_dark = is_dark_line
                .strip_prefix("isDark = ")
                .and_then(|rest| rest.strip_suffix(','))
                .and_then(|value| value.parse::<bool>().ok())
                .unwrap_or_else(|| panic!("unexpected isDark line {is_dark_line:?}"));
            assert_eq!(
                lines.next().expect("tokens opener").trim(),
                "tokens = linkedMapOf("
            );
            let mut tokens = Vec::new();
            loop {
                let token_line = lines.next().expect("token or palette close").trim();
                if token_line == ")," {
                    break;
                }
                let (name, hex) = token_line
                    .strip_prefix('"')
                    .and_then(|rest| rest.strip_suffix("\","))
                    .and_then(|rest| rest.split_once("\" to \""))
                    .unwrap_or_else(|| panic!("unexpected token line {token_line:?}"));
                tokens.push((name.to_owned(), hex.to_owned()));
            }
            assert_eq!(lines.next().expect("palette close").trim(), "),");
            themes.push(KotlinTheme {
                id: id.to_owned(),
                is_dark,
                tokens,
            });
        }
    }
    panic!("FLORA_THEME_PALETTES block not found");
}

fn is_lower_hex(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..]
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
