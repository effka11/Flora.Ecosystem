//! Client trellis law tests (ADR-28): the `documents/design/client_trellis.md`
//! example, edge-law violations, repeat arithmetic and conformance fixtures.

use flora_trellis::{
    Anchor, BoxKind, BoxNode, BoxSpan, CellsRect, Frame, MeasuredBox, MismatchKind, Nudge,
    Platform, Rect, Repeat, RepeatAxis, RepeatSlot, ResolvedBox, ResolvedLayout, SurfaceLayout,
    ViolationCode, compare_conformance, resolve, validate,
};

/// Box tree of `documents/design/client_trellis.md` section 3.
fn law_example() -> SurfaceLayout {
    SurfaceLayout {
        surface: "feed".to_owned(),
        platform: Platform::Web,
        frame: Frame {
            cols: 384,
            rows: 189,
        },
        boxes: vec![
            BoxNode {
                id: "header".to_owned(),
                parent: None,
                kind: BoxKind::Container,
                anchor: Anchor {
                    left: Some(0),
                    top: Some(0),
                    right: Some(0),
                    ..Anchor::default()
                },
                span: BoxSpan {
                    height: Some(12),
                    ..BoxSpan::default()
                },
                gap: 1,
                repeat: None,
                nudge: None,
            },
            BoxNode {
                id: "list".to_owned(),
                parent: None,
                kind: BoxKind::Container,
                anchor: Anchor {
                    left: Some(1),
                    top: Some(13),
                    right: Some(1),
                    bottom: Some(1),
                },
                span: BoxSpan::default(),
                gap: 1,
                repeat: Some(Repeat {
                    axis: RepeatAxis::Y,
                    item: "post".to_owned(),
                    item_h: 30,
                    gap: 1,
                    fill: true,
                }),
                nudge: None,
            },
            BoxNode {
                id: "post".to_owned(),
                parent: Some("list".to_owned()),
                kind: BoxKind::Container,
                anchor: Anchor {
                    left: Some(0),
                    right: Some(0),
                    ..Anchor::default()
                },
                span: BoxSpan {
                    height: Some(30),
                    ..BoxSpan::default()
                },
                gap: 0,
                repeat: None,
                nudge: Some(Nudge {
                    left: 0,
                    top: 0,
                    right: 1,
                    bottom: 0,
                    reason: "optical play-button inset".to_owned(),
                    owner: "design".to_owned(),
                }),
            },
            BoxNode {
                id: "post_text".to_owned(),
                parent: Some("post".to_owned()),
                kind: BoxKind::Content,
                anchor: Anchor {
                    left: Some(1),
                    top: Some(3),
                    right: Some(1),
                    bottom: Some(1),
                },
                span: BoxSpan::default(),
                gap: 0,
                repeat: None,
                nudge: None,
            },
        ],
    }
}

fn resolved_box<'a>(layout: &'a ResolvedLayout, id: &str) -> &'a ResolvedBox {
    layout
        .boxes
        .iter()
        .find(|candidate| candidate.id == id)
        .unwrap_or_else(|| panic!("resolved box `{id}` is missing"))
}

fn set_post_nudge(
    layout: &mut SurfaceLayout,
    edges: (i32, i32, i32, i32),
    reason: &str,
    owner: &str,
) {
    let post = layout
        .boxes
        .iter_mut()
        .find(|node| node.id == "post")
        .expect("law example declares `post`");
    post.nudge = Some(Nudge {
        left: edges.0,
        top: edges.1,
        right: edges.2,
        bottom: edges.3,
        reason: reason.to_owned(),
        owner: owner.to_owned(),
    });
}

fn minimal_layout(boxes: Vec<BoxNode>) -> SurfaceLayout {
    SurfaceLayout {
        surface: "test".to_owned(),
        platform: Platform::Web,
        frame: Frame { cols: 40, rows: 40 },
        boxes,
    }
}

fn plain_box(id: &str, parent: Option<&str>) -> BoxNode {
    BoxNode {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        kind: BoxKind::Container,
        anchor: Anchor {
            left: Some(0),
            top: Some(0),
            ..Anchor::default()
        },
        span: BoxSpan {
            width: Some(10),
            height: Some(10),
        },
        gap: 0,
        repeat: None,
        nudge: None,
    }
}

/// Container of `available` cells with one `item` template row of 30 cells.
fn list_layout(available: i32) -> SurfaceLayout {
    SurfaceLayout {
        surface: "repeat".to_owned(),
        platform: Platform::Mobile,
        frame: Frame {
            cols: 50,
            rows: available,
        },
        boxes: vec![
            BoxNode {
                id: "list".to_owned(),
                parent: None,
                kind: BoxKind::Container,
                anchor: Anchor {
                    left: Some(0),
                    top: Some(0),
                    right: Some(0),
                    bottom: Some(0),
                },
                span: BoxSpan::default(),
                gap: 1,
                repeat: Some(Repeat {
                    axis: RepeatAxis::Y,
                    item: "item".to_owned(),
                    item_h: 30,
                    gap: 1,
                    fill: false,
                }),
                nudge: None,
            },
            BoxNode {
                id: "item".to_owned(),
                parent: Some("list".to_owned()),
                kind: BoxKind::Content,
                anchor: Anchor {
                    left: Some(0),
                    right: Some(0),
                    ..Anchor::default()
                },
                span: BoxSpan {
                    height: Some(30),
                    ..BoxSpan::default()
                },
                gap: 0,
                repeat: None,
                nudge: None,
            },
        ],
    }
}

fn repeat_owner(item: &str) -> BoxNode {
    BoxNode {
        id: "list".to_owned(),
        parent: None,
        kind: BoxKind::Container,
        anchor: Anchor {
            left: Some(0),
            top: Some(0),
            right: Some(0),
            bottom: Some(0),
        },
        span: BoxSpan::default(),
        gap: 0,
        repeat: Some(Repeat {
            axis: RepeatAxis::Y,
            item: item.to_owned(),
            item_h: 10,
            gap: 0,
            fill: false,
        }),
        nudge: None,
    }
}

fn overlapping_root_boxes(left_kind: BoxKind, right_kind: BoxKind) -> SurfaceLayout {
    let root = |id: &str, kind: BoxKind, left: i32, top: i32| BoxNode {
        id: id.to_owned(),
        parent: None,
        kind,
        anchor: Anchor {
            left: Some(left),
            top: Some(top),
            ..Anchor::default()
        },
        span: BoxSpan {
            width: Some(10),
            height: Some(10),
        },
        gap: 0,
        repeat: None,
        nudge: None,
    };
    SurfaceLayout {
        surface: "overlap".to_owned(),
        platform: Platform::Web,
        frame: Frame { cols: 40, rows: 40 },
        boxes: vec![root("a", left_kind, 0, 0), root("b", right_kind, 5, 5)],
    }
}

#[test]
fn law_example_is_valid_and_resolves() {
    let layout = law_example();
    for k_min in [5, 3] {
        let violations = validate(&layout, k_min);
        assert!(violations.is_empty(), "k_min = {k_min}: {violations:?}");
    }

    let resolved = resolve(&layout, 5).expect("law example resolves at k = 5");
    assert_eq!(resolved.surface, "feed");
    assert_eq!(resolved.platform, Platform::Web);
    assert_eq!(resolved.k, 5);
    // header, list, five post rows, five post_text rows.
    assert_eq!(resolved.boxes.len(), 12, "{:?}", resolved.boxes);

    let header = resolved_box(&resolved, "header");
    assert_eq!(
        header.cells,
        CellsRect {
            left: 0,
            top: 0,
            right: 383,
            bottom: 11,
        }
    );
    assert_eq!(
        header.rect,
        Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 60,
        }
    );

    let list = resolved_box(&resolved, "list");
    assert_eq!(
        list.cells,
        CellsRect {
            left: 1,
            top: 13,
            right: 382,
            bottom: 187,
        }
    );
    assert_eq!(
        list.rect,
        Rect {
            left: 5,
            top: 65,
            right: 1915,
            bottom: 940,
        }
    );

    // 175 available cells, item_h 30, gap 1 -> five rows.
    let rows: Vec<&ResolvedBox> = resolved
        .boxes
        .iter()
        .filter(|candidate| candidate.id.starts_with("post["))
        .collect();
    assert_eq!(rows.len(), 5);
    assert_eq!(
        rows.iter().map(|row| row.cells.top).collect::<Vec<_>>(),
        vec![13, 44, 75, 106, 137]
    );

    let first = resolved_box(&resolved, "post[0]");
    assert_eq!(
        first.cells,
        CellsRect {
            left: 1,
            top: 13,
            right: 382,
            bottom: 42,
        }
    );
    // Right nudge = 1 sPx beyond (far + 1) * k.
    assert_eq!(
        first.rect,
        Rect {
            left: 5,
            top: 65,
            right: 1916,
            bottom: 215,
        }
    );

    let last = resolved_box(&resolved, "post[4]");
    assert_eq!((last.cells.top, last.cells.bottom), (137, 166));

    // The template is multiplied, never resolved on its own.
    assert!(
        resolved
            .boxes
            .iter()
            .all(|candidate| candidate.id != "post" && candidate.id != "post_text")
    );

    let text = resolved_box(&resolved, "post_text[0]");
    assert_eq!(
        text.cells,
        CellsRect {
            left: 2,
            top: 16,
            right: 381,
            bottom: 41,
        }
    );
    assert_eq!(
        text.rect,
        Rect {
            left: 10,
            top: 80,
            right: 1910,
            bottom: 210,
        }
    );

    let small = resolve(&layout, 3).expect("law example resolves at k = 3");
    let header = resolved_box(&small, "header");
    assert_eq!(
        header.rect,
        Rect {
            left: 0,
            top: 0,
            right: 1152,
            bottom: 36,
        }
    );
    let first = resolved_box(&small, "post[0]");
    assert_eq!(
        first.rect,
        Rect {
            left: 3,
            top: 39,
            right: 1150,
            bottom: 129,
        }
    );
    assert_eq!(
        small
            .boxes
            .iter()
            .filter(|candidate| candidate.id.starts_with("post["))
            .count(),
        5
    );
}

#[test]
fn nudge_bound_is_k_min_minus_one() {
    let mut layout = law_example();
    set_post_nudge(&mut layout, (0, 0, 3, 0), "test shift", "test");

    let violations = validate(&layout, 3);
    assert!(
        violations.iter().any(
            |violation| violation.code == ViolationCode::NudgeExceedsLimit
                && violation.box_id.as_deref() == Some("post")
        ),
        "{violations:?}"
    );
    assert!(matches!(
        resolve(&layout, 3),
        Err(errors) if errors.iter().any(|error| error.code == ViolationCode::NudgeExceedsLimit)
    ));
    assert!(validate(&layout, 4).is_empty());
    assert!(resolve(&layout, 4).is_ok());

    set_post_nudge(&mut layout, (0, 0, -3, 0), "test shift", "test");
    assert!(
        validate(&layout, 3)
            .iter()
            .any(|violation| violation.code == ViolationCode::NudgeExceedsLimit)
    );
}

#[test]
fn nudge_requires_reason_and_owner() {
    for (reason, owner) in [("", "design"), ("optical inset", ""), ("   ", "design")] {
        let mut layout = law_example();
        set_post_nudge(&mut layout, (0, 0, 1, 0), reason, owner);
        let violations = validate(&layout, 5);
        assert!(
            violations
                .iter()
                .any(|violation| violation.code == ViolationCode::NudgeWithoutReason),
            "{reason:?}/{owner:?}: {violations:?}"
        );
        assert!(resolve(&layout, 5).is_err());
    }
}

#[test]
fn children_anchor_to_cells_not_to_nudged_edges() {
    let mut parent = plain_box("parent", None);
    parent.anchor = Anchor {
        left: Some(1),
        top: Some(1),
        right: Some(1),
        bottom: Some(1),
    };
    parent.span = BoxSpan::default();
    parent.nudge = Some(Nudge {
        left: 2,
        top: 0,
        right: 0,
        bottom: 0,
        reason: "test shift".to_owned(),
        owner: "test".to_owned(),
    });
    let mut child = plain_box("child", Some("parent"));
    child.anchor = Anchor {
        left: Some(0),
        top: Some(0),
        ..Anchor::default()
    };
    child.span = BoxSpan {
        width: Some(2),
        height: Some(2),
    };

    let layout = minimal_layout(vec![parent, child]);
    let resolved = resolve(&layout, 5).expect("valid layout");
    let parent = resolved_box(&resolved, "parent");
    let child = resolved_box(&resolved, "child");
    // Parent edge: cell 1 * k plus the declared 2 sPx nudge.
    assert_eq!(parent.rect.left, 7);
    // Child edge: cell 1 * k, unaffected by the parent nudge.
    assert_eq!(child.rect.left, 5);
}

#[test]
fn sibling_overlap_requires_a_layer_kind() {
    let violations = validate(
        &overlapping_root_boxes(BoxKind::Container, BoxKind::Content),
        5,
    );
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert_eq!(violations[0].code, ViolationCode::OverlapWithoutLayer);
    assert_eq!(violations[0].box_id.as_deref(), Some("b"));

    for kinds in [
        (BoxKind::Decor, BoxKind::Container),
        (BoxKind::Overlay, BoxKind::Container),
        (BoxKind::Container, BoxKind::Decor),
    ] {
        let violations = validate(&overlapping_root_boxes(kinds.0, kinds.1), 5);
        assert!(violations.is_empty(), "{kinds:?}: {violations:?}");
    }
}

#[test]
fn frame_escape_and_parent_escape_are_violations() {
    let wide = SurfaceLayout {
        surface: "escape".to_owned(),
        platform: Platform::Web,
        frame: Frame { cols: 10, rows: 10 },
        boxes: vec![BoxNode {
            id: "wide".to_owned(),
            parent: None,
            kind: BoxKind::Container,
            anchor: Anchor {
                left: Some(5),
                top: Some(0),
                ..Anchor::default()
            },
            span: BoxSpan {
                width: Some(10),
                height: Some(2),
            },
            gap: 0,
            repeat: None,
            nudge: None,
        }],
    };
    let violations = validate(&wide, 5);
    assert!(
        violations
            .iter()
            .any(|violation| violation.code == ViolationCode::BoxEscapesFrame
                && violation.box_id.as_deref() == Some("wide")),
        "{violations:?}"
    );
    assert!(resolve(&wide, 5).is_err());

    let mut parent = plain_box("parent", None);
    parent.span = BoxSpan {
        width: Some(10),
        height: Some(10),
    };
    let mut child = plain_box("child", Some("parent"));
    child.anchor = Anchor {
        left: Some(8),
        top: Some(0),
        ..Anchor::default()
    };
    child.span = BoxSpan {
        width: Some(5),
        height: Some(2),
    };
    let nested = minimal_layout(vec![parent, child]);
    let violations = validate(&nested, 5);
    assert!(
        violations.iter().any(
            |violation| violation.code == ViolationCode::AnchorOutOfParent
                && violation.box_id.as_deref() == Some("child")
        ),
        "{violations:?}"
    );
}

#[test]
fn repeat_row_count_follows_the_law_formula() {
    let five = resolve(&list_layout(175), 5).expect("valid layout");
    assert_eq!(
        five.boxes
            .iter()
            .filter(|candidate| candidate.id.starts_with("item["))
            .count(),
        5
    );
    assert_eq!(resolved_box(&five, "item[4]").cells.bottom, 153);

    // floor((61 + 1) / (30 + 1)) = 2; a third row would start past the list.
    let two = resolve(&list_layout(61), 5).expect("valid layout");
    assert_eq!(
        two.boxes
            .iter()
            .filter(|candidate| candidate.id.starts_with("item["))
            .count(),
        2
    );
    assert_eq!(
        resolved_box(&two, "item[0]").cells,
        CellsRect {
            left: 0,
            top: 0,
            right: 49,
            bottom: 29,
        }
    );
    assert_eq!(
        resolved_box(&two, "item[1]").cells,
        CellsRect {
            left: 0,
            top: 31,
            right: 49,
            bottom: 60,
        }
    );

    // floor((10 + 1) / 31) = 0 rows: an empty list is valid.
    let empty = list_layout(10);
    assert!(validate(&empty, 3).is_empty());
    let none = resolve(&empty, 5).expect("valid layout");
    assert!(
        none.boxes
            .iter()
            .all(|candidate| !candidate.id.starts_with("item["))
    );
}

#[test]
fn repeat_axis_x_grows_columns() {
    let layout = SurfaceLayout {
        surface: "repeat-x".to_owned(),
        platform: Platform::Mobile,
        frame: Frame { cols: 66, rows: 20 },
        boxes: vec![
            BoxNode {
                id: "list".to_owned(),
                parent: None,
                kind: BoxKind::Container,
                anchor: Anchor {
                    left: Some(0),
                    top: Some(0),
                    right: Some(0),
                    bottom: Some(0),
                },
                span: BoxSpan::default(),
                gap: 0,
                repeat: Some(Repeat {
                    axis: RepeatAxis::X,
                    item: "tile".to_owned(),
                    item_h: 20,
                    gap: 1,
                    fill: false,
                }),
                nudge: None,
            },
            BoxNode {
                id: "tile".to_owned(),
                parent: Some("list".to_owned()),
                kind: BoxKind::Content,
                anchor: Anchor {
                    top: Some(0),
                    bottom: Some(0),
                    ..Anchor::default()
                },
                span: BoxSpan::default(),
                gap: 0,
                repeat: None,
                nudge: None,
            },
        ],
    };
    assert!(validate(&layout, 3).is_empty());

    // floor((66 + 1) / (20 + 1)) = 3 columns, each 20 cells wide and full height.
    let resolved = resolve(&layout, 5).expect("valid layout");
    let rows: Vec<&ResolvedBox> = resolved
        .boxes
        .iter()
        .filter(|candidate| candidate.id.starts_with("tile["))
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0].cells,
        CellsRect {
            left: 0,
            top: 0,
            right: 19,
            bottom: 19,
        }
    );
    assert_eq!(rows[1].rect.left, 105);
    assert_eq!(rows[2].rect.left, 210);
    assert_eq!(rows[2].rect.right, 310);
    assert_eq!(rows[2].rect.bottom, 100);
}

#[test]
fn duplicate_cycle_and_unknown_parent_are_violations() {
    let duplicates = minimal_layout(vec![plain_box("dup", None), plain_box("dup", None)]);
    let violations = validate(&duplicates, 5);
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert_eq!(violations[0].code, ViolationCode::DuplicateBoxId);
    assert_eq!(violations[0].box_id.as_deref(), Some("dup"));

    let cycle = minimal_layout(vec![plain_box("a", Some("b")), plain_box("b", Some("a"))]);
    let violations = validate(&cycle, 5);
    assert_eq!(violations.len(), 2, "{violations:?}");
    assert!(
        violations
            .iter()
            .all(|violation| violation.code == ViolationCode::ParentCycle)
    );
    assert!(resolve(&cycle, 5).is_err());

    let orphan = minimal_layout(vec![plain_box("a", Some("ghost"))]);
    let violations = validate(&orphan, 5);
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert_eq!(violations[0].code, ViolationCode::UnknownParent);
    assert_eq!(violations[0].box_id.as_deref(), Some("a"));
}

#[test]
fn extent_declarations_are_exclusive() {
    let mut both = plain_box("both", None);
    both.anchor.right = Some(0);
    both.span.width = Some(10);
    let violations = validate(&minimal_layout(vec![both]), 5);
    assert!(
        violations.iter().any(
            |violation| violation.code == ViolationCode::BothAnchorAndSize
                && violation.box_id.as_deref() == Some("both")
        ),
        "{violations:?}"
    );

    let missing = BoxNode {
        id: "missing".to_owned(),
        parent: None,
        kind: BoxKind::Container,
        anchor: Anchor {
            left: Some(0),
            ..Anchor::default()
        },
        span: BoxSpan {
            height: Some(2),
            ..BoxSpan::default()
        },
        gap: 0,
        repeat: None,
        nudge: None,
    };
    let violations = validate(&minimal_layout(vec![missing]), 5);
    assert!(
        violations
            .iter()
            .any(|violation| violation.code == ViolationCode::MissingExtent
                && violation.box_id.as_deref() == Some("missing")),
        "{violations:?}"
    );
}

#[test]
fn negative_gap_and_size_are_violations() {
    let mut gap = plain_box("gap", None);
    gap.gap = -1;
    let violations = validate(&minimal_layout(vec![gap]), 5);
    assert!(
        violations
            .iter()
            .any(|violation| violation.code == ViolationCode::NegativeGap),
        "{violations:?}"
    );

    let mut size = plain_box("size", None);
    size.span.width = Some(-5);
    let violations = validate(&minimal_layout(vec![size]), 5);
    assert!(
        violations
            .iter()
            .any(|violation| violation.code == ViolationCode::NegativeSize),
        "{violations:?}"
    );
}

#[test]
fn repeat_wiring_is_validated() {
    let missing = minimal_layout(vec![repeat_owner("ghost")]);
    let violations = validate(&missing, 5);
    assert!(
        violations
            .iter()
            .any(|violation| violation.code == ViolationCode::RepeatTemplateMissing),
        "{violations:?}"
    );

    // The template exists but is a root, not a child of the repeating box.
    let mut detached = plain_box("row", None);
    detached.anchor = Anchor {
        left: Some(0),
        top: Some(0),
        right: Some(0),
        ..Anchor::default()
    };
    detached.span = BoxSpan {
        height: Some(10),
        ..BoxSpan::default()
    };
    let not_child = minimal_layout(vec![repeat_owner("row"), detached]);
    let violations = validate(&not_child, 5);
    assert!(
        violations
            .iter()
            .any(|violation| violation.code == ViolationCode::RepeatTemplateNotChild),
        "{violations:?}"
    );

    // item_h = 0 would divide by zero, so it is invalid.
    let mut zero = repeat_owner("row");
    zero.repeat.as_mut().expect("repeat is declared").item_h = 0;
    let mut template = plain_box("row", Some("list"));
    template.anchor = Anchor {
        left: Some(0),
        right: Some(0),
        ..Anchor::default()
    };
    template.span = BoxSpan {
        height: Some(10),
        ..BoxSpan::default()
    };
    let violations = validate(&minimal_layout(vec![zero, template]), 5);
    assert!(
        violations
            .iter()
            .any(|violation| violation.code == ViolationCode::RepeatInvalid),
        "{violations:?}"
    );
}

#[test]
fn scale_below_one_is_invalid() {
    let layout = law_example();
    let violations = validate(&layout, 0);
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert_eq!(violations[0].code, ViolationCode::InvalidScale);
    assert!(violations[0].box_id.is_none());
    assert!(matches!(
        resolve(&layout, 0),
        Err(errors) if errors.len() == 1 && errors[0].code == ViolationCode::InvalidScale
    ));
    assert!(matches!(
        resolve(&layout, -5),
        Err(errors) if errors[0].code == ViolationCode::InvalidScale
    ));
}

#[test]
fn conformance_reports_missing_unexpected_and_edge_mismatches() {
    let layout = law_example();
    let resolved = resolve(&layout, 5).expect("law example resolves");
    let measured: Vec<MeasuredBox> = resolved
        .boxes
        .iter()
        .map(|expected| MeasuredBox {
            id: expected.id.clone(),
            left: expected.rect.left,
            top: expected.rect.top,
            right: expected.rect.right,
            bottom: expected.rect.bottom,
        })
        .collect();
    assert!(compare_conformance(&resolved, &measured).is_empty());

    let mut shifted = measured.clone();
    shifted[0].left += 1;
    let mismatches = compare_conformance(&resolved, &shifted);
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    assert_eq!(mismatches[0].kind, MismatchKind::EdgeMismatch);
    assert_eq!(mismatches[0].box_id, resolved.boxes[0].id);
    assert_eq!(mismatches[0].expected, Some(resolved.boxes[0].rect));
    assert_eq!(
        mismatches[0].actual,
        Some(Rect {
            left: resolved.boxes[0].rect.left + 1,
            ..resolved.boxes[0].rect
        })
    );

    let mut missing = measured.clone();
    let dropped = missing.remove(1);
    let mismatches = compare_conformance(&resolved, &missing);
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    assert_eq!(mismatches[0].kind, MismatchKind::MissingMeasurement);
    assert_eq!(mismatches[0].box_id, dropped.id);
    assert_eq!(
        mismatches[0].expected,
        Some(Rect {
            left: dropped.left,
            top: dropped.top,
            right: dropped.right,
            bottom: dropped.bottom,
        })
    );
    assert!(mismatches[0].actual.is_none());

    let mut extra = measured.clone();
    extra.push(MeasuredBox {
        id: "ghost".to_owned(),
        left: 0,
        top: 0,
        right: 1,
        bottom: 1,
    });
    let mismatches = compare_conformance(&resolved, &extra);
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    assert_eq!(mismatches[0].kind, MismatchKind::UnexpectedMeasurement);
    assert_eq!(mismatches[0].box_id, "ghost");
    assert!(mismatches[0].expected.is_none());
    assert_eq!(
        mismatches[0].actual,
        Some(Rect {
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
        })
    );
}

/// Container `row` growing along X with one `tile` template column of 20 cells.
fn horizontal_list_layout() -> SurfaceLayout {
    SurfaceLayout {
        surface: "repeat-x".to_owned(),
        platform: Platform::Mobile,
        frame: Frame { cols: 66, rows: 20 },
        boxes: vec![
            BoxNode {
                id: "row".to_owned(),
                parent: None,
                kind: BoxKind::Container,
                anchor: Anchor {
                    left: Some(0),
                    top: Some(0),
                    right: Some(0),
                    bottom: Some(0),
                },
                span: BoxSpan::default(),
                gap: 0,
                repeat: Some(Repeat {
                    axis: RepeatAxis::X,
                    item: "tile".to_owned(),
                    item_h: 20,
                    gap: 1,
                    fill: false,
                }),
                nudge: None,
            },
            BoxNode {
                id: "tile".to_owned(),
                parent: Some("row".to_owned()),
                kind: BoxKind::Content,
                anchor: Anchor {
                    top: Some(0),
                    bottom: Some(0),
                    ..Anchor::default()
                },
                span: BoxSpan {
                    width: Some(20),
                    ..BoxSpan::default()
                },
                gap: 0,
                repeat: None,
                nudge: None,
            },
        ],
    }
}

#[test]
fn repeat_template_span_on_repeat_axis_must_match_item_h() {
    // The law example posts are 30 cells high with `item_h` = 30.
    assert!(validate(&law_example(), 5).is_empty());

    // A span equal to `item_h` is valid, and the span may be omitted.
    let matching = list_layout(175);
    assert!(validate(&matching, 3).is_empty());
    let mut omitted = list_layout(175);
    let item = omitted
        .boxes
        .iter_mut()
        .find(|node| node.id == "item")
        .expect("list_layout declares `item`");
    item.span.height = None;
    assert!(validate(&omitted, 3).is_empty());

    let mut mismatched = list_layout(175);
    let item = mismatched
        .boxes
        .iter_mut()
        .find(|node| node.id == "item")
        .expect("list_layout declares `item`");
    item.span.height = Some(29);
    let violations = validate(&mismatched, 3);
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert_eq!(violations[0].code, ViolationCode::RepeatInvalid);
    assert_eq!(violations[0].box_id.as_deref(), Some("item"));
    assert!(violations[0].message.contains("`height`"), "{violations:?}");
    assert!(violations[0].message.contains("`item_h`"), "{violations:?}");
    assert!(violations[0].message.contains("`list`"), "{violations:?}");
    assert!(violations[0].message.contains("29"), "{violations:?}");
    assert!(violations[0].message.contains("30"), "{violations:?}");
    assert!(matches!(
        resolve(&mismatched, 3),
        Err(errors) if errors.iter().any(|error| error.code == ViolationCode::RepeatInvalid)
    ));
}

#[test]
fn repeat_template_repeat_axis_forbids_anchors() {
    let mut near_only = list_layout(175);
    let item = near_only
        .boxes
        .iter_mut()
        .find(|node| node.id == "item")
        .expect("list_layout declares `item`");
    item.anchor.top = Some(0);
    let violations = validate(&near_only, 3);
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert_eq!(violations[0].code, ViolationCode::RepeatInvalid);
    assert_eq!(violations[0].box_id.as_deref(), Some("item"));
    assert!(violations[0].message.contains("`top`"), "{violations:?}");
    assert!(violations[0].message.contains("`list`"), "{violations:?}");

    let mut both = list_layout(175);
    let item = both
        .boxes
        .iter_mut()
        .find(|node| node.id == "item")
        .expect("list_layout declares `item`");
    item.anchor.top = Some(0);
    item.anchor.bottom = Some(0);
    let violations = validate(&both, 3);
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert_eq!(violations[0].code, ViolationCode::RepeatInvalid);
    assert_eq!(violations[0].box_id.as_deref(), Some("item"));
    assert!(violations[0].message.contains("`top`"), "{violations:?}");
    assert!(violations[0].message.contains("`bottom`"), "{violations:?}");
    assert!(violations[0].message.contains("`list`"), "{violations:?}");
    assert!(resolve(&both, 3).is_err());
}

#[test]
fn repeat_axis_x_template_mirrors_the_rule() {
    // Width 20 matches `item_h`; the cross axis is the top/bottom anchor pair.
    let matching = horizontal_list_layout();
    assert!(validate(&matching, 3).is_empty());
    let columns = resolve(&matching, 5).expect("valid layout");
    assert_eq!(
        columns
            .boxes
            .iter()
            .filter(|candidate| candidate.id.starts_with("tile["))
            .count(),
        3
    );

    let mut mismatched = horizontal_list_layout();
    let tile = mismatched
        .boxes
        .iter_mut()
        .find(|node| node.id == "tile")
        .expect("helper declares `tile`");
    tile.span.width = Some(19);
    let violations = validate(&mismatched, 3);
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert_eq!(violations[0].code, ViolationCode::RepeatInvalid);
    assert_eq!(violations[0].box_id.as_deref(), Some("tile"));
    assert!(violations[0].message.contains("`width`"), "{violations:?}");
    assert!(violations[0].message.contains("`row`"), "{violations:?}");
    assert!(violations[0].message.contains("19"), "{violations:?}");
    assert!(violations[0].message.contains("20"), "{violations:?}");

    // On the X repeat axis the forbidden pair is left/right, not top/bottom.
    let mut anchored = horizontal_list_layout();
    let tile = anchored
        .boxes
        .iter_mut()
        .find(|node| node.id == "tile")
        .expect("helper declares `tile`");
    tile.anchor.left = Some(0);
    let violations = validate(&anchored, 3);
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert_eq!(violations[0].code, ViolationCode::RepeatInvalid);
    assert_eq!(violations[0].box_id.as_deref(), Some("tile"));
    assert!(violations[0].message.contains("`left`"), "{violations:?}");
    assert!(violations[0].message.contains("`row`"), "{violations:?}");
    assert!(resolve(&anchored, 3).is_err());
}

/// `design/layout/web/feed.json` in code plus one template child: eight boxes,
/// `post` repeated along Y with `item_h = 28` and `gap = 2` (five rows at
/// `k = 5`, id `post[0..4]`).
fn feed_layout() -> SurfaceLayout {
    let content = |id: &str, parent: Option<&str>, anchor: Anchor, span: BoxSpan| BoxNode {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        kind: BoxKind::Content,
        anchor,
        span,
        gap: 0,
        repeat: None,
        nudge: None,
    };
    let inset = |top: i32| Anchor {
        left: Some(48),
        top: Some(top),
        right: Some(48),
        ..Anchor::default()
    };
    let height = |height: i32| BoxSpan {
        height: Some(height),
        ..BoxSpan::default()
    };
    SurfaceLayout {
        surface: "feed".to_owned(),
        platform: Platform::Web,
        frame: Frame {
            cols: 384,
            rows: 189,
        },
        boxes: vec![
            content("title", None, inset(3), height(9)),
            content("intro", None, inset(15), height(5)),
            content("compose", None, inset(23), height(5)),
            BoxNode {
                id: "list".to_owned(),
                parent: None,
                kind: BoxKind::Container,
                anchor: inset(31),
                span: height(148),
                gap: 2,
                repeat: Some(Repeat {
                    axis: RepeatAxis::Y,
                    item: "post".to_owned(),
                    item_h: 28,
                    gap: 2,
                    fill: false,
                }),
                nudge: None,
            },
            content(
                "post",
                Some("list"),
                Anchor {
                    left: Some(0),
                    right: Some(0),
                    ..Anchor::default()
                },
                height(28),
            ),
            content(
                "post_text",
                Some("post"),
                Anchor {
                    left: Some(2),
                    top: Some(2),
                    right: Some(2),
                    bottom: Some(14),
                },
                BoxSpan::default(),
            ),
            content(
                "post_actions",
                Some("post"),
                Anchor {
                    left: Some(2),
                    top: Some(16),
                    right: Some(2),
                    bottom: Some(2),
                },
                BoxSpan::default(),
            ),
            content("pagination", None, inset(181), height(6)),
        ],
    }
}

fn measure_all(layout: &ResolvedLayout) -> Vec<MeasuredBox> {
    layout
        .boxes
        .iter()
        .map(|expected| MeasuredBox {
            id: expected.id.clone(),
            left: expected.rect.left,
            top: expected.rect.top,
            right: expected.rect.right,
            bottom: expected.rect.bottom,
        })
        .collect()
}

/// 0-based repeat row encoded in a rendered id (`post[2]` → 2).
fn repeat_row(id: &str) -> Option<u32> {
    let inner = id.strip_suffix(']')?;
    let (_, row) = inner.rsplit_once('[')?;
    row.parse().ok()
}

/// Measurements of the repeat rows listed in `keep`; non-repeat boxes stay.
fn rows_only(measured: &[MeasuredBox], keep: &[u32]) -> Vec<MeasuredBox> {
    measured
        .iter()
        .filter(|candidate| repeat_row(&candidate.id).is_none_or(|row| keep.contains(&row)))
        .cloned()
        .collect()
}

#[test]
fn conformance_tolerates_a_short_repeat_tail() {
    let resolved = resolve(&feed_layout(), 5).expect("feed layout resolves");
    let measured = measure_all(&resolved);
    assert!(
        resolved
            .boxes
            .iter()
            .all(|candidate| candidate.id != "post[5]"),
        "the resolver stops at the capacity bound"
    );

    // Every rendered row measured: the feed fits the list exactly.
    let mismatches = compare_conformance(&resolved, &measured);
    assert!(mismatches.is_empty(), "{mismatches:?}");

    // Page 2 of 2 contains two posts: the trailing rows are a legal shortfall.
    let prefix = rows_only(&measured, &[0, 1]);
    let mismatches = compare_conformance(&resolved, &prefix);
    assert!(mismatches.is_empty(), "{mismatches:?}");

    // An empty list renders no rows at all; the tail is still legal.
    let empty = rows_only(&measured, &[]);
    let mismatches = compare_conformance(&resolved, &empty);
    assert!(mismatches.is_empty(), "{mismatches:?}");
}

#[test]
fn conformance_keeps_interior_repeat_gaps_strict() {
    let resolved = resolve(&feed_layout(), 5).expect("feed layout resolves");
    let measured = measure_all(&resolved);

    // Rows 0 and 2 measured, row 1 omitted: the hole is inside the rendered
    // prefix, so it is not a short tail.
    let hole = rows_only(&measured, &[0, 2]);
    let mismatches = compare_conformance(&resolved, &hole);
    assert_eq!(mismatches.len(), 3, "{mismatches:?}");
    assert!(
        mismatches
            .iter()
            .all(|mismatch| mismatch.kind == MismatchKind::MissingMeasurement),
        "{mismatches:?}"
    );
    let ids: Vec<&str> = mismatches
        .iter()
        .map(|mismatch| mismatch.box_id.as_str())
        .collect();
    assert_eq!(ids, ["post[1]", "post_text[1]", "post_actions[1]"]);

    // A row beyond the capacity bound is still unexpected.
    let mut extra = measured.clone();
    extra.push(MeasuredBox {
        id: "post[5]".to_owned(),
        left: 240,
        top: 905,
        right: 1680,
        bottom: 1045,
    });
    let mismatches = compare_conformance(&resolved, &extra);
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    assert_eq!(mismatches[0].kind, MismatchKind::UnexpectedMeasurement);
    assert_eq!(mismatches[0].box_id, "post[5]");
}

#[test]
fn conformance_still_requires_non_repeat_boxes() {
    let resolved = resolve(&feed_layout(), 5).expect("feed layout resolves");
    let measured = measure_all(&resolved);
    let without_title: Vec<MeasuredBox> = measured
        .into_iter()
        .filter(|candidate| candidate.id != "title")
        .collect();
    let mismatches = compare_conformance(&resolved, &without_title);
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    assert_eq!(mismatches[0].kind, MismatchKind::MissingMeasurement);
    assert_eq!(mismatches[0].box_id, "title");
}

#[test]
fn resolved_repeat_descendants_carry_the_repeat_slot() {
    let resolved = resolve(&feed_layout(), 5).expect("feed layout resolves");
    for row in 0..5 {
        for template in ["post", "post_text", "post_actions"] {
            let rendered = resolved_box(&resolved, &format!("{template}[{row}]"));
            assert_eq!(
                rendered.repeat,
                Some(RepeatSlot {
                    template: "post".to_owned(),
                    row,
                }),
                "{template}[{row}]"
            );
        }
    }
    assert!(resolved_box(&resolved, "title").repeat.is_none());
    assert!(resolved_box(&resolved, "list").repeat.is_none());
    assert!(
        resolved
            .boxes
            .iter()
            .all(|candidate| candidate.id != "post_text" && candidate.id != "post"),
        "the template itself is not rendered outside the repeat"
    );
}
