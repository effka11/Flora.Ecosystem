//! Data model of the client trellis (ADR-28): box tree, rectangles and diagnostics.
//!
//! Cells are fine cells (5 px at `s = 1`); pixel edges are sPx. Every coordinate
//! is an integer. [`CellsRect`] uses inclusive cell indices; [`Rect`] uses sPx
//! edges where `right`/`bottom` are the far (exclusive) pixel edge.

/// Rendering target of a surface layout file (`design/layout/<platform>/<surface>.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    /// `apps/social_web` / `apps/web` (DOM/Leptos).
    Web,
    /// `apps/gov_web` / `apps/gov` (DOM/Leptos).
    Gov,
    /// `apps/mobile` (Compose/SwiftUI).
    Mobile,
}

/// Role of a box in the tree.
///
/// `Decor` and `Overlay` are the only kinds that may overlap a sibling; a
/// `Container` and a `Content` box never may.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoxKind {
    /// Lays out children.
    Container,
    /// Grid frame with free content inside (text, icons, inputs).
    Content,
    /// Decorative layer.
    Decor,
    /// Overlay layer (sticky elements, focus ring drawn as a layer).
    Overlay,
}

/// Axis along which a [`Repeat`] list grows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RepeatAxis {
    /// Rows grow horizontally.
    X,
    /// Rows grow vertically.
    Y,
}

/// Explicit per-edge pixel shift of a box edge.
///
/// A nudge is declared with a non-empty `reason` and `owner`, mirrored in the
/// ledger `design/layout/nudges.json`; `|nudge| <= k_min - 1` for every edge.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Nudge {
    /// Shift of the left pixel edge, sPx.
    pub left: i32,
    /// Shift of the top pixel edge, sPx.
    pub top: i32,
    /// Shift of the right (far) pixel edge, sPx.
    pub right: i32,
    /// Shift of the bottom (far) pixel edge, sPx.
    pub bottom: i32,
    /// Why the shift exists (`ledger` entry).
    pub reason: String,
    /// Who owns the shift (`ledger` entry).
    pub owner: String,
}

/// Insets in fine cells from the parent edges (from the frame for root boxes).
///
/// An axis is defined either by the near+far pair (`left`+`right`,
/// `top`+`bottom`) or by the near inset plus a [`BoxSpan`] size. Declaring both,
/// or neither, is a violation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Anchor {
    /// Inset of the near horizontal edge, cells.
    pub left: Option<i32>,
    /// Inset of the near vertical edge, cells.
    pub top: Option<i32>,
    /// Inset of the far horizontal edge, cells.
    pub right: Option<i32>,
    /// Inset of the far vertical edge, cells.
    pub bottom: Option<i32>,
}

/// Fixed span of a box axis, in fine cells (`far = near + size - 1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BoxSpan {
    /// Fixed width in cells (`left`+`width` defines the horizontal axis).
    pub width: Option<i32>,
    /// Fixed height in cells (`top`+`height` defines the vertical axis).
    pub height: Option<i32>,
}

/// List declaration of a container: a fixed-height child template repeated
/// along one axis.
///
/// Rows are `max(0, floor((available + gap) / (item_h + gap)))`; every row uses
/// the template width anchors and height `item_h`. The template box itself is
/// not resolved: rows are resolved with ids `"<item>[<i>]"`. `fill` is an
/// accepted flag and does not change geometry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repeat {
    /// Growth axis of the list.
    pub axis: RepeatAxis,
    /// Id of the template child that is repeated.
    pub item: String,
    /// Row height along `axis`, cells.
    pub item_h: i32,
    /// Gap between rows, cells.
    pub gap: i32,
    /// Whether the last row is expected to fill the remaining space (declarative).
    pub fill: bool,
}

/// One node of a surface box tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoxNode {
    /// Unique id inside the surface.
    pub id: String,
    /// Parent id; `None` anchors the box to the frame.
    pub parent: Option<String>,
    /// Box role.
    pub kind: BoxKind,
    /// Near/far insets from the parent edges.
    pub anchor: Anchor,
    /// Fixed span of axes that are not defined by a near+far pair.
    pub span: BoxSpan,
    /// Declared gap between children, fine cells (must be non-negative).
    pub gap: i32,
    /// List declaration of this container, if any.
    pub repeat: Option<Repeat>,
    /// Explicit per-edge pixel shift, if any.
    pub nudge: Option<Nudge>,
}

/// Frame (available area) in fine cells: web 384x189, mobile from the live window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// Frame width, cells.
    pub cols: i32,
    /// Frame height, cells.
    pub rows: i32,
}

/// Surface layout: one tree per platform (`web`, `gov`, `mobile`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceLayout {
    /// Surface name (route-level screen, e.g. `feed`).
    pub surface: String,
    /// Rendering target.
    pub platform: Platform,
    /// Available area in cells.
    pub frame: Frame,
    /// Box tree; array order is sibling order and z-order.
    pub boxes: Vec<BoxNode>,
}

/// Cell rectangle with inclusive fine-cell indices, frame-absolute in a
/// [`ResolvedLayout`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CellsRect {
    /// Near horizontal cell index (inclusive).
    pub left: i32,
    /// Near vertical cell index (inclusive).
    pub top: i32,
    /// Far horizontal cell index (inclusive).
    pub right: i32,
    /// Far vertical cell index (inclusive).
    pub bottom: i32,
}

impl CellsRect {
    /// Inclusive intersection test.
    pub(crate) fn intersects(self, other: Self) -> bool {
        self.left <= other.right
            && other.left <= self.right
            && self.top <= other.bottom
            && other.top <= self.bottom
    }

    /// Whether `inner` lies inside `self` (inclusive bounds).
    pub(crate) fn contains(self, inner: Self) -> bool {
        inner.left >= self.left
            && inner.top >= self.top
            && inner.right <= self.right
            && inner.bottom <= self.bottom
    }
}

/// sPx rectangle, frame-relative.
///
/// `left`/`top` are near edges; `right`/`bottom` are far (exclusive) pixel
/// edges: `far_edge = (far_cell + 1) * k + nudge`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rect {
    /// Near horizontal edge, sPx.
    pub left: i32,
    /// Near vertical edge, sPx.
    pub top: i32,
    /// Far horizontal edge (exclusive), sPx.
    pub right: i32,
    /// Far vertical edge (exclusive), sPx.
    pub bottom: i32,
}

/// Repeat instance a rendered box belongs to: the repeated template and the
/// 0-based index of the instance along the repeat axis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeatSlot {
    /// Id of the repeated template box (`Repeat::item`), e.g. `post`.
    pub template: String,
    /// 0-based instance index along the repeat axis (`[<row>]` in rendered ids).
    pub row: u32,
}

/// A box resolved to cells and sPx edges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBox {
    /// Rendered id (`post` for a plain box, `post[2]` for a repeat row).
    pub id: String,
    /// Frame-absolute cells (inclusive).
    pub cells: CellsRect,
    /// Frame-relative sPx edges.
    pub rect: Rect,
    /// Repeat instance this box was rendered from: `Some` for a rendered repeat
    /// row and for descendants rendered inside that row, `None` outside every
    /// repeat group.
    pub repeat: Option<RepeatSlot>,
}

/// Integer resolution of a surface at one step `k`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLayout {
    /// Surface name, copied from [`SurfaceLayout`].
    pub surface: String,
    /// Rendering target, copied from [`SurfaceLayout`].
    pub platform: Platform,
    /// Fine-cell step the layout was resolved at, sPx.
    pub k: i32,
    /// Rendered boxes in depth-first, array order.
    pub boxes: Vec<ResolvedBox>,
}

/// Kind of a validator violation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViolationCode {
    /// The same box id is declared more than once.
    DuplicateBoxId,
    /// `parent` references an id that is not declared.
    UnknownParent,
    /// The parent chain contains a cycle.
    ParentCycle,
    /// An axis declares both near+far edges and a fixed size.
    BothAnchorAndSize,
    /// An axis declares neither near+far edges nor near+size.
    MissingExtent,
    /// A negative `gap` (container or repeat) in fine cells.
    NegativeGap,
    /// A declared span or repeat row height that is not at least one cell.
    NegativeSize,
    /// A child box resolves outside its parent cell rectangle.
    AnchorOutOfParent,
    /// A root box resolves outside the frame.
    BoxEscapesFrame,
    /// Sibling boxes overlap without a `decor`/`overlay` layer.
    OverlapWithoutLayer,
    /// A nudge has an empty `reason` or `owner`.
    NudgeWithoutReason,
    /// A per-edge nudge exceeds `k_min - 1`.
    NudgeExceedsLimit,
    /// A `repeat.item` template is not declared.
    RepeatTemplateMissing,
    /// A `repeat.item` template is not a child of the repeating box.
    RepeatTemplateNotChild,
    /// A `repeat` declaration is not usable (row height, rows).
    RepeatInvalid,
    /// The scale (`k` / `k_min`) is below 1.
    InvalidScale,
}

/// One validator violation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    /// Machine-readable kind.
    pub code: ViolationCode,
    /// Box the violation belongs to, if any.
    pub box_id: Option<String>,
    /// Human-readable explanation with the offending values.
    pub message: String,
}

/// One measured box from conformance (`frame-relative` sPx).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeasuredBox {
    /// Expected id the measurement is attributed to.
    pub id: String,
    /// Measured near horizontal edge, sPx.
    pub left: i32,
    /// Measured near vertical edge, sPx.
    pub top: i32,
    /// Measured far horizontal edge (exclusive), sPx.
    pub right: i32,
    /// Measured far vertical edge (exclusive), sPx.
    pub bottom: i32,
}

/// Kind of a conformance mismatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MismatchKind {
    /// The expected box has no measurement.
    MissingMeasurement,
    /// A measurement has no expected box.
    UnexpectedMeasurement,
    /// At least one edge differs by one sPx or more.
    EdgeMismatch,
}

/// One conformance mismatch; `expected`/`actual` are `None` for a missing or
/// unexpected measurement side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    /// Machine-readable kind.
    pub kind: MismatchKind,
    /// Box id the mismatch belongs to.
    pub box_id: String,
    /// Expected frame-relative rect, when the box is in the resolution.
    pub expected: Option<Rect>,
    /// Measured frame-relative rect, when a measurement exists.
    pub actual: Option<Rect>,
}
