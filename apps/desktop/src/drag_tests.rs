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

/// A drag that starts away from a handle does not resize.
///
/// **The guard that stops a resize starting anywhere on the canvas.** Without
/// it, dragging in empty space silently reshapes whatever was selected.
#[test]
fn a_drag_away_from_a_handle_does_not_resize() {
    let mut s = empty_file();
    s.insert_frame(1440.0, 900.0);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];

    let rect = s.selection_rect().expect("a selection");
    let press = (rect.0 + rect.2 / 2.0, rect.1 + rect.3 / 2.0);
    s.begin_drag(press.0, press.1);
    assert_eq!(s.drag, None, "the middle of a box is not a handle");

    let before = s.selection_rect();
    s.drag_by(50.0, 50.0);
    assert_eq!(s.selection_rect(), before, "and nothing moved");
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
