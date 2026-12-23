//! Conformance comparison in frame-relative sPx coordinates.

use std::collections::HashMap;

use crate::types::{MeasuredBox, Mismatch, MismatchKind, Rect, RepeatSlot, ResolvedLayout};

/// Compares measurements with an expected resolution.
///
/// Boxes are matched by id. A missing or unexpected id and any edge that
/// differs by at least one sPx are mismatches; the tolerance is zero because
/// measurements are frame-relative CSS px at browser zoom 100%. A duplicate
/// measured id matches only the first occurrence; the rest are unexpected.
///
/// [`Repeat`](crate::Repeat) rows are an upper bound: the resolver emits every
/// row the law formula allows, while real content may render fewer. An
/// unmeasured repeat row is therefore tolerated only when it trails the
/// measured prefix of its template (no matched box of that template reaches
/// it). A hole inside the measured prefix stays a missing measurement, and a
/// measured row the resolution does not declare stays unexpected.
#[must_use]
pub fn compare_conformance(expected: &ResolvedLayout, measured: &[MeasuredBox]) -> Vec<Mismatch> {
    let mut claimed = vec![false; measured.len()];
    let mut matched: Vec<Option<usize>> = vec![None; expected.boxes.len()];
    let mut max_measured_row: HashMap<&str, u32> = HashMap::new();

    for (slot, resolved) in expected.boxes.iter().enumerate() {
        let found = measured
            .iter()
            .enumerate()
            .find(|(index, candidate)| !claimed[*index] && candidate.id == resolved.id);
        let Some((index, _candidate)) = found else {
            continue;
        };
        claimed[index] = true;
        matched[slot] = Some(index);
        if let Some(repeat) = &resolved.repeat {
            let max_row = max_measured_row
                .entry(repeat.template.as_str())
                .or_insert(repeat.row);
            *max_row = (*max_row).max(repeat.row);
        }
    }

    let mut mismatches = Vec::new();
    for (slot, resolved) in expected.boxes.iter().enumerate() {
        match matched[slot] {
            Some(index) => {
                let actual = measured_rect(&measured[index]);
                if actual != resolved.rect {
                    mismatches.push(Mismatch {
                        kind: MismatchKind::EdgeMismatch,
                        box_id: resolved.id.clone(),
                        expected: Some(resolved.rect),
                        actual: Some(actual),
                    });
                }
            }
            None => {
                if is_tolerated_tail(resolved.repeat.as_ref(), &max_measured_row) {
                    continue;
                }
                mismatches.push(Mismatch {
                    kind: MismatchKind::MissingMeasurement,
                    box_id: resolved.id.clone(),
                    expected: Some(resolved.rect),
                    actual: None,
                });
            }
        }
    }

    for (index, candidate) in measured.iter().enumerate() {
        if claimed[index] {
            continue;
        }
        mismatches.push(Mismatch {
            kind: MismatchKind::UnexpectedMeasurement,
            box_id: candidate.id.clone(),
            expected: None,
            actual: Some(measured_rect(candidate)),
        });
    }

    mismatches
}

/// Whether an unmeasured box only trails the measured prefix of its repeat
/// template: no matched row of the template reaches it.
fn is_tolerated_tail(repeat: Option<&RepeatSlot>, max_measured_row: &HashMap<&str, u32>) -> bool {
    let Some(repeat) = repeat else {
        return false;
    };
    max_measured_row
        .get(repeat.template.as_str())
        .is_none_or(|max_row| *max_row < repeat.row)
}

fn measured_rect(measured: &MeasuredBox) -> Rect {
    Rect {
        left: measured.left,
        top: measured.top,
        right: measured.right,
        bottom: measured.bottom,
    }
}
