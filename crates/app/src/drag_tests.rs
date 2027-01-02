//! Dragging: resizing by a handle, and panning the view.
//!
//! Split from `canvas_tests.rs` at the 800-line cap. The seam these share is
//! the one thing that makes a drag different from a click: **its deltas are
//! totals, not increments**, so every one of these drives a sequence of events
//! and asserts the last one alone decides the result.

use crate::live::fixture::empty_file;

/// Dragging a corner handle resizes the node.
///
/// **The handles were drawn and inert.** They are the most direct promise a
/// canvas makes: eight squares that say "take hold of me". This drives the
/// bottom-right one and asserts the class string carries the new size.
#[test]
fn dragging_a_corner_handle_resizes_the_selection() {
    let mut s = empty_file();
    s.insert_frame(1440.0, 900.0);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];

    let rect = s.selection_rect().expect("a selection");
    // Grab the bottom-right corner, in slot points.
    s.begin_drag(rect.0 + rect.2, rect.1 + rect.3);
    assert!(
        matches!(s.drag, Some(crate::edit::Drag::Resize { .. })),
        "pressing a handle starts a resize, not a pan: {:?}",
        s.drag,
    );

    s.drag_by(-200.0, -100.0);
    s.end_drag();

    let node = s.doc.editor.selection().key().expect("a selection");
    let class = s
        .doc
        .editor
        .document()
        .get(node, client::layout::CLASS)
        .unwrap_or_default();
    assert!(
        class.contains("w-[1240px]"),
        "the width followed the drag: {class}",
    );
    assert!(
        class.contains("h-[800px]"),
        "and so did the height: {class}",
    );
}

/// An edge handle moves one axis and leaves the other alone.
#[test]
fn an_edge_handle_resizes_one_axis() {
    let mut s = empty_file();
    s.insert_frame(1440.0, 900.0);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];

    let rect = s.selection_rect().expect("a selection");
    // The right edge's midpoint.
    let press = (rect.0 + rect.2, rect.1 + rect.3 / 2.0);
    s.begin_drag(press.0, press.1);
    s.drag_by(-40.0, -300.0);
    s.end_drag();

    let node = s.doc.editor.selection().key().expect("a selection");
    let class = s
        .doc
        .editor
        .document()
        .get(node, client::layout::CLASS)
        .unwrap_or_default();
    assert!(class.contains("w-[1400px]"), "{class}");
    assert!(
        class.contains("h-[900px]"),
        "the vertical drag was ignored by a horizontal handle: {class}",
    );
}

/// A drag that starts away from a handle moves rather than resizes.
///
/// **The guard that stops a resize starting anywhere on the canvas.** Without
/// it, dragging in empty space silently reshapes whatever was selected. The
/// order matters too: a handle sits on its node's edge, so testing the node
/// first would mean the handles could never be grabbed at all.
#[test]
fn a_drag_away_from_a_handle_moves_instead_of_resizing() {
    let mut s = empty_file();
    s.insert_frame(1440.0, 900.0);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];

    let rect = s.selection_rect().expect("a selection");
    let before = (rect.2, rect.3);
    s.begin_drag(rect.0 + rect.2 / 2.0, rect.1 + rect.3 / 2.0);
    assert!(
        matches!(s.drag, Some(crate::edit::Drag::Move { .. })),
        "the middle of a box moves it: {:?}",
        s.drag,
    );

    s.drag_by(50.0, 50.0);
    let after = s.selection_rect().expect("still selected");
    assert_eq!(
        (after.2, after.3),
        before,
        "a move changes where a node is, never how big it is",
    );
}

/// Zoom scales the drag, so the edge tracks the pointer.
///
/// **At half zoom a point of travel is two canvas units.** Resizing by the raw
/// delta makes the edge lag the finger by half, which reads as the handle
/// being slippery.
#[test]
fn a_resize_follows_the_pointer_at_any_zoom() {
    let mut s = empty_file();
    s.insert_frame(1440.0, 900.0);
    s.view.zoom = 0.5;
    s.view.pan = [0.0, 0.0];

    let rect = s.selection_rect().expect("a selection");
    // The press is in slot points, so the corner's canvas position scales by
    // the zoom to get there.
    s.begin_drag(
        (rect.0 + rect.2 - s.view.pan[0]) * s.view.zoom,
        (rect.1 + rect.3 - s.view.pan[1]) * s.view.zoom,
    );
    assert!(matches!(s.drag, Some(crate::edit::Drag::Resize { .. })));

    s.drag_by(-50.0, 0.0);
    s.end_drag();

    let node = s.doc.editor.selection().key().expect("a selection");
    let class = s
        .doc
        .editor
        .document()
        .get(node, client::layout::CLASS)
        .unwrap_or_default();
    assert!(
        class.contains("w-[1340px]"),
        "50 points at 50% is 100 canvas units: {class}",
    );
}

/// A drag's deltas are totals, so repeating them does not compound.
///
/// **This is the bug the unit tests missed and the app showed.** Rune's `dx`
/// is "pointer travel since the press", and the first version applied each
/// event as an increment against a freshly-measured box. Four move events of a
/// 160-point drag took a frame from 1440 wide to 369. The tests passed because
/// each called `drag_by` exactly once.
#[test]
fn a_drag_is_idempotent_across_the_events_of_one_gesture() {
    let mut s = empty_file();
    s.insert_frame(1440.0, 900.0);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];

    let rect = s.selection_rect().expect("a selection");
    s.begin_drag(rect.0 + rect.2, rect.1 + rect.3);

    // The event stream of one gesture: growing totals, not increments.
    for (dx, dy) in [(-40.0, -20.0), (-90.0, -60.0), (-160.0, -110.0)] {
        s.drag_by(dx, dy);
    }
    s.end_drag();

    let node = s.doc.editor.selection().key().expect("a selection");
    let class = s
        .doc
        .editor
        .document()
        .get(node, client::layout::CLASS)
        .unwrap_or_default();
    assert!(
        class.contains("w-[1280px]") && class.contains("h-[790px]"),
        "the last total alone decides the size: {class}",
    );
}

/// Panning is anchored the same way, for the same reason.
#[test]
fn panning_does_not_compound_across_a_gesture() {
    let mut s = empty_file();
    s.insert_frame(1440.0, 900.0);
    s.view.zoom = 1.0;
    s.view.pan = [100.0, 100.0];
    s.tool = crate::tools::Tool::Hand;

    s.begin_drag(0.0, 0.0);
    for (dx, dy) in [(10.0, 10.0), (30.0, 30.0), (50.0, 50.0)] {
        s.drag_by(dx, dy);
    }
    s.end_drag();

    assert_eq!(
        s.view.pan,
        [50.0, 50.0],
        "the pan is the press position minus the total travel, once",
    );
}

/// Dragging a node into a frame reparents it.
///
/// **Inside an auto-layout parent there is no free position**, so moving is
/// reordering or reparenting. D-033 makes every frame auto layout, so a drag
/// that wrote x and y would be one the next layout pass discards.
#[test]
fn dragging_a_node_into_a_frame_reparents_it() {
    let mut s = empty_file();
    s.insert_frame(1440.0, 900.0);
    let page = s.doc.editor.selection().key().expect("the page frame");

    // Two frames side by side inside the page.
    let mut make = |parent: crdt::NodeId, class: &str| {
        s.doc
            .run(client::Command::Insert {
                parent,
                place: client::Place::Last,
                props: vec![
                    (client::tree::NAME.to_string(), "Box".to_owned()),
                    (client::tree::TAG.to_string(), "div".to_owned()),
                    (client::layout::CLASS.to_string(), class.to_owned()),
                ],
            })
            .expect("a frame")
            .ops
            .iter()
            .find_map(|op| match op {
                crdt::Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .expect("an insert makes a node")
    };
    let first = make(page, "flex flex-col w-[400px] h-[300px]");
    let second = make(page, "flex flex-col w-[400px] h-[300px]");

    assert!(
        s.doc.editor.children(page).contains(&second),
        "the second box starts in the page",
    );

    // Drag the second box onto the first.
    let rect = {
        s.doc.editor.selection_mut().select(first);
        s.selection_rect().expect("the first box")
    };
    s.doc.editor.selection_mut().select(second);
    s.move_selection_to(rect.0 + rect.2 / 2.0, rect.1 + rect.3 / 2.0);

    assert!(
        s.doc.editor.children(first).contains(&second),
        "the box moved into the frame it was dropped on",
    );
    assert!(
        !s.doc.editor.children(page).contains(&second),
        "and left the one it came from",
    );
}

/// A node cannot be dropped inside itself.
///
/// **The cycle a tree cannot represent.** The command refuses it, but refusing
/// here keeps a step that does nothing off the undo stack.
#[test]
fn a_frame_cannot_be_dropped_into_itself() {
    let mut s = empty_file();
    s.insert_frame(1440.0, 900.0);
    let page = s.doc.editor.selection().key().expect("a frame");

    let before = s.doc.editor.children(client::ROOT);
    let rect = s.selection_rect().expect("the frame");
    s.move_selection_to(rect.0 + rect.2 / 2.0, rect.1 + rect.3 / 2.0);

    assert_eq!(
        s.doc.editor.children(client::ROOT),
        before,
        "nothing moved, and nothing was pushed onto the undo stack",
    );
    assert!(
        s.doc.editor.children(page).is_empty(),
        "the frame did not become its own child",
    );
}

/// Shift-clicking adds to the selection, and clicking it again removes it.
#[test]
fn shift_click_toggles_a_node_in_the_selection() {
    let mut s = empty_file();
    s.insert_frame(1440.0, 900.0);
    let page = s.doc.editor.selection().key().expect("the page");

    let child = s
        .doc
        .run(client::Command::Insert {
            parent: page,
            place: client::Place::Last,
            props: vec![
                (client::tree::NAME.to_string(), "Box".to_owned()),
                (client::tree::TAG.to_string(), "div".to_owned()),
                (
                    client::layout::CLASS.to_string(),
                    "flex w-[200px] h-[100px]".to_owned(),
                ),
            ],
        })
        .expect("a child")
        .ops
        .iter()
        .find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("an insert makes a node");

    s.doc.editor.selection_mut().select(page);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];

    s.doc.editor.selection_mut().select(child);
    let rect = s.selection_rect().expect("the child");
    s.doc.editor.selection_mut().select(page);

    s.pointer = Some((rect.0 + rect.2 / 2.0, rect.1 + rect.3 / 2.0));
    s.toggle_at_pointer();
    assert_eq!(s.doc.editor.selection().len(), 2, "shift added the child");

    s.toggle_at_pointer();
    assert_eq!(
        s.doc.editor.selection().len(),
        1,
        "and shift-clicking it again took it back out, which is the only way \
         to drop one node without starting over",
    );
}

/// A marquee catches what it touches, not only what it contains.
///
/// **Intersecting is Figma's default and the useful one**: requiring a node to
/// be wholly inside means you cannot sweep a column of rows without starting
/// outside the frame that holds them.
#[test]
fn a_marquee_catches_what_it_touches() {
    let mut s = empty_file();
    s.insert_frame(1440.0, 900.0);
    let page = s.doc.editor.selection().key().expect("the page");

    for _ in 0..3 {
        s.doc
            .run(client::Command::Insert {
                parent: page,
                place: client::Place::Last,
                props: vec![
                    (client::tree::NAME.to_string(), "Row".to_owned()),
                    (client::tree::TAG.to_string(), "div".to_owned()),
                    (
                        client::layout::CLASS.to_string(),
                        "flex w-[400px] h-[100px]".to_owned(),
                    ),
                ],
            })
            .expect("a row");
    }

    let inset = crate::document_scene::INSET;
    // A sweep across the top two rows only, clipping rather than containing.
    s.select_in((inset - 20.0, inset - 20.0), (inset + 50.0, inset + 150.0));

    assert_eq!(
        s.doc.editor.selection().len(),
        2,
        "the sweep caught the rows it crossed: {:?}",
        s.doc.editor.selection().nodes(),
    );
    assert!(
        !s.doc.editor.selection().contains(page),
        "and never the page, which would select the whole document every sweep",
    );
}

/// Dropping inside an auto-layout parent reorders, rather than appending.
///
/// **Every frame is auto layout (D-033), so there is no free position inside
/// one and moving *is* reordering.** A drop that always appended was the whole
/// of what dragging did, which made it useless for the thing it is most used
/// for: putting a row above the row already there.
#[test]
fn dragging_a_row_above_another_puts_it_above() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);

    // A column with three rows in it, so "above" and "below" both exist.
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let column = insert(&mut s, page, "flex flex-col w-[400px] h-[300px]");
    let first = insert(&mut s, column, "w-[400px] h-[80px] bg-line");
    let second = insert(&mut s, column, "w-[400px] h-[80px] bg-muted");
    let third = insert(&mut s, column, "w-[400px] h-[80px] bg-ink");
    assert_eq!(s.doc.editor.children(column), vec![first, second, third]);

    // The third row, dragged onto the top half of the first.
    let boxes =
        crate::document_scene::rects(&s.doc.editor, s.active_page().expect("a page"), s.active());
    let top = boxes
        .iter()
        .find(|r| r.node == first)
        .expect("the first row is laid out");
    let inset = crate::document_scene::INSET;
    s.doc.editor.selection_mut().select(third);
    s.move_selection_to(top.x + inset + top.w / 2.0, top.y + inset + top.h * 0.12);

    assert_eq!(
        s.doc.editor.children(column),
        vec![third, first, second],
        "it landed above the row it was dropped on, not at the end",
    );
}

/// The bottom half of a row drops below it, not above.
#[test]
fn dragging_onto_the_lower_half_drops_below() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let column = insert(&mut s, page, "flex flex-col w-[400px] h-[300px]");
    let first = insert(&mut s, column, "w-[400px] h-[80px] bg-line");
    let second = insert(&mut s, column, "w-[400px] h-[80px] bg-muted");
    let third = insert(&mut s, column, "w-[400px] h-[80px] bg-ink");

    let boxes =
        crate::document_scene::rects(&s.doc.editor, s.active_page().expect("a page"), s.active());
    let top = boxes.iter().find(|r| r.node == first).expect("laid out");
    let inset = crate::document_scene::INSET;
    s.doc.editor.selection_mut().select(third);
    s.move_selection_to(top.x + inset + top.w / 2.0, top.y + inset + top.h * 0.88);

    assert_eq!(
        s.doc.editor.children(column),
        vec![first, third, second],
        "below the first, which is above the second",
    );
}

/// A row reorders along the row's own axis, not always vertically.
#[test]
fn a_row_reorders_on_x() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let bar = insert(&mut s, page, "flex flex-row w-[400px] h-[80px]");
    let left = insert(&mut s, bar, "w-[100px] h-[80px] bg-line");
    let middle = insert(&mut s, bar, "w-[100px] h-[80px] bg-muted");
    let right = insert(&mut s, bar, "w-[100px] h-[80px] bg-ink");

    let boxes =
        crate::document_scene::rects(&s.doc.editor, s.active_page().expect("a page"), s.active());
    let first = boxes.iter().find(|r| r.node == left).expect("laid out");
    let inset = crate::document_scene::INSET;
    s.doc.editor.selection_mut().select(right);
    s.move_selection_to(
        first.x + inset + first.w * 0.12,
        first.y + inset + first.h / 2.0,
    );

    assert_eq!(
        s.doc.editor.children(bar),
        vec![right, left, middle],
        "the left quarter of the first cell is before it",
    );
}

/// Insert a child and return it.
fn insert(s: &mut crate::State, parent: crdt::NodeId, class: &str) -> crdt::NodeId {
    let applied = s
        .doc
        .run(client::Command::Insert {
            parent,
            place: client::Place::Last,
            props: vec![
                (client::tree::TAG.to_string(), "div".to_owned()),
                (client::layout::CLASS.to_string(), class.to_owned()),
            ],
        })
        .expect("the insert lands");
    applied
        .ops
        .iter()
        .find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("a node id")
}

/// The line a drag draws is where the drop actually lands.
///
/// **The two have to be one calculation.** A line that promised one place
/// while the edit chose another would be worse than no line: the person would
/// learn to distrust it and drag by trial and error instead.
#[test]
fn the_insertion_line_is_where_the_drop_goes() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let column = insert(&mut s, page, "flex flex-col w-[400px] h-[300px]");
    let first = insert(&mut s, column, "w-[400px] h-[80px] bg-line");
    let second = insert(&mut s, column, "w-[400px] h-[80px] bg-muted");
    let third = insert(&mut s, column, "w-[400px] h-[80px] bg-ink");

    let boxes =
        crate::document_scene::rects(&s.doc.editor, s.active_page().expect("a page"), s.active());
    let top = boxes.iter().find(|r| r.node == first).expect("laid out");
    let inset = crate::document_scene::INSET;
    let (x, y) = (top.x + inset + top.w / 2.0, top.y + inset + top.h * 0.12);

    let line = crate::document_scene::insertion_line(
        &s.doc.editor,
        s.active_page().expect("a page"),
        s.active(),
        x,
        y,
        third,
    )
    .expect("a line, because the drop has somewhere to go");
    assert!(
        (line.1 - (top.y + inset)).abs() < 2.0,
        "the line sits on the first row's top edge: {line:?}",
    );
    assert!(
        line.2 > line.3,
        "and it lies across the column, not down it"
    );

    // And the drop agrees with it.
    s.doc.editor.selection_mut().select(third);
    s.move_selection_to(x, y);
    assert_eq!(s.doc.editor.children(column), vec![third, first, second]);
}

/// With nothing under the pointer there is no line, rather than one at zero.
#[test]
fn a_drag_over_nothing_draws_no_line() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let node = insert(&mut s, page, "w-[40px] h-[40px] bg-ink");
    assert_eq!(
        crate::document_scene::insertion_line(
            &s.doc.editor,
            s.active_page().expect("a page"),
            s.active(),
            -500.0,
            -500.0,
            node
        ),
        None,
    );
}

/// A whole drag is one edit, and one undo puts it back.
///
/// **The defect this replaces**: a move was applied on every pointer event, so
/// dragging a node across the canvas wrote one `Move` command per position.
/// The tree churned under the pointer, and undoing what a person experienced
/// as one movement took forty presses. The drag now only draws where it would
/// land; the drop is the edit.
#[test]
fn a_drag_is_one_edit_and_one_undo() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let column = insert(&mut s, page, "flex flex-col w-[400px] h-[300px]");
    let first = insert(&mut s, column, "w-[400px] h-[80px] bg-line");
    let second = insert(&mut s, column, "w-[400px] h-[80px] bg-muted");
    let third = insert(&mut s, column, "w-[400px] h-[80px] bg-ink");
    let before = s.doc.editor.children(column);

    let boxes =
        crate::document_scene::rects(&s.doc.editor, s.active_page().expect("a page"), s.active());
    let inset = crate::document_scene::INSET;
    let at = |node| {
        let rect = boxes
            .iter()
            .find(|r| r.node == node)
            .copied()
            .expect("laid out");
        (
            rect.x + inset + rect.w / 2.0,
            rect.y + inset + rect.h * 0.12,
        )
    };
    let from = at(third);
    let to = at(first);

    s.doc.editor.selection_mut().select(third);
    s.begin_drag(from.0, from.1);
    // Four events of one gesture, each a total from the press.
    for step in 1..=4_u8 {
        let fraction = f32::from(step) / 4.0;
        s.drag_by((to.0 - from.0) * fraction, (to.1 - from.1) * fraction);
        assert_eq!(
            s.doc.editor.children(column),
            before,
            "nothing moves until the drag ends (step {step})",
        );
        assert!(
            s.insertion_for_test().is_some(),
            "but the line says where it would land (step {step})",
        );
    }
    s.end_drag();

    assert_eq!(s.doc.editor.children(column), vec![third, first, second]);
    s.undo();
    assert_eq!(
        s.doc.editor.children(column),
        before,
        "one undo, for one gesture",
    );
}

/// A resize snaps its edge to a sibling's, and says which one it caught.
///
/// **What snapping means in an auto-layout document.** D-033 gives a node no
/// free position, so there is nothing to snap a *move* to: the position is
/// the order. What a person is lining up is a size, so that is what snaps.
#[test]
fn a_resize_snaps_to_a_siblings_edge() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let column = insert(&mut s, page, "flex flex-col w-[400px] h-[300px]");
    let wide = insert(&mut s, column, "w-[300px] h-[40px] bg-line");
    let narrow = insert(&mut s, column, "w-[260px] h-[40px] bg-muted");

    // 296 is four points short of the wide row, well inside the reach.
    s.doc.editor.selection_mut().select(narrow);
    let snapped = crate::document_scene::snap_size(
        &s.doc.editor,
        s.active_page().expect("a page"),
        s.active(),
        narrow,
        (296.0, 40.0),
        crate::document_scene::Grip { x: 1, y: 0 },
        crate::document_scene::SNAP_REACH,
    );
    assert!(
        (snapped.w - 300.0).abs() < 0.5,
        "it caught the wide row's edge: {snapped:?}",
    );
    assert!(snapped.guide_x.is_some(), "and says so with a guide");

    // Far from anything, nothing snaps and no guide is drawn.
    let free = crate::document_scene::snap_size(
        &s.doc.editor,
        s.active_page().expect("a page"),
        s.active(),
        narrow,
        (180.0, 40.0),
        crate::document_scene::Grip { x: 1, y: 0 },
        crate::document_scene::SNAP_REACH,
    );
    assert!((free.w - 180.0).abs() < f32::EPSILON, "{free:?}");
    assert_eq!(free.guide_x, None);
    assert_eq!(wide, s.doc.editor.children(column)[0], "arrangement intact");
}

/// A whole resize gesture snaps, and the guide goes when the mouse comes up.
#[test]
fn a_resize_gesture_snaps_and_clears_its_guide() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let column = insert(&mut s, page, "flex flex-col w-[400px] h-[300px]");
    insert(&mut s, column, "w-[300px] h-[40px] bg-line");
    let narrow = insert(&mut s, column, "w-[260px] h-[40px] bg-muted");

    s.doc.editor.selection_mut().select(narrow);
    let rect = s.selection_rect().expect("a selection");
    // The right edge's midpoint, dragged to four points short of 300.
    s.begin_drag(rect.0 + rect.2, rect.1 + rect.3 / 2.0);
    s.drag_by(36.0, 0.0);

    let class = s
        .doc
        .editor
        .document()
        .get(narrow, client::layout::CLASS)
        .unwrap_or_default();
    assert!(
        class.contains("w-[300px]"),
        "the drag landed on the sibling's edge: {class}",
    );
    assert!(s.guides.0.is_some(), "and a guide says which edge");

    s.end_drag();
    assert_eq!(s.guides, (None, None), "a guide outlives nothing");
}

/// A guide is only drawn for the axis the grip moves.
///
/// **The defect this replaces was visible in one screenshot**: dragging a
/// node's right edge drew a horizontal line across the page, because the
/// height happened to sit near a sibling's bottom edge. A guide for the side
/// that is standing still points at something the drag is not doing.
#[test]
fn an_edge_handle_guides_one_axis_only() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let column = insert(&mut s, page, "flex flex-col w-[400px] h-[300px]");
    insert(&mut s, column, "w-[300px] h-[40px] bg-line");
    let narrow = insert(&mut s, column, "w-[260px] h-[40px] bg-muted");

    // Both sides are near a sibling's edge; only the horizontal grip moves.
    let snapped = crate::document_scene::snap_size(
        &s.doc.editor,
        s.active_page().expect("a page"),
        s.active(),
        narrow,
        (296.0, 40.0),
        crate::document_scene::Grip { x: 1, y: 0 },
        crate::document_scene::SNAP_REACH,
    );
    assert!(
        snapped.guide_x.is_some(),
        "the axis being dragged: {snapped:?}"
    );
    assert_eq!(snapped.guide_y, None, "and only that one: {snapped:?}");
}
