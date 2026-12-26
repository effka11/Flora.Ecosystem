//! Parsing, validation and generation for the `design/*.json` machine SoT.
//!
//! `design/grid.json` and `design/colors.json` are the only sources of grid and
//! colour values (ADR-04). This module turns them into the checked-in Rust
//! constants, CSS variables and native Kotlin/Swift mirrors under `generated/`;
//! a drift test compares the files with a fresh regeneration.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde::Deserialize;
use thiserror::Error;

use crate::{GRID_FINE_PX, GRID_PRIMARY_PX, GRID_WEB_COLS, GRID_WEB_ROWS};

/// Error produced while reading or validating a design document.
#[derive(Debug, Error)]
pub enum DesignError {
    /// The JSON could not be decoded.
    #[error("design json: {0}")]
    Json(#[from] serde_json::Error),
    /// The document decoded but violates the SoT contract.
    #[error("design invalid: {0}")]
    Invalid(String),
}

/// Grid quantum and canvas templates (`design/grid.json`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GridDoc {
    /// SoT schema version; only `1` is accepted.
    pub version: u32,
    /// 5/15 CSS-px quantum.
    pub quantum: Quantum,
    /// Web family: fixed 128x63 canvas and the allowed scale ladder.
    pub web: WebGrid,
    /// Mobile family: scale templates with short-side thresholds.
    pub mobile: MobileGrid,
    /// Closed `--flora-sPx-N` ladder (N at `s = 1`).
    pub spx_ladder: Vec<u32>,
}

/// Primary and fine cell sizes at `s = 1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Quantum {
    /// Secondary cell in CSS px.
    pub fine_px: u32,
    /// Primary cell in CSS px; must be exactly `3 * finePx`.
    pub primary_px: u32,
}

/// Web grid canvas at `s = 1`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WebGrid {
    /// Columns of the reference canvas.
    pub cols: u32,
    /// Rows of the reference canvas.
    pub rows: u32,
    /// Allowed scales; every `finePx * s` and `primaryPx * s` must be an integer.
    pub scales: Vec<f64>,
}

/// Mobile template list.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MobileGrid {
    /// Ordered templates; `minShortSide` must be non-decreasing and start at zero.
    pub templates: Vec<MobileTemplate>,
}

/// One mobile grid template.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MobileTemplate {
    /// Stable template id (`mobile-1-2`).
    pub id: String,
    /// Scale `s = k / 5`.
    pub scale: f64,
    /// Minimum short side in CSS px.
    pub min_short_side: u32,
}

/// Canonical theme ids in generated palette order.
pub const THEME_IDS: [&str; 3] = ["dark", "light", "flora"];

/// Colour token document (`design/colors.json`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ColorsDoc {
    /// SoT schema version; only `1` is accepted.
    pub version: u32,
    /// Brand palette (Neutral Black + Cold Silver roles).
    pub brand: Vec<ColorToken>,
    /// Service colours (signal, secondary text, on-accent).
    pub service: Vec<ColorToken>,
    /// Silver-on-black reference levels; `percent` is absent for the pinned gray.
    pub silver_levels: Vec<SilverLevel>,
    /// Full UI palettes for `dark`, `light` and `flora`.
    pub themes: Vec<ColorTheme>,
}

/// One theme palette (`themes[]` in `design/colors.json`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ColorTheme {
    /// Stable theme id: `dark`, `light` or `flora`.
    pub id: String,
    /// Dark polarity flag used for status bar and system chrome.
    pub is_dark: bool,
    /// Token palette keyed by `FloraThemeTokens` names.
    pub tokens: ThemeTokens,
}

/// Ordered `token -> hex` palette as written in `design/colors.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeTokens {
    entries: Vec<(String, String)>,
}

impl ThemeTokens {
    /// Palette entries in source order.
    #[must_use]
    pub fn entries(&self) -> &[(String, String)] {
        &self.entries
    }

    /// True when the palette declares no tokens.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl<'de> Deserialize<'de> for ThemeTokens {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct ThemeTokensVisitor;

        impl<'de> serde::de::Visitor<'de> for ThemeTokensVisitor {
            type Value = ThemeTokens;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a map of palette token names to hex colours")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut entries = Vec::new();
                while let Some((name, hex)) = map.next_entry::<String, String>()? {
                    entries.push((name, hex));
                }
                Ok(ThemeTokens { entries })
            }
        }

        deserializer.deserialize_map(ThemeTokensVisitor)
    }
}

/// One CSS colour token.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ColorToken {
    /// Camel-case token name from `documents/design/color_reference.md`.
    pub name: String,
    /// Lower-case `#rrggbb`.
    pub hex: String,
    /// CSS custom property name (`--flora-*`).
    pub css_var: String,
}

/// One silver reference level.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SilverLevel {
    /// Level name.
    pub name: String,
    /// Silver share in the mix; `None` for the pinned gray level.
    pub percent: Option<u8>,
    /// Lower-case `#rrggbb`.
    pub hex: String,
}

/// Generated grid template constant (`Copy`, no allocation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridTemplate {
    /// Stable template id.
    pub id: &'static str,
    /// Scale `s = k / 5`.
    pub scale: f64,
    /// Minimum short side; `None` for the web family.
    pub min_short_side: Option<u32>,
}

/// Generated colour token constant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorTokenDef {
    /// Token name.
    pub name: &'static str,
    /// Lower-case `#rrggbb`.
    pub hex: &'static str,
    /// CSS custom property name.
    pub css_var: &'static str,
}

/// Generated silver level constant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SilverLevelDef {
    /// Level name.
    pub name: &'static str,
    /// Silver share; `None` for the pinned gray level.
    pub percent: Option<u8>,
    /// Lower-case `#rrggbb`.
    pub hex: &'static str,
}

impl GridDoc {
    /// Decodes and validates `design/grid.json`.
    ///
    /// # Errors
    ///
    /// Returns [`DesignError`] when the JSON is malformed or the grid contract
    /// is violated (quantum, scales, templates, `sPx` ladder).
    pub fn parse(json: &str) -> Result<Self, DesignError> {
        let doc: Self = serde_json::from_str(json)?;
        doc.validate()?;
        Ok(doc)
    }

    /// Validates the grid contract.
    ///
    /// # Errors
    ///
    /// Returns [`DesignError::Invalid`] with the first violated rule.
    pub fn validate(&self) -> Result<(), DesignError> {
        if self.version != 1 {
            return Err(invalid(format!("grid version {} is not 1", self.version)));
        }
        if self.quantum.fine_px == 0 || self.quantum.primary_px != self.quantum.fine_px * 3 {
            return Err(invalid(format!(
                "quantum must satisfy primary = 3 * fine (fine={}, primary={})",
                self.quantum.fine_px, self.quantum.primary_px
            )));
        }
        if self.web.cols == 0 || self.web.rows == 0 {
            return Err(invalid("web canvas must have non-zero cols and rows"));
        }
        if self.web.scales.is_empty() {
            return Err(invalid("web.scales must not be empty"));
        }
        for scale in &self.web.scales {
            check_scale(
                *scale,
                self.quantum.fine_px,
                self.quantum.primary_px,
                "web.scales",
            )?;
        }
        if self.mobile.templates.is_empty() {
            return Err(invalid("mobile.templates must not be empty"));
        }
        let mut ids = BTreeSet::new();
        let mut previous_threshold = None;
        for template in &self.mobile.templates {
            if template.id.is_empty() {
                return Err(invalid("mobile template id must not be empty"));
            }
            if !ids.insert(template.id.as_str()) {
                return Err(invalid(format!(
                    "duplicate mobile template id {:?}",
                    template.id
                )));
            }
            check_scale(
                template.scale,
                self.quantum.fine_px,
                self.quantum.primary_px,
                "mobile.templates.scale",
            )?;
            if let Some(previous) = previous_threshold
                && template.min_short_side < previous
            {
                return Err(invalid(
                    "mobile.templates.minShortSide must be non-decreasing",
                ));
            }
            previous_threshold = Some(template.min_short_side);
        }
        if self
            .mobile
            .templates
            .first()
            .is_none_or(|template| template.min_short_side != 0)
        {
            return Err(invalid(
                "first mobile template must start at minShortSide = 0",
            ));
        }
        if self.spx_ladder.is_empty() {
            return Err(invalid("spxLadder must not be empty"));
        }
        let mut previous = 0;
        for value in &self.spx_ladder {
            if *value == 0 || *value <= previous {
                return Err(invalid(
                    "spxLadder must be strictly increasing and non-zero",
                ));
            }
            previous = *value;
        }
        Ok(())
    }
}

impl ColorsDoc {
    /// Decodes and validates `design/colors.json`.
    ///
    /// # Errors
    ///
    /// Returns [`DesignError`] when the JSON is malformed or a token violates
    /// the colour contract.
    pub fn parse(json: &str) -> Result<Self, DesignError> {
        let doc: Self = serde_json::from_str(json)?;
        doc.validate()?;
        Ok(doc)
    }

    /// Validates the colour contract.
    ///
    /// # Errors
    ///
    /// Returns [`DesignError::Invalid`] with the first violated rule.
    pub fn validate(&self) -> Result<(), DesignError> {
        if self.version != 1 {
            return Err(invalid(format!("colors version {} is not 1", self.version)));
        }
        let mut names = BTreeSet::new();
        let mut css_vars = BTreeSet::new();
        for token in self.brand.iter().chain(self.service.iter()) {
            validate_color_token(token, &mut names, &mut css_vars)?;
        }
        if self.silver_levels.is_empty() {
            return Err(invalid("silverLevels must not be empty"));
        }
        let mut levels = BTreeSet::new();
        for level in &self.silver_levels {
            if level.name.is_empty() {
                return Err(invalid("silver level name must not be empty"));
            }
            if !levels.insert(level.name.as_str()) {
                return Err(invalid(format!(
                    "duplicate silver level name {:?}",
                    level.name
                )));
            }
            validate_hex(&level.hex, &level.name)?;
            if level.percent.is_some_and(|percent| percent > 100) {
                return Err(invalid(format!(
                    "silver level {:?} percent must be <= 100",
                    level.name
                )));
            }
        }
        if self.themes.is_empty() {
            return Err(invalid("themes must not be empty"));
        }
        let mut theme_ids = BTreeSet::new();
        let mut reference_keys: Option<(String, BTreeSet<String>)> = None;
        for theme in &self.themes {
            if theme.id.is_empty() {
                return Err(invalid("theme id must not be empty"));
            }
            if !THEME_IDS.contains(&theme.id.as_str()) {
                return Err(invalid(format!("unknown theme id {:?}", theme.id)));
            }
            if !theme_ids.insert(theme.id.as_str()) {
                return Err(invalid(format!("duplicate theme id {:?}", theme.id)));
            }
            if theme.tokens.is_empty() {
                return Err(invalid(format!(
                    "theme {:?} tokens must not be empty",
                    theme.id
                )));
            }
            let mut names = BTreeSet::new();
            for (name, hex) in theme.tokens.entries() {
                if name.is_empty() {
                    return Err(invalid(format!(
                        "theme {:?} token name must not be empty",
                        theme.id
                    )));
                }
                if !names.insert(name.as_str()) {
                    return Err(invalid(format!(
                        "theme {:?} duplicate token {:?}",
                        theme.id, name
                    )));
                }
                validate_hex(hex, &format!("{}.{name}", theme.id))?;
            }
            let keys: BTreeSet<String> = names.into_iter().map(str::to_owned).collect();
            if let Some((reference_id, reference)) = &reference_keys {
                if *reference != keys {
                    return Err(invalid(format!(
                        "theme {:?} token keys differ from theme {reference_id:?}",
                        theme.id
                    )));
                }
            } else {
                reference_keys = Some((theme.id.clone(), keys));
            }
        }
        for expected in THEME_IDS {
            if !theme_ids.contains(expected) {
                return Err(invalid(format!("missing theme {expected:?}")));
            }
        }
        Ok(())
    }
}

fn validate_color_token(
    token: &ColorToken,
    names: &mut BTreeSet<String>,
    css_vars: &mut BTreeSet<String>,
) -> Result<(), DesignError> {
    if token.name.is_empty() {
        return Err(invalid("colour token name must not be empty"));
    }
    if !names.insert(token.name.clone()) {
        return Err(invalid(format!("duplicate colour token {:?}", token.name)));
    }
    if !css_vars.insert(token.css_var.clone()) {
        return Err(invalid(format!(
            "duplicate colour css var {:?}",
            token.css_var
        )));
    }
    if !token.css_var.starts_with("--flora-") {
        return Err(invalid(format!(
            "colour token {:?} cssVar must start with --flora-",
            token.name
        )));
    }
    validate_hex(&token.hex, &token.name)
}

fn validate_hex(hex: &str, name: &str) -> Result<(), DesignError> {
    let valid = hex.len() == 7
        && hex.starts_with('#')
        && hex[1..]
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    if valid {
        Ok(())
    } else {
        Err(invalid(format!(
            "token {name:?} hex must be lower-case #rrggbb, got {hex:?}"
        )))
    }
}

fn check_scale(scale: f64, fine: u32, primary: u32, field: &str) -> Result<(), DesignError> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(invalid(format!("{field}: scale {scale} must be positive")));
    }
    if !is_integral(f64::from(fine) * scale) || !is_integral(f64::from(primary) * scale) {
        return Err(invalid(format!(
            "{field}: scale {scale} does not keep integer {fine}/{primary} CSS px"
        )));
    }
    Ok(())
}

fn is_integral(value: f64) -> bool {
    (value - value.round()).abs() <= 1e-9
}

fn invalid(message: impl Into<String>) -> DesignError {
    DesignError::Invalid(message.into())
}

/// `round(n * s)` for extra-grid sizes, mirroring the TS `sPx`.
///
/// # Panics
///
/// Panics when `s` is not finite or not positive; design scales are validated
/// before they reach this function.
#[must_use]
pub fn spx(n: u32, s: f64) -> u32 {
    assert!(s.is_finite() && s > 0.0, "grid scale must be positive");
    (f64::from(n) * s).round() as u32
}

/// Primary cell step (`15 * s`) in CSS px.
#[must_use]
pub fn grid_step(s: f64) -> u32 {
    spx(GRID_PRIMARY_PX, s)
}

/// Fine cell step (`5 * s`) in CSS px.
#[must_use]
pub fn grid_step_fine(s: f64) -> u32 {
    spx(GRID_FINE_PX, s)
}

/// Web canvas size (`cols * step`, `rows * step`) at scale `s`.
#[must_use]
pub fn web_canvas_size(s: f64) -> (u32, u32) {
    let step = grid_step(s);
    (GRID_WEB_COLS * step, GRID_WEB_ROWS * step)
}

/// Renders `generated/tokens.css` from the two design documents.
#[must_use]
pub fn generate_tokens_css(grid: &GridDoc, colors: &ColorsDoc) -> String {
    let mut css = String::new();
    css.push_str("/* @generated by flora-tokens-generate; sources: design/grid.json, design/colors.json. */\n");
    css.push_str(":root {\n");
    let _ = writeln!(css, "  --flora-grid-step: {}px;", grid.quantum.primary_px);
    let _ = writeln!(css, "  --flora-grid-step-fine: {}px;", grid.quantum.fine_px);
    css.push_str("  --flora-grid-s: 1;\n");
    for value in &grid.spx_ladder {
        let _ = writeln!(css, "  --flora-sPx-{value}: {value}px;");
    }
    let _ = writeln!(
        css,
        "  --flora-frame-width: calc({} * var(--flora-grid-step));",
        grid.web.cols
    );
    let _ = writeln!(
        css,
        "  --flora-frame-height: calc({} * var(--flora-grid-step));",
        grid.web.rows
    );
    for token in colors.brand.iter().chain(colors.service.iter()) {
        let _ = writeln!(css, "  {}: {};", token.css_var, token.hex);
    }
    css.push_str("}\n");
    css
}

/// Renders `generated/design_tokens.rs` from the two design documents.
#[must_use]
pub fn generate_design_rust(grid: &GridDoc, colors: &ColorsDoc) -> String {
    let mut out = String::new();
    out.push_str(
        "// @generated by flora-tokens-generate; sources: design/grid.json, design/colors.json.\n",
    );
    out.push_str("// Do not edit: `cargo test -p flora-tokens` fails on drift.\n\n");
    let _ = writeln!(
        out,
        "pub const GRID_FINE_PX: u32 = {};",
        grid.quantum.fine_px
    );
    let _ = writeln!(
        out,
        "pub const GRID_PRIMARY_PX: u32 = {};",
        grid.quantum.primary_px
    );
    let _ = writeln!(out, "pub const GRID_WEB_COLS: u32 = {};", grid.web.cols);
    let _ = writeln!(out, "pub const GRID_WEB_ROWS: u32 = {};", grid.web.rows);
    let scales = list_floats(&grid.web.scales);
    let _ = writeln!(
        out,
        "pub const GRID_WEB_SCALES: [f64; {}] = [{scales}];\n",
        grid.web.scales.len()
    );
    let _ = writeln!(
        out,
        "pub const GRID_MOBILE_TEMPLATES: [GridTemplate; {}] = [",
        grid.mobile.templates.len()
    );
    for template in &grid.mobile.templates {
        let _ = writeln!(
            out,
            "    GridTemplate {{ id: {:?}, scale: {}, min_short_side: Some({}) }},",
            template.id,
            format_float(template.scale),
            template.min_short_side
        );
    }
    out.push_str("];\n\n");
    let ladder = list_ints(&grid.spx_ladder);
    let _ = writeln!(
        out,
        "pub const SPX_LADDER: [u32; {}] = [{ladder}];\n",
        grid.spx_ladder.len()
    );
    let all_tokens: Vec<&ColorToken> = colors.brand.iter().chain(colors.service.iter()).collect();
    let _ = writeln!(
        out,
        "pub const COLOR_TOKENS: [ColorTokenDef; {}] = [",
        all_tokens.len()
    );
    for token in &all_tokens {
        let _ = writeln!(
            out,
            "    ColorTokenDef {{ name: {:?}, hex: {:?}, css_var: {:?} }},",
            token.name, token.hex, token.css_var
        );
    }
    out.push_str("];\n\n");
    for token in &all_tokens {
        let _ = writeln!(
            out,
            "pub const COLOR_{}: &str = {:?};",
            upper_snake(&token.name),
            token.hex
        );
    }
    out.push('\n');
    let _ = writeln!(
        out,
        "pub const SILVER_LEVELS: [SilverLevelDef; {}] = [",
        colors.silver_levels.len()
    );
    for level in &colors.silver_levels {
        let percent = match level.percent {
            Some(value) => format!("Some({value})"),
            None => "None".to_string(),
        };
        let _ = writeln!(
            out,
            "    SilverLevelDef {{ name: {:?}, percent: {percent}, hex: {:?} }},",
            level.name, level.hex
        );
    }
    out.push_str("];\n");
    out
}

/// Renders `generated/design_tokens.kt` from the two design documents.
#[must_use]
pub fn generate_design_kotlin(grid: &GridDoc, colors: &ColorsDoc) -> String {
    let mut out = String::new();
    out.push_str(
        "// @generated by flora-tokens-generate; sources: design/grid.json, design/colors.json.\n",
    );
    out.push_str("// Do not edit: `cargo test -p flora-tokens` fails on drift.\n\n");
    out.push_str("package social.flora.tokens\n\n");
    out.push_str("object FloraDesignTokens {\n");
    let _ = writeln!(
        out,
        "    const val GRID_FINE_PX: Int = {}",
        grid.quantum.fine_px
    );
    let _ = writeln!(
        out,
        "    const val GRID_PRIMARY_PX: Int = {}",
        grid.quantum.primary_px
    );
    let _ = writeln!(out, "    const val GRID_WEB_COLS: Int = {}", grid.web.cols);
    let _ = writeln!(out, "    const val GRID_WEB_ROWS: Int = {}", grid.web.rows);
    let _ = writeln!(
        out,
        "    val GRID_WEB_SCALES: DoubleArray = doubleArrayOf({})",
        list_floats(&grid.web.scales)
    );
    out.push_str("    val GRID_MOBILE_TEMPLATES: List<FloraGridTemplate> = listOf(\n");
    for template in &grid.mobile.templates {
        let _ = writeln!(
            out,
            "        FloraGridTemplate(\"{}\", {}, {}),",
            escape_literal(&template.id),
            format_float(template.scale),
            template.min_short_side
        );
    }
    out.push_str("    )\n");
    let _ = writeln!(
        out,
        "    val SPX_LADDER: IntArray = intArrayOf({})",
        list_ints(&grid.spx_ladder)
    );
    let all_tokens: Vec<&ColorToken> = colors.brand.iter().chain(colors.service.iter()).collect();
    for token in &all_tokens {
        let _ = writeln!(
            out,
            "    const val COLOR_{}: String = \"{}\"",
            upper_snake(&token.name),
            escape_literal(&token.hex)
        );
    }
    out.push_str("    val COLOR_TOKENS: List<FloraColorToken> = listOf(\n");
    for token in &all_tokens {
        let _ = writeln!(
            out,
            "        FloraColorToken(\"{}\", \"{}\", \"{}\"),",
            escape_literal(&token.name),
            escape_literal(&token.hex),
            escape_literal(&token.css_var)
        );
    }
    out.push_str("    )\n");
    out.push_str("    val SILVER_LEVELS: List<FloraSilverLevel> = listOf(\n");
    for level in &colors.silver_levels {
        let percent = match level.percent {
            Some(value) => value.to_string(),
            None => "null".to_string(),
        };
        let _ = writeln!(
            out,
            "        FloraSilverLevel(\"{}\", {percent}, \"{}\"),",
            escape_literal(&level.name),
            escape_literal(&level.hex)
        );
    }
    out.push_str("    )\n");
    out.push_str("    val FLORA_THEME_PALETTES: Map<String, FloraThemePalette> = linkedMapOf(\n");
    for id in THEME_IDS {
        let Some(theme) = colors.themes.iter().find(|theme| theme.id == id) else {
            continue;
        };
        let _ = writeln!(
            out,
            "        \"{}\" to FloraThemePalette(",
            escape_literal(&theme.id)
        );
        let _ = writeln!(out, "            id = \"{}\",", escape_literal(&theme.id));
        let _ = writeln!(out, "            isDark = {},", theme.is_dark);
        out.push_str("            tokens = linkedMapOf(\n");
        for (name, hex) in theme.tokens.entries() {
            let _ = writeln!(
                out,
                "                \"{}\" to \"{}\",",
                escape_literal(name),
                escape_literal(hex)
            );
        }
        out.push_str("            ),\n");
        out.push_str("        ),\n");
    }
    out.push_str("    )\n");
    out.push_str("}\n\n");
    out.push_str(
        "data class FloraColorToken(val name: String, val hex: String, val cssVar: String)\n\n",
    );
    out.push_str(
        "data class FloraSilverLevel(val name: String, val percent: Int?, val hex: String)\n\n",
    );
    out.push_str(
        "data class FloraGridTemplate(val id: String, val scale: Double, val minShortSide: Int)\n\n",
    );
    out.push_str(
        "data class FloraThemePalette(val id: String, val isDark: Boolean, val tokens: Map<String, String>)\n",
    );
    out
}

/// Renders `generated/design_tokens.swift` from the two design documents.
#[must_use]
pub fn generate_design_swift(grid: &GridDoc, colors: &ColorsDoc) -> String {
    let mut out = String::new();
    out.push_str(
        "// @generated by flora-tokens-generate; sources: design/grid.json, design/colors.json.\n",
    );
    out.push_str("// Do not edit: `cargo test -p flora-tokens` fails on drift.\n");
    out.push_str("// Names mirror generated/design_tokens.rs.\n\n");
    out.push_str("public enum FloraDesignTokens {\n");
    let _ = writeln!(
        out,
        "    public static let GRID_FINE_PX: Int = {}",
        grid.quantum.fine_px
    );
    let _ = writeln!(
        out,
        "    public static let GRID_PRIMARY_PX: Int = {}",
        grid.quantum.primary_px
    );
    let _ = writeln!(
        out,
        "    public static let GRID_WEB_COLS: Int = {}",
        grid.web.cols
    );
    let _ = writeln!(
        out,
        "    public static let GRID_WEB_ROWS: Int = {}",
        grid.web.rows
    );
    let _ = writeln!(
        out,
        "    public static let GRID_WEB_SCALES: [Double] = [{}]",
        list_floats(&grid.web.scales)
    );
    out.push_str("    public static let GRID_MOBILE_TEMPLATES: [FloraGridTemplate] = [\n");
    for template in &grid.mobile.templates {
        let _ = writeln!(
            out,
            "        FloraGridTemplate(id: \"{}\", scale: {}, minShortSide: {}),",
            escape_literal(&template.id),
            format_float(template.scale),
            template.min_short_side
        );
    }
    out.push_str("    ]\n");
    let _ = writeln!(
        out,
        "    public static let SPX_LADDER: [Int] = [{}]",
        list_ints(&grid.spx_ladder)
    );
    let all_tokens: Vec<&ColorToken> = colors.brand.iter().chain(colors.service.iter()).collect();
    for token in &all_tokens {
        let _ = writeln!(
            out,
            "    public static let COLOR_{}: String = \"{}\"",
            upper_snake(&token.name),
            escape_literal(&token.hex)
        );
    }
    out.push_str("    public static let COLOR_TOKENS: [FloraColorToken] = [\n");
    for token in &all_tokens {
        let _ = writeln!(
            out,
            "        FloraColorToken(name: \"{}\", hex: \"{}\", cssVar: \"{}\"),",
            escape_literal(&token.name),
            escape_literal(&token.hex),
            escape_literal(&token.css_var)
        );
    }
    out.push_str("    ]\n");
    out.push_str("    public static let SILVER_LEVELS: [FloraSilverLevel] = [\n");
    for level in &colors.silver_levels {
        let percent = match level.percent {
            Some(value) => value.to_string(),
            None => "nil".to_string(),
        };
        let _ = writeln!(
            out,
            "        FloraSilverLevel(name: \"{}\", percent: {percent}, hex: \"{}\"),",
            escape_literal(&level.name),
            escape_literal(&level.hex)
        );
    }
    out.push_str("    ]\n");
    out.push_str("}\n\n");
    out.push_str(concat!(
        "public struct FloraColorToken: Equatable {\n",
        "    public let name: String\n",
        "    public let hex: String\n",
        "    public let cssVar: String\n",
        "\n",
        "    public init(name: String, hex: String, cssVar: String) {\n",
        "        self.name = name\n",
        "        self.hex = hex\n",
        "        self.cssVar = cssVar\n",
        "    }\n",
        "}\n\n",
    ));
    out.push_str(concat!(
        "public struct FloraSilverLevel: Equatable {\n",
        "    public let name: String\n",
        "    public let percent: Int?\n",
        "    public let hex: String\n",
        "\n",
        "    public init(name: String, percent: Int?, hex: String) {\n",
        "        self.name = name\n",
        "        self.percent = percent\n",
        "        self.hex = hex\n",
        "    }\n",
        "}\n\n",
    ));
    out.push_str(concat!(
        "public struct FloraGridTemplate: Equatable {\n",
        "    public let id: String\n",
        "    public let scale: Double\n",
        "    public let minShortSide: Int\n",
        "\n",
        "    public init(id: String, scale: Double, minShortSide: Int) {\n",
        "        self.id = id\n",
        "        self.scale = scale\n",
        "        self.minShortSide = minShortSide\n",
        "    }\n",
        "}\n",
    ));
    out
}

/// `camelCase` -> `UPPER_SNAKE` for generated constant names.
#[must_use]
pub fn upper_snake(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (index, ch) in name.chars().enumerate() {
        if ch.is_ascii_uppercase() && index > 0 {
            out.push('_');
        }
        out.push(ch.to_ascii_uppercase());
    }
    out
}

fn format_float(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.1}")
    } else {
        format!("{value}")
    }
}

fn list_floats(values: &[f64]) -> String {
    values
        .iter()
        .map(|value| format_float(*value))
        .collect::<Vec<_>>()
        .join(", ")
}

fn list_ints(values: &[u32]) -> String {
    values
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DESIGN_COLORS_JSON, DESIGN_GRID_JSON};

    fn docs() -> (GridDoc, ColorsDoc) {
        (
            GridDoc::parse(DESIGN_GRID_JSON).expect("grid.json"),
            ColorsDoc::parse(DESIGN_COLORS_JSON).expect("colors.json"),
        )
    }

    #[test]
    fn kotlin_and_swift_design_generators_render_grid_and_colors() {
        let (grid, colors) = docs();
        let kotlin = generate_design_kotlin(&grid, &colors);
        let swift = generate_design_swift(&grid, &colors);

        for header in [
            "// @generated by flora-tokens-generate; sources: design/grid.json, design/colors.json.",
            "// Do not edit: `cargo test -p flora-tokens` fails on drift.",
        ] {
            assert!(kotlin.contains(header), "kotlin header {header}");
            assert!(swift.contains(header), "swift header {header}");
        }
        assert!(kotlin.starts_with(
            "// @generated by flora-tokens-generate; sources: design/grid.json, design/colors.json."
        ));
        assert!(swift.starts_with(
            "// @generated by flora-tokens-generate; sources: design/grid.json, design/colors.json."
        ));
        assert!(kotlin.contains("package social.flora.tokens"));
        assert!(kotlin.contains("object FloraDesignTokens {"));
        assert!(kotlin.contains(
            "data class FloraColorToken(val name: String, val hex: String, val cssVar: String)"
        ));
        assert!(kotlin.contains(
            "data class FloraSilverLevel(val name: String, val percent: Int?, val hex: String)"
        ));
        assert!(kotlin.contains(
            "data class FloraGridTemplate(val id: String, val scale: Double, val minShortSide: Int)"
        ));
        assert!(kotlin.contains(
            "data class FloraThemePalette(val id: String, val isDark: Boolean, val tokens: Map<String, String>)"
        ));
        assert!(
            kotlin.contains(
                "val FLORA_THEME_PALETTES: Map<String, FloraThemePalette> = linkedMapOf("
            )
        );

        assert!(swift.contains("public enum FloraDesignTokens {"));
        assert!(swift.contains("public struct FloraColorToken: Equatable {"));
        assert!(swift.contains("public struct FloraSilverLevel: Equatable {"));
        assert!(swift.contains("public struct FloraGridTemplate: Equatable {"));
        assert!(swift.contains("public init(name: String, hex: String, cssVar: String) {"));
        assert!(swift.contains("public init(name: String, percent: Int?, hex: String) {"));
        assert!(swift.contains("public init(id: String, scale: Double, minShortSide: Int) {"));
        assert!(swift.contains("        self.minShortSide = minShortSide"));

        assert!(kotlin.contains("const val GRID_FINE_PX: Int = 5"));
        assert!(kotlin.contains("const val GRID_PRIMARY_PX: Int = 15"));
        assert!(swift.contains("public static let GRID_FINE_PX: Int = 5"));
        assert!(swift.contains("public static let GRID_PRIMARY_PX: Int = 15"));
        assert!(kotlin.contains("val SPX_LADDER: IntArray = intArrayOf(2, 3, 4, 6"));
        assert!(swift.contains("public static let SPX_LADDER: [Int] = [2, 3, 4, 6"));
        assert!(kotlin.contains("const val COLOR_BG: String = \"#0a0a0a\""));
        assert!(swift.contains("public static let COLOR_BG: String = \"#0a0a0a\""));
        assert!(kotlin.contains("val COLOR_TOKENS: List<FloraColorToken> = listOf("));
        assert!(swift.contains("public static let COLOR_TOKENS: [FloraColorToken] = ["));
        assert!(kotlin.contains("val SILVER_LEVELS: List<FloraSilverLevel> = listOf("));
        assert!(swift.contains("public static let SILVER_LEVELS: [FloraSilverLevel] = ["));

        assert!(kotlin.contains("FloraSilverLevel(\"silver100\", 100, \"#dde2e8\")"));
        assert!(kotlin.contains("FloraSilverLevel(\"gray\", null, \"#979a9e\")"));
        assert!(
            swift.contains("FloraSilverLevel(name: \"silver100\", percent: 100, hex: \"#dde2e8\")")
        );
        assert!(swift.contains("FloraSilverLevel(name: \"gray\", percent: nil, hex: \"#979a9e\")"));

        assert!(kotlin.contains("FloraGridTemplate(\"mobile-1-2\", 1.2, 768)"));
        assert!(kotlin.contains("FloraGridTemplate(\"mobile-1-4\", 1.4, 1024)"));
        assert!(swift.contains("FloraGridTemplate(id: \"mobile-1\", scale: 1.0, minShortSide: 0)"));
        assert!(
            swift.contains("FloraGridTemplate(id: \"mobile-1-4\", scale: 1.4, minShortSide: 1024)")
        );
        assert!(kotlin.contains("        \"dark\" to FloraThemePalette("));
        assert!(kotlin.contains("            id = \"dark\",\n            isDark = true,"));
        assert!(kotlin.contains("                \"bg\" to \"#0a0a0a\","));
        assert!(kotlin.contains("        \"light\" to FloraThemePalette("));
        assert!(kotlin.contains("            id = \"light\",\n            isDark = false,"));
        assert!(kotlin.contains("                \"bg\" to \"#f3f5f8\","));
        assert!(kotlin.contains("        \"flora\" to FloraThemePalette("));
        assert!(kotlin.contains("            id = \"flora\",\n            isDark = true,"));
        assert!(kotlin.contains("                \"greenLight\" to \"#a4d18a\","));
    }

    #[test]
    fn kotlin_and_swift_design_color_names_match() {
        let (grid, colors) = docs();
        let kotlin = generate_design_kotlin(&grid, &colors);
        let swift = generate_design_swift(&grid, &colors);
        let expected: Vec<String> = colors
            .brand
            .iter()
            .chain(colors.service.iter())
            .map(|token| upper_snake(&token.name))
            .collect();
        assert_eq!(
            color_const_names(&kotlin, "    const val COLOR_"),
            expected,
            "kotlin individual color constants"
        );
        assert_eq!(
            color_const_names(&swift, "    public static let COLOR_"),
            expected,
            "swift individual color constants"
        );
    }

    fn color_const_names(source: &str, prefix: &str) -> Vec<String> {
        source
            .lines()
            .filter_map(|line| line.strip_prefix(prefix))
            .filter_map(|rest| rest.split(':').next())
            // The token-list constant shares the `COLOR_` prefix.
            .filter(|name| *name != "TOKENS")
            .map(str::to_owned)
            .collect()
    }
}
