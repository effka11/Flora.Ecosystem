//! Edge-law validator.

use crate::tree::analyze;
use crate::types::{SurfaceLayout, Violation};

/// Validates a surface layout against the client trellis edge law.
///
/// `k_min` is the smallest fine-cell step among the templates the surface
/// renders at (web: `k_min` from `design/grid.json`; mobile: from the mobile
/// template). Every per-edge nudge must satisfy `|nudge| <= k_min - 1`; using a
/// step that is smaller than the real minimum only tightens the check.
///
/// Checks: duplicate ids, unknown parents, parent cycles, per-axis extent
/// declarations, negative gaps and sizes, nudge reason/owner and bound, repeat
/// wiring and row height, child containment in the parent, root containment in
/// the frame, and sibling overlap outside `decor`/`overlay` layers.
///
/// The returned vector is deterministic in declaration order; an empty vector
/// means the layout is valid.
#[must_use]
pub fn validate(layout: &SurfaceLayout, k_min: i32) -> Vec<Violation> {
    analyze(layout, k_min).violations
}
