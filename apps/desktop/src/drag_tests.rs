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
