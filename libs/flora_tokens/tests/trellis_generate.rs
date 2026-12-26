//! Deterministic generation of the placement artifacts from a `TrellisSources`
//! assembled in memory (law example §3, ordering, empty SoT, `k_min`).

use std::path::Path;

use flora_tokens::{
    AuthoredLayout, CommittedRoutesDoc, NudgesDoc, PlatformMinimum, PlatformName, SurfacesDoc,
    TRELLIS_BOX_CHUNK_SIZE, TrellisSources, generate_trellis_css, generate_trellis_kotlin,
    generate_trellis_swift, grid_step_fine, load_trellis,
};
use flora_trellis::{
    Anchor, BoxKind, BoxNode, BoxSpan, Frame, Nudge, Platform, Repeat, RepeatAxis, SurfaceLayout,
};

fn node(id: &str, parent: Option<&str>, kind: BoxKind) -> NodeBuilder {
    NodeBuilder {
        node: BoxNode {
            id: id.to_owned(),
            parent: parent.map(str::to_owned),
            kind,
            anchor: Anchor::default(),
            span: BoxSpan::default(),
            gap: 0,
            repeat: None,
            nudge: None,
        },
    }
}

/// Incremental builder for the law example; keeps the call sites readable.
struct NodeBuilder {
    node: BoxNode,
}

impl NodeBuilder {
    fn anchor(mut self, anchor: Anchor) -> Self {
        self.node.anchor = anchor;
        self
    }

    fn span(mut self, span: BoxSpan) -> Self {
        self.node.span = span;
        self
    }

    fn gap(mut self, gap: i32) -> Self {
        self.node.gap = gap;
        self
    }

    fn repeat(mut self, repeat: Repeat) -> Self {
        self.node.repeat = Some(repeat);
        self
    }

    fn nudge(mut self, nudge: Nudge) -> Self {
        self.node.nudge = Some(nudge);
        self
    }

    fn build(self) -> BoxNode {
        self.node
    }
}

/// Law example §3 assembled into a `SurfaceLayout`.
fn law_example() -> SurfaceLayout {
    SurfaceLayout {
        surface: "feed".to_owned(),
        platform: Platform::Web,
        frame: Frame {
            cols: 384,
            rows: 189,
        },
        boxes: vec![
            node("header", None, BoxKind::Container)
                .anchor(Anchor {
                    left: Some(0),
                    top: Some(0),
                    right: Some(0),
                    bottom: None,
                })
                .span(BoxSpan {
                    width: None,
                    height: Some(12),
                })
                .gap(1)
                .build(),
            node("list", None, BoxKind::Container)
                .anchor(Anchor {
                    left: Some(1),
                    top: Some(13),
                    right: Some(1),
                    bottom: Some(1),
                })
                .gap(1)
                .repeat(Repeat {
                    axis: RepeatAxis::Y,
                    item: "post".to_owned(),
                    item_h: 30,
                    gap: 1,
                    fill: true,
                })
                .build(),
            node("post", Some("list"), BoxKind::Container)
                .anchor(Anchor {
                    left: Some(0),
                    top: None,
                    right: Some(0),
                    bottom: None,
                })
                .span(BoxSpan {
                    width: None,
                    height: Some(30),
                })
                .nudge(Nudge {
                    left: 0,
                    top: 0,
                    right: 1,
                    bottom: 0,
                    reason: "optical play-button inset".to_owned(),
                    owner: "design".to_owned(),
                })
                .build(),
            node("post_text", Some("post"), BoxKind::Content)
                .anchor(Anchor {
                    left: Some(1),
                    top: Some(3),
                    right: Some(1),
                    bottom: Some(1),
                })
                .build(),
        ],
    }
}

fn tiny_layout(surface: &str, platform: Platform) -> SurfaceLayout {
    SurfaceLayout {
        surface: surface.to_owned(),
        platform,
        frame: Frame { cols: 10, rows: 10 },
        boxes: vec![
            node("root", None, BoxKind::Container)
                .anchor(Anchor {
                    left: Some(0),
                    top: Some(0),
                    right: Some(0),
                    bottom: Some(0),
                })
                .build(),
        ],
    }
}

fn cell(id: &str, left: i32) -> BoxNode {
    node(id, Some("root"), BoxKind::Content)
        .anchor(Anchor {
            left: Some(left),
            top: Some(0),
            right: None,
            bottom: None,
        })
        .span(BoxSpan {
            width: Some(1),
            height: Some(1),
        })
        .build()
}

/// One root plus `child_count` disjoint single-cell children, large enough to
/// exceed one Kotlin chunk function.
fn wide_layout(surface: &str, child_count: usize) -> SurfaceLayout {
    let cols = i32::try_from(child_count + 4).expect("child count fits in i32");
    let mut boxes = vec![
        node("root", None, BoxKind::Container)
            .anchor(Anchor {
                left: Some(0),
                top: Some(0),
                right: Some(0),
                bottom: Some(0),
            })
            .build(),
    ];
    for index in 0..child_count {
        let left = i32::try_from(index + 1).expect("child index fits in i32");
        boxes.push(cell(&format!("cell_{index}"), left));
    }
    SurfaceLayout {
        surface: surface.to_owned(),
        platform: Platform::Web,
        frame: Frame { cols, rows: 2 },
        boxes,
    }
}

fn authored(platform: PlatformName, layout: SurfaceLayout) -> AuthoredLayout {
    AuthoredLayout {
        path: format!(
            "design/layout/{}/{}.json",
            platform.as_str(),
            layout.surface
        ),
        platform,
        layout,
    }
}

fn sources_with(layouts: Vec<AuthoredLayout>) -> TrellisSources {
    TrellisSources {
        committed_routes: CommittedRoutesDoc {
            version: 1,
            entries: Vec::new(),
        },
        surfaces: SurfacesDoc {
            version: 1,
            surfaces: Vec::new(),
            mapping: Vec::new(),
        },
        nudges: NudgesDoc {
            version: 1,
            nudges: Vec::new(),
        },
        layouts,
        k_min: PlatformMinimum {
            web: 3,
            gov: 3,
            mobile: 5,
        },
    }
}

const LAW_EXAMPLE_CSS: &str = "\
/* Generated from design/layout SoT by flora-tokens; do not edit. */
.flora-trellis-web-feed-header {
  grid-column: 1 / span 384;
  grid-row: 1 / span 12;
  --flora-trellis-kind: container;
  --flora-trellis-gap: 1;
  --flora-trellis-anchor-left: 0;
  --flora-trellis-anchor-top: 0;
  --flora-trellis-anchor-right: 0;
  --flora-trellis-size-h: 12;
}

.flora-trellis-web-feed-list {
  grid-column: 2 / span 382;
  grid-row: 14 / span 175;
  --flora-trellis-kind: container;
  --flora-trellis-gap: 1;
  --flora-trellis-anchor-left: 1;
  --flora-trellis-anchor-top: 13;
  --flora-trellis-anchor-right: 1;
  --flora-trellis-anchor-bottom: 1;
  --flora-trellis-repeat-axis: y;
  --flora-trellis-repeat-item: post;
  --flora-trellis-repeat-item-h: 30;
  --flora-trellis-repeat-gap: 1;
  --flora-trellis-repeat-fill: true;
}

.flora-trellis-web-feed-post {
  --flora-trellis-kind: container;
  --flora-trellis-gap: 0;
  --flora-trellis-anchor-left: 0;
  --flora-trellis-anchor-right: 0;
  --flora-trellis-size-h: 30;
  --flora-trellis-item-h: 30;
  --flora-trellis-nudge-right: 1px;
}

.flora-trellis-web-feed-post_text {
  --flora-trellis-kind: content;
  --flora-trellis-gap: 0;
  --flora-trellis-anchor-left: 1;
  --flora-trellis-anchor-top: 3;
  --flora-trellis-anchor-right: 1;
  --flora-trellis-anchor-bottom: 1;
}
";

const EMPTY_CSS: &str = "\
/* Generated from design/layout SoT by flora-tokens; do not edit. */
";

const EMPTY_KOTLIN: &str = "\
// Generated from design/layout SoT by flora-tokens; do not edit.

package social.flora.tokens

object FloraTrellis {
    data class Box(
        val platform: String,
        val surface: String,
        val id: String,
        val parent: String?,
        val kind: String,
        val anchorLeft: Int?,
        val anchorTop: Int?,
        val anchorRight: Int?,
        val anchorBottom: Int?,
        val sizeWidth: Int?,
        val sizeHeight: Int?,
        val gap: Int,
        val repeatAxis: String?,
        val repeatItem: String?,
        val repeatItemH: Int?,
        val repeatGap: Int?,
        val repeatFill: Boolean?,
        val nudgeLeft: Int,
        val nudgeTop: Int,
        val nudgeRight: Int,
        val nudgeBottom: Int,
        val cellsLeft: Int?,
        val cellsTop: Int?,
        val cellsRight: Int?,
        val cellsBottom: Int?,
    )

    val boxes: List<Box> = listOf()

    fun box(platform: String, surface: String, id: String): Box? =
        boxes.firstOrNull { it.platform == platform && it.surface == surface && it.id == id }
}
";

const EMPTY_SWIFT: &str = "\
// Generated from design/layout SoT by flora-tokens; do not edit.

public struct FloraTrellisBox: Equatable {
    public let platform: String
    public let surface: String
    public let id: String
    public let parent: String?
    public let kind: String
    public let anchorLeft: Int?
    public let anchorTop: Int?
    public let anchorRight: Int?
    public let anchorBottom: Int?
    public let sizeWidth: Int?
    public let sizeHeight: Int?
    public let gap: Int
    public let repeatAxis: String?
    public let repeatItem: String?
    public let repeatItemH: Int?
    public let repeatGap: Int?
    public let repeatFill: Bool?
    public let nudgeLeft: Int
    public let nudgeTop: Int
    public let nudgeRight: Int
    public let nudgeBottom: Int
    public let cellsLeft: Int?
    public let cellsTop: Int?
    public let cellsRight: Int?
    public let cellsBottom: Int?

    public init(
        platform: String,
        surface: String,
        id: String,
        parent: String?,
        kind: String,
        anchorLeft: Int?,
        anchorTop: Int?,
        anchorRight: Int?,
        anchorBottom: Int?,
        sizeWidth: Int?,
        sizeHeight: Int?,
        gap: Int,
        repeatAxis: String?,
        repeatItem: String?,
        repeatItemH: Int?,
        repeatGap: Int?,
        repeatFill: Bool?,
        nudgeLeft: Int,
        nudgeTop: Int,
        nudgeRight: Int,
        nudgeBottom: Int,
        cellsLeft: Int?,
        cellsTop: Int?,
        cellsRight: Int?,
        cellsBottom: Int?
    ) {
        self.platform = platform
        self.surface = surface
        self.id = id
        self.parent = parent
        self.kind = kind
        self.anchorLeft = anchorLeft
        self.anchorTop = anchorTop
        self.anchorRight = anchorRight
        self.anchorBottom = anchorBottom
        self.sizeWidth = sizeWidth
        self.sizeHeight = sizeHeight
        self.gap = gap
        self.repeatAxis = repeatAxis
        self.repeatItem = repeatItem
        self.repeatItemH = repeatItemH
        self.repeatGap = repeatGap
        self.repeatFill = repeatFill
        self.nudgeLeft = nudgeLeft
        self.nudgeTop = nudgeTop
        self.nudgeRight = nudgeRight
        self.nudgeBottom = nudgeBottom
        self.cellsLeft = cellsLeft
        self.cellsTop = cellsTop
        self.cellsRight = cellsRight
        self.cellsBottom = cellsBottom
    }
}

public enum FloraTrellis {
    public static let boxes: [FloraTrellisBox] = []
}
";

#[test]
fn css_places_resolved_boxes_and_skips_repeat_templates() {
    let sources = sources_with(vec![authored(PlatformName::Web, law_example())]);
    assert_eq!(generate_trellis_css(&sources), LAW_EXAMPLE_CSS);
}

#[test]
fn kotlin_and_swift_emit_declared_fields_positionally() {
    let sources = sources_with(vec![authored(PlatformName::Web, law_example())]);
    let kotlin = generate_trellis_kotlin(&sources);
    assert!(kotlin.contains("object FloraTrellis {"), "{kotlin}");
    assert!(
        kotlin.contains(
            "    val boxes: List<Box> = buildList {\n        addAll(boxesChunk0())\n    }\n"
        ),
        "{kotlin}"
    );
    assert!(
        kotlin.contains(
            "    fun box(platform: String, surface: String, id: String): Box? =\n        boxes.firstOrNull { it.platform == platform && it.surface == surface && it.id == id }\n"
        ),
        "{kotlin}"
    );
    assert!(
        kotlin.contains(
            "        object Feed {\n            val header: Box get() = FloraTrellis.box(\"web\", \"feed\", \"header\")!!\n            val list: Box get() = FloraTrellis.box(\"web\", \"feed\", \"list\")!!\n            val post: Box get() = FloraTrellis.box(\"web\", \"feed\", \"post\")!!\n            val postText: Box get() = FloraTrellis.box(\"web\", \"feed\", \"post_text\")!!\n        }\n"
        ),
        "{kotlin}"
    );
    assert!(
        kotlin.contains("    private fun boxesChunk0(): List<Box> = listOf(\n"),
        "{kotlin}"
    );
    assert!(
        kotlin.contains(
            "        Box(\"web\", \"feed\", \"header\", null, \"container\", 0, 0, 0, null, null, 12, 1, null, null, null, null, null, 0, 0, 0, 0, 0, 0, 383, 11),"
        ),
        "{kotlin}"
    );
    assert!(
        kotlin.contains(
            "        Box(\"web\", \"feed\", \"list\", null, \"container\", 1, 13, 1, 1, null, null, 1, \"y\", \"post\", 30, 1, true, 0, 0, 0, 0, 1, 13, 382, 187),"
        ),
        "{kotlin}"
    );
    assert!(
        kotlin.contains(
            "        Box(\"web\", \"feed\", \"post\", \"list\", \"container\", 0, null, 0, null, null, 30, 0, null, null, null, null, null, 0, 0, 1, 0, null, null, null, null),"
        ),
        "{kotlin}"
    );
    assert!(
        kotlin.contains(
            "        Box(\"web\", \"feed\", \"post_text\", \"post\", \"content\", 1, 3, 1, 1, null, null, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),"
        ),
        "{kotlin}"
    );

    let swift = generate_trellis_swift(&sources);
    assert!(
        swift.contains("public struct FloraTrellisBox: Equatable {"),
        "{swift}"
    );
    assert!(swift.contains("    public let parent: String?"), "{swift}");
    assert!(
        swift.contains(
            "        FloraTrellisBox(platform: \"web\", surface: \"feed\", id: \"header\", parent: nil, kind: \"container\", anchorLeft: 0, anchorTop: 0, anchorRight: 0, anchorBottom: nil, sizeWidth: nil, sizeHeight: 12, gap: 1, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 0, cellsTop: 0, cellsRight: 383, cellsBottom: 11),"
        ),
        "{swift}"
    );
    assert!(
        swift.contains(
            "        FloraTrellisBox(platform: \"web\", surface: \"feed\", id: \"post\", parent: \"list\", kind: \"container\", anchorLeft: 0, anchorTop: nil, anchorRight: 0, anchorBottom: nil, sizeWidth: nil, sizeHeight: 30, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 1, nudgeBottom: 0, cellsLeft: nil, cellsTop: nil, cellsRight: nil, cellsBottom: nil),"
        ),
        "{swift}"
    );
    assert!(
        swift.contains(
            "        FloraTrellisBox(platform: \"web\", surface: \"feed\", id: \"list\", parent: nil, kind: \"container\", anchorLeft: 1, anchorTop: 13, anchorRight: 1, anchorBottom: 1, sizeWidth: nil, sizeHeight: nil, gap: 1, repeatAxis: \"y\", repeatItem: \"post\", repeatItemH: 30, repeatGap: 1, repeatFill: true, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 1, cellsTop: 13, cellsRight: 382, cellsBottom: 187),"
        ),
        "{swift}"
    );
    assert!(
        swift.contains("        FloraTrellisBox(platform: \"web\", surface: \"feed\", id: \"post_text\", parent: \"post\","),
        "{swift}"
    );
    assert!(swift.contains("public enum FloraTrellis {"), "{swift}");
}

#[test]
fn kotlin_splits_large_box_lists_into_bounded_chunks() {
    let child_count = TRELLIS_BOX_CHUNK_SIZE * 2 + 1;
    let sources = sources_with(vec![authored(
        PlatformName::Web,
        wide_layout("wide", child_count),
    )]);
    let kotlin = generate_trellis_kotlin(&sources);
    let sections: Vec<&str> = kotlin.split("private fun boxesChunk").skip(1).collect();
    assert_eq!(sections.len(), 3, "{kotlin}");
    let mut total = 0;
    for (index, section) in sections.iter().enumerate() {
        let entries = section
            .lines()
            .filter(|line| line.trim_start().starts_with("Box(\""))
            .count();
        assert!(
            entries <= TRELLIS_BOX_CHUNK_SIZE,
            "chunk {index} has {entries} boxes"
        );
        assert!(entries > 0, "chunk {index} is empty");
        total += entries;
    }
    assert_eq!(total, child_count + 1);
    assert!(
        kotlin.contains("        addAll(boxesChunk2())\n"),
        "{kotlin}"
    );
    assert!(!kotlin.contains("boxesChunk3"), "{kotlin}");
}

#[test]
fn kotlin_accessors_escape_keywords_and_deduplicate_names() {
    let mut layout = tiny_layout("feed", Platform::Web);
    layout.frame = Frame { cols: 10, rows: 2 };
    layout.boxes = vec![
        node("root", None, BoxKind::Container)
            .anchor(Anchor {
                left: Some(0),
                top: Some(0),
                right: Some(0),
                bottom: Some(0),
            })
            .build(),
        cell("class", 0),
        cell("post_text", 1),
        cell("postText", 2),
    ];
    let sources = sources_with(vec![authored(PlatformName::Web, layout)]);
    let kotlin = generate_trellis_kotlin(&sources);
    assert!(
        kotlin.contains(
            "        object Feed {\n            val root: Box get() = FloraTrellis.box(\"web\", \"feed\", \"root\")!!\n            val `class`: Box get() = FloraTrellis.box(\"web\", \"feed\", \"class\")!!\n            val postText: Box get() = FloraTrellis.box(\"web\", \"feed\", \"post_text\")!!\n            val postText2: Box get() = FloraTrellis.box(\"web\", \"feed\", \"postText\")!!\n        }\n"
        ),
        "{kotlin}"
    );
}

#[test]
fn empty_sources_render_stable_headers_and_empty_containers() {
    let sources = sources_with(Vec::new());
    assert_eq!(generate_trellis_css(&sources), EMPTY_CSS);
    assert_eq!(generate_trellis_kotlin(&sources), EMPTY_KOTLIN);
    assert_eq!(generate_trellis_swift(&sources), EMPTY_SWIFT);
}

#[test]
fn platform_surface_and_declaration_order_are_deterministic() {
    let sources = sources_with(vec![
        authored(PlatformName::Mobile, tiny_layout("beta", Platform::Mobile)),
        authored(PlatformName::Web, tiny_layout("zeta", Platform::Web)),
        authored(PlatformName::Gov, tiny_layout("mid", Platform::Gov)),
        authored(PlatformName::Web, tiny_layout("alpha", Platform::Web)),
    ]);
    let css = generate_trellis_css(&sources);
    let order = [
        ".flora-trellis-web-alpha-root {",
        ".flora-trellis-web-zeta-root {",
        ".flora-trellis-gov-mid-root {",
        ".flora-trellis-mobile-beta-root {",
    ];
    let mut previous = 0;
    for selector in order {
        let position = css.find(selector).unwrap_or_else(|| {
            panic!("selector {selector} missing from generated CSS:\n{css}");
        });
        assert!(position >= previous, "selector {selector} is out of order");
        previous = position;
    }
}

#[test]
fn platform_minimum_matches_the_smallest_grid_scale() {
    assert_eq!(grid_step_fine(0.6), 3);
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sources = load_trellis(&repo_root).expect("real placement SoT loads");
    assert_eq!(sources.k_min.web, 3);
    assert_eq!(sources.k_min.gov, 3);
    assert_eq!(sources.k_min.mobile, 5);
}
