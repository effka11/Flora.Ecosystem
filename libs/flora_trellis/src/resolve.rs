//! Integer resolver: fine cells to sPx edges.
//!
//! `near_edge = cell * k + nudge`, `far_edge = (far_cell + 1) * k + nudge`.
//! No floating point is involved; the resolver is used by generation and
//! conformance jobs, never on a render frame.

use crate::tree::analyze;
use crate::types::{CellsRect, Nudge, Rect, ResolvedBox, ResolvedLayout, SurfaceLayout, Violation};

/// Resolves every rendered box of `layout` at fine-cell step `k`.
///
/// Repeat rows are emitted as `"<item>[<i>]"`; a template and its subtree are
/// multiplied per row with the same `"[<i>]"` suffix on descendant ids. Boxes
/// carry frame-absolute cells and frame-relative sPx edges.
///
/// Validation runs with `k_min = k`, so the result is valid at the scale it is
/// resolved at. Call [`crate::validate`] with the surface `k_min` for the
/// strictest nudge bound.
///
/// # Errors
///
/// Returns every [`Violation`] when the layout is invalid (including `k < 1`
/// as [`crate::ViolationCode::InvalidScale`]); nothing is partially resolved.
pub fn resolve(layout: &SurfaceLayout, k: i32) -> Result<ResolvedLayout, Vec<Violation>> {
    let analysis = analyze(layout, k);
    if !analysis.violations.is_empty() {
        return Err(analysis.violations);
    }
    let boxes = analysis
        .rendered
        .into_iter()
        .map(|rendered| ResolvedBox {
            id: rendered.id,
            cells: rendered.cells,
            rect: pixel_rect(rendered.cells, rendered.nudge.as_ref(), k),
            repeat: rendered.repeat,
        })
        .collect();
    Ok(ResolvedLayout {
        surface: layout.surface.clone(),
        platform: layout.platform,
        k,
        boxes,
    })
}

/// Converts inclusive cells and a per-edge nudge into frame-relative sPx edges.
fn pixel_rect(cells: CellsRect, nudge: Option<&Nudge>, k: i32) -> Rect {
    let (left, top, right, bottom) = match nudge {
        Some(nudge) => (nudge.left, nudge.top, nudge.right, nudge.bottom),
        None => (0, 0, 0, 0),
    };
    Rect {
        left: cells.left.saturating_mul(k).saturating_add(left),
        top: cells.top.saturating_mul(k).saturating_add(top),
        right: cells
            .right
            .saturating_add(1)
            .saturating_mul(k)
            .saturating_add(right),
        bottom: cells
            .bottom
            .saturating_add(1)
            .saturating_mul(k)
            .saturating_add(bottom),
    }
}
