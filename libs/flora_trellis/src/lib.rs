#![forbid(unsafe_code)]
//! Client trellis: box tree types, edge validator, integer resolver and
//! conformance comparator for web, Gov and mobile layouts (ADR-28).
//!
//! Law: `documents/design/client_trellis.md`. Placement source of truth is
//! `design/layout/<platform>/<surface>.json`; the fine-cell step is `k = 5 * s`
//! and `k_min` is the smallest step among the templates a surface renders at
//! (web: `design/grid.json`; mobile: the mobile template).
//!
//! The crate is host-neutral, has no dependencies and is build/CI only: it is
//! not part of the runtime UI. Platforms multiply a cell by the live step
//! themselves (`var(--flora-grid-step-fine)` on web, generated cell constants on
//! mobile); [`resolve`] runs in generation and conformance jobs only.
//!
//! ```
//! use flora_trellis::{
//!     Anchor, BoxKind, BoxNode, BoxSpan, Frame, Platform, SurfaceLayout, resolve, validate,
//! };
//!
//! let layout = SurfaceLayout {
//!     surface: "demo".to_owned(),
//!     platform: Platform::Web,
//!     frame: Frame { cols: 12, rows: 8 },
//!     boxes: vec![BoxNode {
//!         id: "header".to_owned(),
//!         parent: None,
//!         kind: BoxKind::Container,
//!         anchor: Anchor { left: Some(0), top: Some(0), right: Some(0), bottom: None },
//!         span: BoxSpan { width: None, height: Some(2) },
//!         gap: 0,
//!         repeat: None,
//!         nudge: None,
//!     }],
//! };
//!
//! assert!(validate(&layout, 1).is_empty());
//! let resolved = resolve(&layout, 5).expect("valid layout");
//! assert_eq!(resolved.boxes[0].rect.right, 60);
//! assert_eq!(resolved.boxes[0].rect.bottom, 10);
//! ```
//!
//! Law summary enforced here:
//!
//! - a box axis is defined either by near+far edges or by near inset plus size;
//! - `near_edge = cell * k + nudge`, `far_edge = (far + 1) * k + nudge`, all
//!   arithmetic is integer and cells are inclusive;
//! - nudges are per-edge, explicit (`reason` + `owner`) and bounded by
//!   `k_min - 1`; children anchor to cells, never to a nudged pixel edge;
//! - repeat rows are `max(0, floor((available + gap) / (item_h + gap)))`, the
//!   template must be a child of the repeating box and is multiplied, not
//!   resolved on its own;
//! - sibling overlap is allowed only for `decor`/`overlay` pairs;
//! - conformance compares box ids in frame-relative coordinates with zero
//!   tolerance; repeat rows are an upper bound, so a trailing shortfall of a
//!   rendered repeat group is tolerated while an interior gap stays a
//!   mismatch.

mod conformance;
mod resolve;
mod tree;
mod types;
mod validate;

pub use conformance::compare_conformance;
pub use resolve::resolve;
pub use types::{
    Anchor, BoxKind, BoxNode, BoxSpan, CellsRect, Frame, MeasuredBox, Mismatch, MismatchKind,
    Nudge, Platform, Rect, Repeat, RepeatAxis, RepeatSlot, ResolvedBox, ResolvedLayout,
    SurfaceLayout, Violation, ViolationCode,
};
pub use validate::validate;
