//! Shared analysis pass: structural checks, cell geometry and repeat expansion.
//!
//! [`crate::validate`] and [`crate::resolve`] both run [`analyze`]. Validation is
//! cell-based and independent of `k` except for the per-edge nudge bound;
//! resolution converts the same cell rectangles to sPx.
//!
//! Overlap is checked between rendered siblings only: repeat rows replace their
//! template, and template children are rendered once per row with an `"[<i>]"`
//! suffix. A box that depends on an unknown parent or a cycle is reported once
//! and not rendered; its descendants are skipped with it.

use std::collections::HashMap;

use crate::types::{
    BoxKind, CellsRect, Nudge, Repeat, RepeatAxis, RepeatSlot, SurfaceLayout, Violation,
    ViolationCode,
};

/// A box instance produced by the analysis pass.
pub(crate) struct RenderedBox {
    pub(crate) id: String,
    pub(crate) kind: BoxKind,
    pub(crate) cells: CellsRect,
    pub(crate) nudge: Option<Nudge>,
    /// Index of the rendered parent instance; `None` for boxes under the frame.
    pub(crate) parent_slot: Option<usize>,
    /// Repeat instance this box was rendered from; `None` outside a repeat group.
    pub(crate) repeat: Option<RepeatSlot>,
}

/// Violations plus the renderable instances of one layout.
pub(crate) struct Analysis {
    pub(crate) violations: Vec<Violation>,
    pub(crate) rendered: Vec<RenderedBox>,
}

/// Accumulators for the analysis pass.
struct Output {
    violations: Vec<Violation>,
    rendered: Vec<RenderedBox>,
}

impl Output {
    fn new() -> Self {
        Self {
            violations: Vec::new(),
            rendered: Vec::new(),
        }
    }

    fn violation(&mut self, code: ViolationCode, box_id: Option<&str>, message: String) {
        self.violations.push(Violation {
            code,
            box_id: box_id.map(str::to_owned),
            message,
        });
    }

    fn box_violation(&mut self, code: ViolationCode, box_id: &str, message: String) {
        self.violation(code, Some(box_id), message);
    }
}

/// Axis issue of an extent declaration.
enum ExtentIssue {
    BothAnchorAndSize,
    MissingExtent,
}

/// Structural index of one layout, built once for the checks and the render.
struct Tree<'a> {
    layout: &'a SurfaceLayout,
    index_by_id: HashMap<&'a str, usize>,
    /// First occurrence of every id; later duplicates are not processed.
    canonical: Vec<bool>,
    /// Boxes that lie on a parent cycle.
    on_cycle: Vec<bool>,
    /// Template box index to the repeat owner index.
    template_of: Vec<Option<usize>>,
    /// Repeat axis of the template box, if it is one.
    template_axis: Vec<Option<RepeatAxis>>,
    /// Canonical child indices in array order.
    children: Vec<Vec<usize>>,
    /// Canonical roots in array order.
    roots: Vec<usize>,
}

impl<'a> Tree<'a> {
    fn build(layout: &'a SurfaceLayout) -> Self {
        let boxes = &layout.boxes;
        let count = boxes.len();

        let mut index_by_id: HashMap<&'a str, usize> = HashMap::new();
        let mut canonical = vec![false; count];
        for (index, node) in boxes.iter().enumerate() {
            if let std::collections::hash_map::Entry::Vacant(entry) =
                index_by_id.entry(node.id.as_str())
            {
                entry.insert(index);
                canonical[index] = true;
            }
        }

        let mut orphan = vec![false; count];
        for (index, node) in boxes.iter().enumerate() {
            if !canonical[index] {
                continue;
            }
            if let Some(parent) = &node.parent
                && !index_by_id.contains_key(parent.as_str())
            {
                orphan[index] = true;
            }
        }

        let mut on_cycle = vec![false; count];
        for index in 0..count {
            if !canonical[index] || orphan[index] {
                continue;
            }
            let mut path: Vec<usize> = Vec::new();
            let mut current = Some(index);
            while let Some(node) = current {
                if let Some(position) = path.iter().position(|seen| *seen == node) {
                    for member in &path[position..] {
                        on_cycle[*member] = true;
                    }
                    break;
                }
                path.push(node);
                current = boxes[node]
                    .parent
                    .as_ref()
                    .and_then(|parent| index_by_id.get(parent.as_str()).copied());
            }
        }

        let mut template_of = vec![None; count];
        let mut template_axis = vec![None; count];
        for (index, node) in boxes.iter().enumerate() {
            if !canonical[index] || orphan[index] || on_cycle[index] {
                continue;
            }
            let Some(repeat) = &node.repeat else {
                continue;
            };
            let Some(&template) = index_by_id.get(repeat.item.as_str()) else {
                continue;
            };
            if orphan[template] || on_cycle[template] || template == index {
                continue;
            }
            if boxes[template].parent.as_deref() == Some(node.id.as_str()) {
                template_of[template] = Some(index);
                template_axis[template] = Some(repeat.axis);
            }
        }

        let mut children = vec![Vec::new(); count];
        let mut roots = Vec::new();
        for (index, node) in boxes.iter().enumerate() {
            if !canonical[index] || orphan[index] || on_cycle[index] {
                continue;
            }
            match node.parent.as_deref() {
                None => roots.push(index),
                Some(parent) => {
                    let parent_index = index_by_id[parent];
                    children[parent_index].push(index);
                }
            }
        }

        Self {
            layout,
            index_by_id,
            canonical,
            on_cycle,
            template_of,
            template_axis,
            children,
            roots,
        }
    }

    fn check_duplicates(&self, out: &mut Output) {
        for (index, node) in self.layout.boxes.iter().enumerate() {
            if self.canonical[index] {
                continue;
            }
            out.box_violation(
                ViolationCode::DuplicateBoxId,
                &node.id,
                format!("box id `{}` is declared more than once", node.id),
            );
        }
    }

    fn check_parents(&self, out: &mut Output) {
        for (index, node) in self.layout.boxes.iter().enumerate() {
            if !self.canonical[index] {
                continue;
            }
            let Some(parent) = &node.parent else {
                continue;
            };
            if !self.index_by_id.contains_key(parent.as_str()) {
                out.box_violation(
                    ViolationCode::UnknownParent,
                    &node.id,
                    format!("parent `{parent}` is not declared"),
                );
            }
        }
    }

    fn check_cycles(&self, out: &mut Output) {
        for (index, node) in self.layout.boxes.iter().enumerate() {
            if !self.on_cycle[index] {
                continue;
            }
            out.box_violation(
                ViolationCode::ParentCycle,
                &node.id,
                "parent chain returns to this box".to_owned(),
            );
        }
    }

    fn check_fields(&self, k_min: i32, out: &mut Output) {
        for (index, node) in self.layout.boxes.iter().enumerate() {
            if !self.canonical[index] {
                continue;
            }
            if node.gap < 0 {
                out.box_violation(
                    ViolationCode::NegativeGap,
                    &node.id,
                    format!(
                        "container gap must be a non-negative cell count, got {}",
                        node.gap
                    ),
                );
            }
            if let Some(width) = node.span.width
                && width < 1
            {
                out.box_violation(
                    ViolationCode::NegativeSize,
                    &node.id,
                    format!("span width must be at least one fine cell, got {width}"),
                );
            }
            if let Some(height) = node.span.height
                && height < 1
            {
                out.box_violation(
                    ViolationCode::NegativeSize,
                    &node.id,
                    format!("span height must be at least one fine cell, got {height}"),
                );
            }
            // The repeat axis of a template is defined by `Repeat::item_h`:
            // near/far anchors are forbidden there and a declared span must
            // equal `item_h`. Only the cross axis goes through the generic
            // extent check.
            if let Some(axis) = self.template_axis[index] {
                self.check_template_axis(index, axis, out);
            }
            if self.template_axis[index] != Some(RepeatAxis::X)
                && let Some(issue) =
                    extent_issue(node.anchor.left, node.anchor.right, node.span.width)
            {
                out.box_violation(
                    issue_code(&issue),
                    &node.id,
                    issue_message(&issue, "horizontal"),
                );
            }
            if self.template_axis[index] != Some(RepeatAxis::Y)
                && let Some(issue) =
                    extent_issue(node.anchor.top, node.anchor.bottom, node.span.height)
            {
                out.box_violation(
                    issue_code(&issue),
                    &node.id,
                    issue_message(&issue, "vertical"),
                );
            }
            if let Some(nudge) = &node.nudge {
                let declared = !nudge.reason.trim().is_empty() && !nudge.owner.trim().is_empty();
                if !declared {
                    out.box_violation(
                        ViolationCode::NudgeWithoutReason,
                        &node.id,
                        "nudge requires a non-empty reason and owner (ledger design/layout/nudges.json)"
                            .to_owned(),
                    );
                }
                let limit = i64::from(k_min) - 1;
                let edges = [nudge.left, nudge.top, nudge.right, nudge.bottom];
                if edges.iter().any(|edge| i64::from(*edge).abs() > limit) {
                    out.box_violation(
                        ViolationCode::NudgeExceedsLimit,
                        &node.id,
                        format!("per-edge nudge must satisfy |nudge| <= k_min - 1 = {limit}"),
                    );
                }
            }
        }
    }

    /// Repeat-axis extent of a template: the row is defined by `Repeat::item_h`,
    /// so the axis must not carry near/far anchors, and a declared span must
    /// match the owner's `item_h` exactly. Violations belong to the template.
    fn check_template_axis(&self, index: usize, axis: RepeatAxis, out: &mut Output) {
        let node = &self.layout.boxes[index];
        let Some(owner_index) = self.template_of[index] else {
            return;
        };
        let owner = &self.layout.boxes[owner_index];
        let Some(repeat) = &owner.repeat else {
            return;
        };
        let (near, far, span, near_field, far_field, span_field, axis_name) = match axis {
            RepeatAxis::X => (
                node.anchor.left,
                node.anchor.right,
                node.span.width,
                "left",
                "right",
                "width",
                "x",
            ),
            RepeatAxis::Y => (
                node.anchor.top,
                node.anchor.bottom,
                node.span.height,
                "top",
                "bottom",
                "height",
                "y",
            ),
        };
        let mut declared: Vec<&str> = Vec::new();
        if near.is_some() {
            declared.push(near_field);
        }
        if far.is_some() {
            declared.push(far_field);
        }
        if !declared.is_empty() {
            out.box_violation(
                ViolationCode::RepeatInvalid,
                &node.id,
                format!(
                    "repeat template on the {axis_name} repeat axis of `{}` must not declare `{}` anchors",
                    owner.id,
                    declared.join("`/`")
                ),
            );
        }
        if let Some(span) = span
            && span != repeat.item_h
        {
            out.box_violation(
                ViolationCode::RepeatInvalid,
                &node.id,
                format!(
                    "repeat template `{span_field}` is {span}, but `item_h` of the repeat owner `{}` is {}",
                    owner.id, repeat.item_h
                ),
            );
        }
    }

    fn check_repeats(&self, out: &mut Output) {
        for (index, node) in self.layout.boxes.iter().enumerate() {
            if !self.canonical[index] {
                continue;
            }
            let Some(repeat) = &node.repeat else {
                continue;
            };
            if repeat.item_h < 1 {
                out.box_violation(
                    ViolationCode::RepeatInvalid,
                    &node.id,
                    format!(
                        "repeat item_h must be at least one fine cell, got {}",
                        repeat.item_h
                    ),
                );
            }
            if repeat.gap < 0 {
                out.box_violation(
                    ViolationCode::NegativeGap,
                    &node.id,
                    format!(
                        "repeat gap must be a non-negative cell count, got {}",
                        repeat.gap
                    ),
                );
            }
            match self.index_by_id.get(repeat.item.as_str()) {
                None => out.box_violation(
                    ViolationCode::RepeatTemplateMissing,
                    &node.id,
                    format!("repeat template `{}` is not declared", repeat.item),
                ),
                Some(&template) => {
                    if self.layout.boxes[template].parent.as_deref() != Some(node.id.as_str()) {
                        out.box_violation(
                            ViolationCode::RepeatTemplateNotChild,
                            &node.id,
                            format!(
                                "repeat template `{}` must be a child of `{}`",
                                repeat.item, node.id
                            ),
                        );
                    }
                }
            }
        }
    }

    /// Renders every reachable box instance in depth-first, array order.
    fn render(&self, out: &mut Output) {
        let frame = CellsRect {
            left: 0,
            top: 0,
            right: self.layout.frame.cols.saturating_sub(1),
            bottom: self.layout.frame.rows.saturating_sub(1),
        };
        for &root in &self.roots {
            self.render_instance(root, frame, None, "", None, out);
        }
    }

    fn render_instance(
        &self,
        source: usize,
        parent: CellsRect,
        parent_slot: Option<usize>,
        suffix: &str,
        repeat_slot: Option<&RepeatSlot>,
        out: &mut Output,
    ) {
        let node = &self.layout.boxes[source];
        let Some((near_h, far_h)) = axis_cells(
            node.anchor.left,
            node.anchor.right,
            node.span.width,
            parent.left,
            parent.right,
        ) else {
            // The extent declaration was already reported by `check_fields`.
            return;
        };
        let Some((near_v, far_v)) = axis_cells(
            node.anchor.top,
            node.anchor.bottom,
            node.span.height,
            parent.top,
            parent.bottom,
        ) else {
            return;
        };
        let cells = CellsRect {
            left: near_h,
            top: near_v,
            right: far_h,
            bottom: far_v,
        };
        let (code, scope) = if node.parent.is_some() {
            (ViolationCode::AnchorOutOfParent, "parent")
        } else {
            (ViolationCode::BoxEscapesFrame, "frame")
        };
        if cells.right < cells.left || cells.bottom < cells.top {
            out.box_violation(
                code,
                &node.id,
                format!("resolved box edges are inverted: anchors or size exceed the {scope}"),
            );
            return;
        }
        if !parent.contains(cells) {
            out.box_violation(
                code,
                &node.id,
                format!("resolved box is outside its {scope}"),
            );
            return;
        }

        let slot = out.rendered.len();
        out.rendered.push(RenderedBox {
            id: format!("{}{}", node.id, suffix),
            kind: node.kind,
            cells,
            nudge: node.nudge.clone(),
            parent_slot,
            repeat: repeat_slot.cloned(),
        });
        for &child in &self.children[source] {
            if self.template_of[child].is_some() {
                continue;
            }
            self.render_instance(child, cells, Some(slot), suffix, repeat_slot, out);
        }
        if let Some(repeat) = &node.repeat {
            self.render_repeat(source, cells, slot, suffix, repeat, out);
        }
    }

    fn render_repeat(
        &self,
        owner: usize,
        owner_cells: CellsRect,
        owner_slot: usize,
        suffix: &str,
        repeat: &Repeat,
        out: &mut Output,
    ) {
        let Some(&template_index) = self.index_by_id.get(repeat.item.as_str()) else {
            return;
        };
        if self.template_of[template_index] != Some(owner) {
            return;
        }
        if repeat.item_h < 1 || repeat.gap < 0 {
            return;
        }
        let template = &self.layout.boxes[template_index];
        let cross = match repeat.axis {
            RepeatAxis::Y => axis_cells(
                template.anchor.left,
                template.anchor.right,
                template.span.width,
                owner_cells.left,
                owner_cells.right,
            ),
            RepeatAxis::X => axis_cells(
                template.anchor.top,
                template.anchor.bottom,
                template.span.height,
                owner_cells.top,
                owner_cells.bottom,
            ),
        };
        let Some((cross_near, cross_far)) = cross else {
            return;
        };
        let cross_bounds = match repeat.axis {
            RepeatAxis::Y => CellsRect {
                left: cross_near,
                top: owner_cells.top,
                right: cross_far,
                bottom: owner_cells.bottom,
            },
            RepeatAxis::X => CellsRect {
                left: owner_cells.left,
                top: cross_near,
                right: owner_cells.right,
                bottom: cross_far,
            },
        };
        if cross_far < cross_near || !owner_cells.contains(cross_bounds) {
            out.box_violation(
                ViolationCode::AnchorOutOfParent,
                &template.id,
                "repeat template cross axis is outside the repeating box".to_owned(),
            );
            return;
        }

        let available = match repeat.axis {
            RepeatAxis::Y => owner_cells
                .bottom
                .saturating_sub(owner_cells.top)
                .saturating_add(1),
            RepeatAxis::X => owner_cells
                .right
                .saturating_sub(owner_cells.left)
                .saturating_add(1),
        };
        let rows = repeat_row_count(available, repeat.item_h, repeat.gap);
        let start = match repeat.axis {
            RepeatAxis::Y => owner_cells.top,
            RepeatAxis::X => owner_cells.left,
        };
        for row in 0..rows {
            let offset = row.saturating_mul(repeat.item_h.saturating_add(repeat.gap));
            let near = start.saturating_add(offset);
            let far = near.saturating_add(repeat.item_h).saturating_sub(1);
            let cells = match repeat.axis {
                RepeatAxis::Y => CellsRect {
                    left: cross_near,
                    top: near,
                    right: cross_far,
                    bottom: far,
                },
                RepeatAxis::X => CellsRect {
                    left: near,
                    top: cross_near,
                    right: far,
                    bottom: cross_far,
                },
            };
            let row_suffix = format!("{suffix}[{row}]");
            let repeat_slot = RepeatSlot {
                template: template.id.clone(),
                row: u32::try_from(row).unwrap_or(0),
            };
            let row_slot = out.rendered.len();
            out.rendered.push(RenderedBox {
                id: format!("{}{}", template.id, row_suffix),
                kind: template.kind,
                cells,
                nudge: template.nudge.clone(),
                parent_slot: Some(owner_slot),
                repeat: Some(repeat_slot.clone()),
            });
            for &child in &self.children[template_index] {
                if self.template_of[child].is_some() {
                    continue;
                }
                self.render_instance(
                    child,
                    cells,
                    Some(row_slot),
                    &row_suffix,
                    Some(&repeat_slot),
                    out,
                );
            }
        }
    }
}

/// Runs the full analysis; `k_min` bounds the per-edge nudge.
pub(crate) fn analyze(layout: &SurfaceLayout, k_min: i32) -> Analysis {
    let mut out = Output::new();
    if k_min < 1 {
        out.violation(
            ViolationCode::InvalidScale,
            None,
            format!("k_min must be at least 1, got {k_min}"),
        );
        return Analysis {
            violations: out.violations,
            rendered: out.rendered,
        };
    }
    let tree = Tree::build(layout);
    tree.check_duplicates(&mut out);
    tree.check_parents(&mut out);
    tree.check_cycles(&mut out);
    tree.check_fields(k_min, &mut out);
    tree.check_repeats(&mut out);
    tree.render(&mut out);
    check_overlap(&mut out);
    Analysis {
        violations: out.violations,
        rendered: out.rendered,
    }
}

/// Sibling overlap between rendered instances; `decor`/`overlay` pairs are exempt.
fn check_overlap(out: &mut Output) {
    let mut overlaps: Vec<(String, String)> = Vec::new();
    for (index, left) in out.rendered.iter().enumerate() {
        for right in out.rendered.iter().skip(index + 1) {
            if left.parent_slot != right.parent_slot {
                continue;
            }
            if is_layer(left.kind) || is_layer(right.kind) {
                continue;
            }
            if !left.cells.intersects(right.cells) {
                continue;
            }
            overlaps.push((right.id.clone(), left.id.clone()));
        }
    }
    for (id, sibling) in overlaps {
        out.violation(
            ViolationCode::OverlapWithoutLayer,
            Some(&id),
            format!("box `{id}` overlaps sibling `{sibling}` without a decor/overlay layer"),
        );
    }
}

fn is_layer(kind: BoxKind) -> bool {
    matches!(kind, BoxKind::Decor | BoxKind::Overlay)
}

/// Resolves one axis to inclusive cells from the parent bounds.
fn axis_cells(
    near: Option<i32>,
    far: Option<i32>,
    size: Option<i32>,
    parent_near: i32,
    parent_far: i32,
) -> Option<(i32, i32)> {
    match (near, far, size) {
        (Some(near), Some(far), None) => Some((
            parent_near.saturating_add(near),
            parent_far.saturating_sub(far),
        )),
        (Some(near), None, Some(size)) if size >= 1 => {
            let start = parent_near.saturating_add(near);
            Some((start, start.saturating_add(size - 1)))
        }
        _ => None,
    }
}

/// Number of repeat rows: `max(0, floor((available + gap) / (item_h + gap)))`.
fn repeat_row_count(available: i32, item_h: i32, gap: i32) -> i32 {
    let space = i64::from(available) + i64::from(gap);
    let step = i64::from(item_h) + i64::from(gap);
    if step <= 0 || space <= 0 {
        return 0;
    }
    i32::try_from(space / step).unwrap_or(i32::MAX)
}

fn extent_issue(left: Option<i32>, right: Option<i32>, size: Option<i32>) -> Option<ExtentIssue> {
    match (left.is_some(), right.is_some(), size.is_some()) {
        (true, true, true) => Some(ExtentIssue::BothAnchorAndSize),
        (true, true, false) | (true, false, true) => None,
        _ => Some(ExtentIssue::MissingExtent),
    }
}

fn issue_code(issue: &ExtentIssue) -> ViolationCode {
    match issue {
        ExtentIssue::BothAnchorAndSize => ViolationCode::BothAnchorAndSize,
        ExtentIssue::MissingExtent => ViolationCode::MissingExtent,
    }
}

fn issue_message(issue: &ExtentIssue, axis: &str) -> String {
    match issue {
        ExtentIssue::BothAnchorAndSize => {
            format!("{axis} axis is declared both by near+far edges and by a size")
        }
        ExtentIssue::MissingExtent => {
            format!("{axis} axis is defined neither by near+far edges nor by near+size")
        }
    }
}
