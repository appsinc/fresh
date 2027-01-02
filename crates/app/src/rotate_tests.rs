//! Rotation: reading the class, writing it back, and composing it down the
//! tree. The gesture's own tests sit at the bottom, because the pure math is
//! what a headless test can actually drive.

use super::*;

// --- reading the class ------------------------------------------------------

#[test]
fn the_three_spellings_read_as_degrees() {
    assert_eq!(degrees_of("rotate-45"), Some(45.0));
    assert_eq!(degrees_of("-rotate-45"), Some(-45.0));
    assert_eq!(degrees_of("rotate-[33.5deg]"), Some(33.5));
    assert_eq!(degrees_of("rotate-[-12.5deg]"), Some(-12.5));
}

#[test]
fn lookalikes_are_not_rotations() {
    // Other utilities, malformed values, and the wrong unit all read as "no
    // rotation declared" rather than as a guess.
    assert_eq!(degrees_of("rotate"), None);
    assert_eq!(degrees_of("rotate-"), None);
    assert_eq!(degrees_of("rotate-[45]"), None);
    assert_eq!(degrees_of("rotate-[45px]"), None);
    assert_eq!(degrees_of("rotate-x-45"), None, "a 3D axis is not in v1");
    assert_eq!(degrees_of("w-[45px]"), None);
}

#[test]
fn the_last_rotation_in_a_list_wins() {
    let theme = doc::theme::Theme::default();
    let (classes, _) = doc::class::parse("rotate-12 rotate-45", &theme);
    assert_eq!(from_classes(&classes), 45.0);
    let (classes, _) = doc::class::parse("flex w-[100px]", &theme);
    assert_eq!(from_classes(&classes), 0.0, "no rotation reads as none");
}

// --- writing the class ------------------------------------------------------

#[test]
fn a_scale_value_writes_the_scale_name() {
    assert_eq!(class_for(45.0).as_deref(), Some("rotate-45"));
    assert_eq!(class_for(-90.0).as_deref(), Some("-rotate-90"));
    assert_eq!(class_for(180.0).as_deref(), Some("rotate-180"));
}

#[test]
fn anything_else_writes_the_arbitrary_form_to_one_decimal() {
    assert_eq!(class_for(33.46).as_deref(), Some("rotate-[33.5deg]"));
    assert_eq!(class_for(-33.46).as_deref(), Some("rotate-[-33.5deg]"));
    // An integer off the scale still drops the pointless decimal.
    assert_eq!(class_for(30.0).as_deref(), Some("rotate-[30deg]"));
}

#[test]
fn zero_writes_no_class_at_all() {
    // "Not rotated" is the absence of the class, not `rotate-0`: a class that
    // declares the default is a token the file carries for nothing.
    assert_eq!(class_for(0.0), None);
    assert_eq!(class_for(360.0), None);
    assert_eq!(class_for(0.04), None, "a drift below one decimal is zero");
}

#[test]
fn angles_wrap_into_a_half_turn_either_way() {
    assert_eq!(normalise(370.0), 10.0);
    assert_eq!(normalise(-190.0), 170.0);
    assert_eq!(normalise(180.0), 180.0);
    assert_eq!(class_for(370.0).as_deref(), Some("rotate-[10deg]"));
}

#[test]
fn every_written_class_parses_back_into_the_subset() {
    let theme = doc::theme::Theme::default();
    for degrees in [45.0, -90.0, 33.46, -0.3, 179.96, 15.0] {
        let class = class_for(degrees).expect("a non-zero angle writes a class");
        let (classes, report) = doc::class::parse(&class, &theme);
        assert!(
            report.is_authorable(),
            "{class} must be authorable, got rejects: {:?}",
            report.rejects(),
        );
        let read = from_classes(&classes);
        let wrote = (normalise(degrees) * 10.0).round() / 10.0;
        assert!(
            (read - wrote).abs() < 0.01,
            "{class} read back as {read}, wrote {wrote}",
        );
    }
}

#[test]
fn rewriting_replaces_the_rotation_and_nothing_else() {
    assert_eq!(
        rewrite("flex w-[100px] rotate-12", 45.0),
        "flex w-[100px] rotate-45",
    );
    assert_eq!(
        rewrite("rotate-[10deg] bg-page", -30.0),
        "bg-page rotate-[-30deg]",
    );
    // Back to zero takes the class out entirely.
    assert_eq!(rewrite("rotate-45 flex", 0.0), "flex");
    // A variant-prefixed rotation is a different state's value, not this
    // write's to change.
    assert_eq!(
        rewrite("hover:rotate-12 rotate-3", 45.0),
        "hover:rotate-12 rotate-45",
    );
}

// --- the rigid map ----------------------------------------------------------

#[test]
fn a_rotation_about_a_centre_fixes_that_centre() {
    let turn = Rigid::about(1.1, [40.0, 60.0]);
    let back = turn.apply([40.0, 60.0]);
    assert!((back[0] - 40.0).abs() < 1e-4 && (back[1] - 60.0).abs() < 1e-4);
}

#[test]
fn a_quarter_turn_is_clockwise_on_screen() {
    // CSS's rotate(90deg) takes a point to the right of the centre to below
    // it; y grows downward, so "below" is +y. The canvas must agree with the
    // browser here or the golden test would be comparing two conventions.
    let turn = Rigid::about(core::f32::consts::FRAC_PI_2, [0.0, 0.0]);
    let moved = turn.apply([10.0, 0.0]);
    assert!((moved[0]).abs() < 1e-4 && (moved[1] - 10.0).abs() < 1e-4);
}

#[test]
fn composition_applies_the_inner_map_first() {
    let inner = Rigid::about(0.4, [10.0, 0.0]);
    let outer = Rigid::about(-0.9, [3.0, 7.0]);
    let p = [25.0, -8.0];
    let stepped = outer.apply(inner.apply(p));
    let composed = outer.compose(inner).apply(p);
    assert!((stepped[0] - composed[0]).abs() < 1e-3);
    assert!((stepped[1] - composed[1]).abs() < 1e-3);
}

// --- composition down the tree ----------------------------------------------

/// A frame, a child inside it, and a rotation on each.
fn rotated_pair(parent_class: &str, child_class: &str) -> (crate::State, NodeId, NodeId) {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("the frame");
    let set = |s: &mut crate::State, node, value: &str| {
        s.doc
            .run(client::Command::Set {
                node,
                key: client::layout::CLASS.to_string(),
                value: value.to_string(),
            })
            .expect("the class lands");
    };
    set(
        &mut s,
        frame,
        &format!("flex flex-col w-[400px] h-[300px] {parent_class}"),
    );
    let applied = s
        .doc
        .run(client::Command::Insert {
            parent: frame,
            place: client::Place::Last,
            props: vec![
                (client::tree::NAME.to_string(), "Child".to_owned()),
                (client::tree::TAG.to_string(), "div".to_owned()),
                (
                    client::layout::CLASS.to_string(),
                    format!("w-[100px] h-[50px] {child_class}"),
                ),
            ],
        })
        .expect("the child lands");
    let child = applied
        .ops
        .iter()
        .find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("an inserted node");
    (s, frame, child)
}

fn spins_of(s: &crate::State) -> HashMap<NodeId, Spin> {
    let page = s.active_page().expect("a page");
    let active = s.active();
    let theme = crate::document::theme(&s.doc.editor);
    let library = client::component::library(&s.doc.editor);
    let rects = crate::document_scene::rects(&s.doc.editor, page, active);
    spins(&s.doc.editor, &rects, &library, &theme, None)
}

#[test]
fn an_unrotated_document_composes_to_nothing() {
    let (s, frame, child) = rotated_pair("", "");
    let page = s.active_page().expect("a page");
    let active = s.active();
    let rects = crate::document_scene::rects(&s.doc.editor, page, active);
    let all = spins_of(&s);
    for node in [frame, child] {
        let spin = all.get(&node).expect("a spin per node");
        assert_eq!(spin.angle, 0.0);
        assert_eq!(spin.map, Rigid::IDENTITY, "no ancestor turned anything");
        let solved = rects.iter().find(|r| r.node == node).expect("solved");
        assert_eq!(
            spin.centre,
            [
                solved.x + INSET + solved.w / 2.0,
                solved.y + INSET + solved.h / 2.0,
            ],
            "the centre is exactly the solved one",
        );
    }
}

#[test]
fn a_child_inherits_its_parents_rotation_on_top_of_its_own() {
    let (s, frame, child) = rotated_pair("rotate-90", "rotate-45");
    let all = spins_of(&s);
    let frame_spin = all.get(&frame).expect("the frame's spin");
    let child_spin = all.get(&child).expect("the child's spin");
    assert!((frame_spin.angle - 90.0_f32.to_radians()).abs() < 1e-5);
    assert!(
        (child_spin.angle - 135.0_f32.to_radians()).abs() < 1e-5,
        "the angles add: 90 inherited and 45 of its own",
    );
}

#[test]
fn a_half_turned_parent_reflects_its_childs_centre_through_its_own() {
    // rotate-180 about the parent's centre sends every interior point p to
    // 2c - p, which pins the composition without re-deriving it: the child's
    // final centre must be its solved centre reflected through the parent's.
    let (s, frame, child) = rotated_pair("rotate-180", "");
    let page = s.active_page().expect("a page");
    let active = s.active();
    let rects = crate::document_scene::rects(&s.doc.editor, page, active);
    let at = |node: NodeId| {
        let r = rects.iter().find(|r| r.node == node).expect("solved");
        [r.x + INSET + r.w / 2.0, r.y + INSET + r.h / 2.0]
    };
    let (pc, cc) = (at(frame), at(child));
    let all = spins_of(&s);
    let spin = all.get(&child).expect("the child's spin");
    assert!((spin.centre[0] - (2.0 * pc[0] - cc[0])).abs() < 1e-3);
    assert!((spin.centre[1] - (2.0 * pc[1] - cc[1])).abs() < 1e-3);
    assert!(
        (spin.angle - core::f32::consts::PI).abs() < 1e-5,
        "the child turned with its parent though it declared nothing",
    );
}

#[test]
fn a_preview_substitutes_one_nodes_angle_without_touching_the_document() {
    let (s, frame, _) = rotated_pair("rotate-45", "");
    let page = s.active_page().expect("a page");
    let active = s.active();
    let theme = crate::document::theme(&s.doc.editor);
    let library = client::component::library(&s.doc.editor);
    let rects = crate::document_scene::rects(&s.doc.editor, page, active);
    let previewed = spins(&s.doc.editor, &rects, &library, &theme, Some((frame, 30.0)));
    let spin = previewed.get(&frame).expect("the frame's spin");
    assert!((spin.angle - 30.0_f32.to_radians()).abs() < 1e-5);
    let class = s
        .doc
        .editor
        .document()
        .get(frame, client::layout::CLASS)
        .unwrap_or_default();
    assert!(
        class.contains("rotate-45"),
        "the document still says 45: a preview is not a write",
    );
}

// --- selection chrome ---------------------------------------------------------

/// The scene's 7 x 7 nodes, which are the selection handles.
fn handle_nodes(s: &crate::State) -> Vec<canvas::Node> {
    let mut atlas = typeset::atlas::Atlas::new();
    let scene = crate::document_scene::scene(
        &s.doc.editor,
        s.active_page().expect("a page"),
        s.active(),
        [0.0, 0.0, 0.0, 0.0],
        &mut atlas,
        crate::document_scene::Overlay::default(),
    );
    scene
        .nodes()
        .iter()
        .copied()
        .filter(|n| (n.rect[2] - 7.0).abs() < 0.01 && (n.rect[3] - 7.0).abs() < 0.01)
        .collect()
}

#[test]
fn the_eight_handles_turn_with_the_selection() {
    let (mut s, frame, _) = rotated_pair("rotate-90", "");
    s.doc.editor.selection_mut().select(frame);
    let handles = handle_nodes(&s);
    assert_eq!(handles.len(), 8, "eight handles, turned or not");

    let page = s.active_page().expect("a page");
    let rects = crate::document_scene::rects(&s.doc.editor, page, s.active());
    let own = rects.iter().find(|r| r.node == frame).expect("solved");
    let (cx, cy) = (own.x + INSET + own.w / 2.0, own.y + INSET + own.h / 2.0);
    let (hw, hh) = (own.w / 2.0, own.h / 2.0);

    // A quarter turn clockwise takes a grip's offset (x, y) to (-y, x):
    // independent arithmetic, so this is not the Rigid checking itself.
    let expected: Vec<(f32, f32)> = [
        (-hw, -hh),
        (0.0, -hh),
        (hw, -hh),
        (hw, 0.0),
        (hw, hh),
        (0.0, hh),
        (-hw, hh),
        (-hw, 0.0),
    ]
    .into_iter()
    .map(|(x, y)| (cx - y, cy + x))
    .collect();

    let centres: Vec<(f32, f32)> = handles
        .iter()
        .map(|n| (n.rect[0] + 3.5, n.rect[1] + 3.5))
        .collect();
    for want in &expected {
        assert!(
            centres
                .iter()
                .any(|c| (c.0 - want.0).abs() < 0.01 && (c.1 - want.1).abs() < 0.01),
            "a handle is centred on {want:?}; found {centres:?}",
        );
    }
    for handle in &handles {
        assert!(
            (handle.angle - 90.0_f32.to_radians()).abs() < 1e-5,
            "the little square tilts with the ring it sits on",
        );
    }
}

#[test]
fn the_grip_zones_sit_on_the_drawn_handles() {
    let (mut s, frame, _) = rotated_pair("rotate-90", "");
    s.doc.editor.selection_mut().select(frame);
    let sel = s.selection_spin().expect("a selection");
    let (w, h) = sel.size;
    let rect = (
        sel.spin.centre[0] - w / 2.0,
        sel.spin.centre[1] - h / 2.0,
        w,
        h,
    );

    // Every drawn handle answers to a grip at its own centre.
    for handle in handle_nodes(&s) {
        let (hx, hy) = (handle.rect[0] + 3.5, handle.rect[1] + 3.5);
        assert!(
            crate::document_scene::grip_at(hx, hy, rect, sel.spin.angle, 4.0).is_some(),
            "a drawn handle at ({hx}, {hy}) must be grabbable there",
        );
    }
    // And the corner the rotation vacated is no longer one.
    let vacated = (rect.0 + w, rect.1);
    assert!(
        crate::document_scene::grip_at(vacated.0, vacated.1, rect, sel.spin.angle, 4.0).is_none(),
        "the unrotated corner has no handle on it any more",
    );
}

#[test]
fn pressing_a_turned_corner_handle_starts_a_resize() {
    let (mut s, frame, _) = rotated_pair("rotate-90", "");
    s.doc.editor.selection_mut().select(frame);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    let corner = handle_nodes(&s)
        .first()
        .map(|n| (n.rect[0] + 3.5, n.rect[1] + 3.5))
        .expect("a handle");
    s.begin_drag(corner.0, corner.1);
    assert!(
        matches!(s.drag, Some(crate::edit::Drag::Resize { .. })),
        "a drawn handle is a resize wherever the rotation put it: {:?}",
        s.drag,
    );
}

// --- the hit test -------------------------------------------------------------

#[test]
fn a_rotated_node_is_hit_where_it_is_drawn_not_where_it_was_solved() {
    // A 400 x 300 frame turned a quarter: the picture is 300 wide and 400
    // tall about the same centre. Both probes sit inside exactly one of the
    // two boxes, so each click distinguishes "undid the rotation" from
    // "ignored it".
    let (s, frame, _) = rotated_pair("rotate-90", "");
    let page = s.active_page().expect("a page");
    let active = s.active();
    let rects = crate::document_scene::rects(&s.doc.editor, page, active);
    let own = rects.iter().find(|r| r.node == frame).expect("solved");
    let (cx, cy) = (own.x + INSET + own.w / 2.0, own.y + INSET + own.h / 2.0);

    // The visually vacated corner: inside the unrotated 400-wide box, outside
    // the turned one. Missing the frame lands on the page behind it.
    let miss = crate::document_scene::hit(
        &s.doc.editor,
        page,
        active,
        cx + own.w / 2.0 - 5.0,
        cy - own.h / 2.0 + 5.0,
    );
    assert_eq!(
        miss,
        Some(page),
        "the unrotated corner region is empty canvas once the frame turns",
    );

    // Inside the turned shape, outside the unrotated box: below the old
    // bottom edge but within the quarter-turned extent.
    let hit = crate::document_scene::hit(
        &s.doc.editor,
        page,
        active,
        cx + 40.0,
        cy + own.h / 2.0 + 30.0,
    );
    assert_eq!(
        hit,
        Some(frame),
        "the turned shape is clickable where it is"
    );
}

#[test]
fn an_unrotated_document_hits_exactly_as_before() {
    let (s, frame, child) = rotated_pair("", "");
    let page = s.active_page().expect("a page");
    let active = s.active();
    let rects = crate::document_scene::rects(&s.doc.editor, page, active);
    let at = |node: NodeId| {
        rects
            .iter()
            .find(|r| r.node == node)
            .copied()
            .expect("solved")
    };
    let (f, c) = (at(frame), at(child));
    // The child wins where both contain the point; the frame where only it
    // does.
    assert_eq!(
        crate::document_scene::hit(
            &s.doc.editor,
            page,
            active,
            c.x + INSET + c.w / 2.0,
            c.y + INSET + c.h / 2.0,
        ),
        Some(child),
    );
    assert_eq!(
        crate::document_scene::hit(
            &s.doc.editor,
            page,
            active,
            f.x + INSET + f.w - 1.0,
            f.y + INSET + f.h - 1.0,
        ),
        Some(frame),
    );
}

// --- the gesture ----------------------------------------------------------------

#[test]
fn the_gesture_turns_by_exactly_what_the_pointer_swept() {
    let centre = [100.0, 100.0];
    // Pressed to the right of the centre, dragged to below it: a quarter turn
    // clockwise, whatever angle the node already carried.
    let from = bearing(centre, 160.0, 100.0);
    let to = bearing(centre, 100.0, 160.0);
    assert!((turned(0.0, from, to, false) - 90.0).abs() < 1e-4);
    assert!((turned(30.0, from, to, false) - 120.0).abs() < 1e-4);
    // And the result wraps rather than counting past a half turn.
    assert!((turned(150.0, from, to, false) - -120.0).abs() < 1e-4);
}

#[test]
fn shift_snaps_to_fifteen_degree_steps() {
    assert_eq!(turned(0.0, 0.0, 40.0, true), 45.0);
    assert_eq!(turned(0.0, 0.0, 37.0, true), 30.0);
    assert_eq!(turned(0.0, 0.0, -8.0, true), -15.0);
    assert_eq!(turned(0.0, 0.0, 3.0, true), 0.0);
}

#[test]
fn the_rotate_band_sits_just_outside_each_corner() {
    let centre = [100.0, 100.0];
    let size = (80.0, 40.0);
    // Diagonally outside the bottom-right corner (140, 120), within reach.
    assert!(corner_band(148.0, 128.0, centre, size, 0.0, 7.0));
    // Inside the box is never the band, however close to the corner.
    assert!(!corner_band(138.0, 118.0, centre, size, 0.0, 7.0));
    // Outside an edge's midpoint is not a corner.
    assert!(!corner_band(100.0, 128.0, centre, size, 0.0, 7.0));
    // And past the band's reach is an ordinary click.
    assert!(!corner_band(165.0, 145.0, centre, size, 0.0, 7.0));
    // The band follows a turned box: a quarter turn swaps the extents, so the
    // flat box's corner zone moves and the turned corner answers instead.
    let quarter = core::f32::consts::FRAC_PI_2;
    assert!(corner_band(128.0, 148.0, centre, size, quarter, 7.0));
    assert!(!corner_band(148.0, 128.0, centre, size, quarter, 7.0));
}

/// The node's class string, owned, so the state can keep being driven.
fn class_of(s: &crate::State, node: NodeId) -> String {
    s.doc
        .editor
        .document()
        .get(node, client::layout::CLASS)
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn dragging_outside_a_corner_rotates_and_undoes_in_one_step() {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(200.0, 100.0);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    let node = s.doc.editor.selection().key().expect("the frame");
    let before = class_of(&s, node);

    let sel = s.selection_spin().expect("a selection");
    let [cx, cy] = sel.spin.centre;
    // Just outside the bottom-right corner handle: in the band, not on the
    // grip.
    let press = (cx + 110.0, cy + 60.0);
    s.begin_drag(press.0, press.1);
    assert!(
        matches!(s.drag, Some(crate::edit::Drag::Rotate { .. })),
        "a press in the band starts a rotation, got {:?}",
        s.drag,
    );

    // A quarter turn: the press point swept to where rotate(90deg) sends it.
    let swept = (cx - 60.0, cy + 110.0);
    s.drag_by(swept.0 - press.0, swept.1 - press.1);
    assert!(
        matches!(s.drag, Some(crate::edit::Drag::Rotate { to, .. }) if (to - 90.0).abs() < 0.1),
        "the preview follows the pointer: {:?}",
        s.drag,
    );
    assert_eq!(
        class_of(&s, node),
        before,
        "mid-drag the document is untouched: the turn is a preview",
    );

    s.end_drag();
    let class = class_of(&s, node);
    assert!(
        class.contains("rotate-90"),
        "the gesture landed on the scale name: {class}",
    );

    s.undo();
    assert_eq!(
        class_of(&s, node),
        before,
        "one undo takes the whole gesture back",
    );
    s.redo();
    assert!(
        class_of(&s, node).contains("rotate-90"),
        "and redo puts it back",
    );
}

#[test]
fn a_gesture_that_lands_where_it_started_is_not_an_undo_step() {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(200.0, 100.0);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    let edits = s.edits;

    let sel = s.selection_spin().expect("a selection");
    let [cx, cy] = sel.spin.centre;
    s.begin_drag(cx + 110.0, cy + 60.0);
    s.drag_by(0.0, 0.0);
    s.end_drag();
    assert_eq!(s.edits, edits, "no turn, no write, nothing to undo");
}
