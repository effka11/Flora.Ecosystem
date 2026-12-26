//! Deterministic placement artifacts generated from the client trellis SoT.
//!
//! [`generate_trellis_css`], [`generate_trellis_kotlin`] and
//! [`generate_trellis_swift`] render every **declared** box of every authored
//! layout. Boxes resolved by [`flora_trellis::resolve`] at the platform
//! `k_min` carry their inclusive cell rectangle; repeat templates and their
//! subtree are declaration-only because their rows depend on the live window.
//!
//! The law is `documents/design/client_trellis.md` §5/§8; the drift gate
//! compares these artifacts with the checked-in `generated/trellis.*` files.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use flora_trellis::{BoxKind, BoxNode, CellsRect, RepeatAxis, resolve};

use crate::{AuthoredLayout, PlatformName, TrellisSources};

const CSS_HEADER: &str = "/* Generated from design/layout SoT by flora-tokens; do not edit. */";
const CODE_HEADER: &str = "// Generated from design/layout SoT by flora-tokens; do not edit.";

/// Maximum number of box entries emitted per generated Kotlin chunk function.
///
/// A JVM method is capped at 64 KiB of bytecode; the full SoT holds far more
/// boxes than one `<clinit>` method can construct, so `boxes` is assembled
/// from bounded helper functions.
pub const TRELLIS_BOX_CHUNK_SIZE: usize = 64;

const KOTLIN_HARD_KEYWORDS: [&str; 28] = [
    "as",
    "break",
    "class",
    "continue",
    "do",
    "else",
    "false",
    "for",
    "fun",
    "if",
    "in",
    "interface",
    "is",
    "null",
    "object",
    "package",
    "return",
    "super",
    "this",
    "throw",
    "true",
    "try",
    "typealias",
    "typeof",
    "val",
    "var",
    "when",
    "while",
];

const KOTLIN_FIELDS: [(&str, &str); 25] = [
    ("platform", "String"),
    ("surface", "String"),
    ("id", "String"),
    ("parent", "String?"),
    ("kind", "String"),
    ("anchorLeft", "Int?"),
    ("anchorTop", "Int?"),
    ("anchorRight", "Int?"),
    ("anchorBottom", "Int?"),
    ("sizeWidth", "Int?"),
    ("sizeHeight", "Int?"),
    ("gap", "Int"),
    ("repeatAxis", "String?"),
    ("repeatItem", "String?"),
    ("repeatItemH", "Int?"),
    ("repeatGap", "Int?"),
    ("repeatFill", "Boolean?"),
    ("nudgeLeft", "Int"),
    ("nudgeTop", "Int"),
    ("nudgeRight", "Int"),
    ("nudgeBottom", "Int"),
    ("cellsLeft", "Int?"),
    ("cellsTop", "Int?"),
    ("cellsRight", "Int?"),
    ("cellsBottom", "Int?"),
];

const SWIFT_FIELDS: [(&str, &str); 25] = [
    ("platform", "String"),
    ("surface", "String"),
    ("id", "String"),
    ("parent", "String?"),
    ("kind", "String"),
    ("anchorLeft", "Int?"),
    ("anchorTop", "Int?"),
    ("anchorRight", "Int?"),
    ("anchorBottom", "Int?"),
    ("sizeWidth", "Int?"),
    ("sizeHeight", "Int?"),
    ("gap", "Int"),
    ("repeatAxis", "String?"),
    ("repeatItem", "String?"),
    ("repeatItemH", "Int?"),
    ("repeatGap", "Int?"),
    ("repeatFill", "Bool?"),
    ("nudgeLeft", "Int"),
    ("nudgeTop", "Int"),
    ("nudgeRight", "Int"),
    ("nudgeBottom", "Int"),
    ("cellsLeft", "Int?"),
    ("cellsTop", "Int?"),
    ("cellsRight", "Int?"),
    ("cellsBottom", "Int?"),
];

/// One declared box with its optional resolved cell rectangle.
struct BoxRecord<'a> {
    platform: PlatformName,
    surface: &'a str,
    node: &'a BoxNode,
    cells: Option<CellsRect>,
    item_h: Option<i32>,
}

/// Renders `generated/trellis.css` from the placement SoT.
#[must_use]
pub fn generate_trellis_css(sources: &TrellisSources) -> String {
    let mut css = String::from(CSS_HEADER);
    css.push('\n');
    for (index, record) in box_records(sources).iter().enumerate() {
        if index > 0 {
            css.push('\n');
        }
        let node = record.node;
        let _ = writeln!(
            css,
            ".flora-trellis-{}-{}-{} {{",
            record.platform.as_str(),
            record.surface,
            node.id
        );
        if let Some(cells) = record.cells {
            let _ = writeln!(
                css,
                "  grid-column: {} / span {};",
                cells.left + 1,
                cells.right - cells.left + 1
            );
            let _ = writeln!(
                css,
                "  grid-row: {} / span {};",
                cells.top + 1,
                cells.bottom - cells.top + 1
            );
        }
        let _ = writeln!(css, "  --flora-trellis-kind: {};", kind_name(node.kind));
        let _ = writeln!(css, "  --flora-trellis-gap: {};", node.gap);
        write_css_declarations(&mut css, node, record.item_h);
        css.push_str("}\n");
    }
    css
}

/// Renders `generated/trellis.kt` from the placement SoT.
#[must_use]
pub fn generate_trellis_kotlin(sources: &TrellisSources) -> String {
    let records = box_records(sources);
    let mut kotlin = String::from(CODE_HEADER);
    kotlin.push_str(
        "\n\npackage social.flora.tokens\n\nobject FloraTrellis {\n    data class Box(\n",
    );
    for (name, kind) in KOTLIN_FIELDS {
        let _ = writeln!(kotlin, "        val {name}: {kind},");
    }
    kotlin.push_str("    )\n\n");
    if records.is_empty() {
        kotlin.push_str("    val boxes: List<Box> = listOf()\n\n");
    } else {
        let chunk_count = records.chunks(TRELLIS_BOX_CHUNK_SIZE).len();
        kotlin.push_str("    val boxes: List<Box> = buildList {\n");
        for index in 0..chunk_count {
            let _ = writeln!(kotlin, "        addAll(boxesChunk{index}())");
        }
        kotlin.push_str("    }\n\n");
    }
    kotlin.push_str(
        "    fun box(platform: String, surface: String, id: String): Box? =\n        boxes.firstOrNull { it.platform == platform && it.surface == surface && it.id == id }\n",
    );
    if !records.is_empty() {
        kotlin.push('\n');
        write_kotlin_accessors(&mut kotlin, &records);
        kotlin.push('\n');
        for (index, chunk) in records.chunks(TRELLIS_BOX_CHUNK_SIZE).enumerate() {
            if index > 0 {
                kotlin.push('\n');
            }
            let _ = writeln!(
                kotlin,
                "    private fun boxesChunk{index}(): List<Box> = listOf("
            );
            for record in chunk {
                let _ = writeln!(
                    kotlin,
                    "        Box({}),",
                    field_values(record, "null").join(", ")
                );
            }
            kotlin.push_str("    )\n");
        }
    }
    kotlin.push_str("}\n");
    kotlin
}

/// Writes typed per-platform, per-surface box accessors.
///
/// Each accessor is a getter so `<clinit>` stays bounded; nested object
/// members cannot see outer object members unqualified, so lookups go through
/// `FloraTrellis.box`.
fn write_kotlin_accessors(kotlin: &mut String, records: &[BoxRecord<'_>]) {
    let mut platforms: BTreeMap<PlatformName, BTreeMap<String, Vec<&BoxRecord<'_>>>> =
        BTreeMap::new();
    for record in records {
        platforms
            .entry(record.platform)
            .or_default()
            .entry(record.surface.to_owned())
            .or_default()
            .push(record);
    }
    for (platform, surfaces) in platforms {
        let _ = writeln!(kotlin, "    object {} {{", platform_type_name(platform));
        let mut used_surfaces = BTreeSet::new();
        for (surface, surface_records) in surfaces {
            let surface_name = unique_kotlin_name(&pascal_case(&surface), &mut used_surfaces);
            let _ = writeln!(kotlin, "        object {surface_name} {{");
            let mut used_properties = BTreeSet::new();
            for record in surface_records {
                let property =
                    unique_kotlin_name(&camel_case(&record.node.id), &mut used_properties);
                let _ = writeln!(
                    kotlin,
                    "            val {property}: Box get() = FloraTrellis.box({}, {}, {})!!",
                    quoted(record.platform.as_str()),
                    quoted(record.surface),
                    quoted(&record.node.id),
                );
            }
            kotlin.push_str("        }\n");
        }
        kotlin.push_str("    }\n");
    }
}

/// Deterministic Kotlin member name: the first free numeric suffix resolves a
/// collision, and hard keywords are escaped with backticks.
fn unique_kotlin_name(base: &str, used: &mut BTreeSet<String>) -> String {
    let mut candidate = base.to_owned();
    let mut suffix = 2;
    while !used.insert(candidate.clone()) {
        candidate = format!("{base}{suffix}");
        suffix += 1;
    }
    if KOTLIN_HARD_KEYWORDS.contains(&candidate.as_str()) {
        format!("`{candidate}`")
    } else {
        candidate
    }
}

fn platform_type_name(platform: PlatformName) -> &'static str {
    match platform {
        PlatformName::Web => "Web",
        PlatformName::Gov => "Gov",
        PlatformName::Mobile => "Mobile",
    }
}

fn camel_case(id: &str) -> String {
    let mut name = String::new();
    for (index, part) in id.split('_').filter(|part| !part.is_empty()).enumerate() {
        let mut chars = part.chars();
        let Some(first) = chars.next() else {
            continue;
        };
        if index == 0 {
            name.extend(first.to_lowercase());
        } else {
            name.extend(first.to_uppercase());
        }
        name.push_str(chars.as_str());
    }
    ensure_kotlin_identifier(name)
}

fn pascal_case(id: &str) -> String {
    let mut name = String::new();
    for part in id.split('_').filter(|part| !part.is_empty()) {
        let mut chars = part.chars();
        let Some(first) = chars.next() else {
            continue;
        };
        name.extend(first.to_uppercase());
        name.push_str(chars.as_str());
    }
    ensure_kotlin_identifier(name)
}

fn ensure_kotlin_identifier(mut name: String) -> String {
    if name.is_empty() {
        name.push('_');
    }
    if name
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_digit())
    {
        name.insert(0, '_');
    }
    name
}

/// Renders `generated/trellis.swift` from the placement SoT.
#[must_use]
pub fn generate_trellis_swift(sources: &TrellisSources) -> String {
    let records = box_records(sources);
    let mut swift = String::from(CODE_HEADER);
    swift.push_str("\n\npublic struct FloraTrellisBox: Equatable {\n");
    for (name, kind) in SWIFT_FIELDS {
        let _ = writeln!(swift, "    public let {name}: {kind}");
    }
    swift.push_str("\n    public init(\n");
    for (index, (name, kind)) in SWIFT_FIELDS.iter().enumerate() {
        let comma = if index + 1 == SWIFT_FIELDS.len() {
            ""
        } else {
            ","
        };
        let _ = writeln!(swift, "        {name}: {kind}{comma}");
    }
    swift.push_str("    ) {\n");
    for (name, _) in SWIFT_FIELDS {
        let _ = writeln!(swift, "        self.{name} = {name}");
    }
    swift.push_str("    }\n}\n\npublic enum FloraTrellis {\n");
    if records.is_empty() {
        swift.push_str("    public static let boxes: [FloraTrellisBox] = []\n");
    } else {
        swift.push_str("    public static let boxes: [FloraTrellisBox] = [\n");
        for record in &records {
            let fields: Vec<String> = SWIFT_FIELDS
                .iter()
                .zip(field_values(record, "nil"))
                .map(|((name, _), value)| format!("{name}: {value}"))
                .collect();
            let _ = writeln!(swift, "        FloraTrellisBox({}),", fields.join(", "));
        }
        swift.push_str("    ]\n");
    }
    swift.push_str("}\n");
    swift
}

/// Collects declared boxes in platform order, surface name order and layout
/// declaration order.
fn box_records(sources: &TrellisSources) -> Vec<BoxRecord<'_>> {
    let mut layouts: Vec<&AuthoredLayout> = sources.layouts.iter().collect();
    layouts.sort_by(|left, right| {
        left.platform
            .cmp(&right.platform)
            .then_with(|| left.layout.surface.cmp(&right.layout.surface))
    });

    let mut records = Vec::new();
    for authored in layouts {
        let layout = &authored.layout;
        let k = sources.k_min.for_platform(layout.platform);
        // `load_trellis` validates every authored layout at exactly this `k`,
        // so a resolved SoT always yields cells; a failed resolve degrades to
        // declaration-only output instead of aborting generation.
        let resolved = resolve(layout, k).ok();
        let mut item_heights = BTreeMap::new();
        for candidate in &layout.boxes {
            if let Some(repeat) = &candidate.repeat {
                item_heights.insert(repeat.item.as_str(), repeat.item_h);
            }
        }
        for node in &layout.boxes {
            let cells = resolved
                .as_ref()
                .and_then(|resolved| {
                    resolved
                        .boxes
                        .iter()
                        .find(|resolved_box| resolved_box.id == node.id)
                })
                .map(|resolved_box| resolved_box.cells);
            records.push(BoxRecord {
                platform: authored.platform,
                surface: &layout.surface,
                node,
                cells,
                item_h: item_heights.get(node.id.as_str()).copied(),
            });
        }
    }
    records
}

/// Writes the declared anchor/size/repeat fields and non-zero nudges.
fn write_css_declarations(css: &mut String, node: &BoxNode, item_h: Option<i32>) {
    for (suffix, value) in [
        ("left", node.anchor.left),
        ("top", node.anchor.top),
        ("right", node.anchor.right),
        ("bottom", node.anchor.bottom),
    ] {
        if let Some(value) = value {
            let _ = writeln!(css, "  --flora-trellis-anchor-{suffix}: {value};");
        }
    }
    if let Some(width) = node.span.width {
        let _ = writeln!(css, "  --flora-trellis-size-w: {width};");
    }
    if let Some(height) = node.span.height {
        let _ = writeln!(css, "  --flora-trellis-size-h: {height};");
    }
    if let Some(item_h) = item_h {
        let _ = writeln!(css, "  --flora-trellis-item-h: {item_h};");
    }
    if let Some(repeat) = &node.repeat {
        let _ = writeln!(
            css,
            "  --flora-trellis-repeat-axis: {};",
            axis_name(repeat.axis)
        );
        let _ = writeln!(css, "  --flora-trellis-repeat-item: {};", repeat.item);
        let _ = writeln!(css, "  --flora-trellis-repeat-item-h: {};", repeat.item_h);
        let _ = writeln!(css, "  --flora-trellis-repeat-gap: {};", repeat.gap);
        let _ = writeln!(css, "  --flora-trellis-repeat-fill: {};", repeat.fill);
    }
    let nudge = node.nudge.as_ref();
    for (suffix, value) in [
        ("left", nudge.map_or(0, |nudge| nudge.left)),
        ("top", nudge.map_or(0, |nudge| nudge.top)),
        ("right", nudge.map_or(0, |nudge| nudge.right)),
        ("bottom", nudge.map_or(0, |nudge| nudge.bottom)),
    ] {
        if value != 0 {
            let _ = writeln!(css, "  --flora-trellis-nudge-{suffix}: {value}px;");
        }
    }
}

/// Positional field values shared by the Kotlin and Swift record renderers.
fn field_values(record: &BoxRecord<'_>, null: &str) -> [String; 25] {
    let node = record.node;
    let repeat = node.repeat.as_ref();
    let nudge = node.nudge.as_ref();
    let cells = record.cells;
    [
        quoted(record.platform.as_str()),
        quoted(record.surface),
        quoted(&node.id),
        optional_string(node.parent.as_deref(), null),
        quoted(kind_name(node.kind)),
        optional_int(node.anchor.left, null),
        optional_int(node.anchor.top, null),
        optional_int(node.anchor.right, null),
        optional_int(node.anchor.bottom, null),
        optional_int(node.span.width, null),
        optional_int(node.span.height, null),
        node.gap.to_string(),
        optional_string(repeat.map(|repeat| axis_name(repeat.axis)), null),
        optional_string(repeat.map(|repeat| repeat.item.as_str()), null),
        optional_int(repeat.map(|repeat| repeat.item_h), null),
        optional_int(repeat.map(|repeat| repeat.gap), null),
        optional_bool(repeat.map(|repeat| repeat.fill), null),
        nudge.map_or(0, |nudge| nudge.left).to_string(),
        nudge.map_or(0, |nudge| nudge.top).to_string(),
        nudge.map_or(0, |nudge| nudge.right).to_string(),
        nudge.map_or(0, |nudge| nudge.bottom).to_string(),
        optional_int(cells.map(|cells| cells.left), null),
        optional_int(cells.map(|cells| cells.top), null),
        optional_int(cells.map(|cells| cells.right), null),
        optional_int(cells.map(|cells| cells.bottom), null),
    ]
}

fn optional_int(value: Option<i32>, null: &str) -> String {
    value.map_or_else(|| null.to_owned(), |value| value.to_string())
}

fn optional_string(value: Option<&str>, null: &str) -> String {
    value.map_or_else(|| null.to_owned(), quoted)
}

fn optional_bool(value: Option<bool>, null: &str) -> String {
    value.map_or_else(|| null.to_owned(), |value| value.to_string())
}

fn quoted(value: &str) -> String {
    format!("\"{}\"", escape_string(value))
}

fn escape_string(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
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

fn kind_name(kind: BoxKind) -> &'static str {
    match kind {
        BoxKind::Container => "container",
        BoxKind::Content => "content",
        BoxKind::Decor => "decor",
        BoxKind::Overlay => "overlay",
    }
}

fn axis_name(axis: RepeatAxis) -> &'static str {
    match axis {
        RepeatAxis::X => "x",
        RepeatAxis::Y => "y",
    }
}
