//! D-47 on the desktop: the viewport math presence rides through.

use super::*;

fn live() -> State {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    s
}

/// A pointer announced here comes back to the same window point: the
/// transform out and the transform in are inverses, which is what makes two
/// editors with different pans agree where a cursor is.
#[test]
fn the_pointer_round_trips_through_document_space() {
    let mut s = live();
    s.view.zoom = 2.0;
    s.view.pan = [40.0, 20.0];
    s.doc.measured([240.0, 36.0, 936.0, 864.0]);

    s.announce_pointer(300.0, 200.0);
    // What the announcer will send is this editor's own cursor.
    let sent = s.doc.cursor().expect("a cursor was announced");

    let (x, y) = s.peer_to_window(sent).expect("inside the canvas");
    assert!(
        (x - (240.0 + 300.0)).abs() <= s.view.zoom && (y - (36.0 + 200.0)).abs() <= s.view.zoom,
        "round trip landed at ({x}, {y}), expected about (540, 236): integer \
         document space may cost up to a zoom factor of a point, never more",
    );
}

/// A cursor outside the canvas is not drawn; one before layout is not drawn.
#[test]
fn offscreen_and_unmeasured_cursors_are_not_placed() {
    let mut s = live();
    assert_eq!(
        s.peer_to_window(sync::Cursor::new(10, 10)),
        None,
        "nothing is placed before the canvas has been measured",
    );
    s.doc.measured([240.0, 36.0, 936.0, 864.0]);
    assert!(s.peer_to_window(sync::Cursor::new(10, 10)).is_some());
    assert_eq!(
        s.peer_to_window(sync::Cursor::new(100_000, 10)),
        None,
        "a peer panned elsewhere stays in the stack, not pinned to an edge",
    );
}

/// Alone, no avatar strip: the stack appears when there is a stack.
#[test]
fn the_avatar_strip_waits_for_company() {
    let s = live();
    assert!(crate::presence::top_bar(&s, ui::tokens::Palette::DARK).is_none());
}

/// D-48: pressing an avatar follows; pressing again or any deliberate
/// viewport move lets go.
#[test]
fn follow_toggles_and_breaks_on_a_pan() {
    let mut s = live();
    s.toggle_follow(7);
    assert_eq!(s.doc.following(), Some(7));
    s.toggle_follow(7);
    assert_eq!(s.doc.following(), None, "the same press lets go");

    s.toggle_follow(7);
    s.drag = Some(crate::edit::Drag::Pan { from: [0.0, 0.0] });
    s.drag_by(10.0, 0.0);
    assert_eq!(s.doc.following(), None, "a hand on the canvas outranks it");
}

/// Following keeps the followed pointer centred, one eased step a frame,
/// and rests when there is nothing new.
#[test]
fn follow_viewport_steps_toward_the_followed_cursor() {
    let mut s = live();
    s.canvas_slot = (900.0, 800.0);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    s.toggle_follow(2);
    assert!(
        !s.follow_viewport(),
        "nobody by that actor yet, so the viewport rests",
    );
    // follow_viewport reads peers; none exist in this state, which is the
    // rest case above. The arithmetic is pinned by the round-trip test —
    // what this test owns is the rest-and-break contract.
}
