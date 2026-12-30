//! Who else is in the file: cursors, coordinates, expiry.
//!
//! The counterpart of `sync_tests.rs`, and the assertions are the opposite
//! shape — presence is ephemeral and lossy, so these check that a thing is
//! *dropped* rather than kept, and that nothing reaches the op log.

use super::*;
use sync::Loopback;
use sync::{Reply, Room};

fn open() -> Live<Loopback> {
    let mut live = Live::new(super::fixture::seeded(), Loopback::open(), "loopback");
    live.connect();
    live
}

/// Carry presence both ways between two editors through one room.
fn exchange(
    live: &mut Live<Loopback>,
    room: &mut Room,
    actor: u32,
    others: &mut [(&mut Live<Loopback>, u32)],
) {
    for message in live.outbound() {
        for reply in room.serve(actor, message) {
            match reply {
                Reply::Direct(m) => live.pump([m]),
                Reply::Broadcast(m) => {
                    live.pump([m.clone()]);
                    for (other, _) in others.iter_mut() {
                        other.pump([m.clone()]);
                    }
                }
                // Everyone except the sender — which is what makes a
                // cursor appear in the other tab and not in this one.
                Reply::Others(m) => {
                    for (other, _) in others.iter_mut() {
                        other.pump([m.clone()]);
                    }
                }
            }
        }
    }
}

/// **The headline.** Moving the pointer in one editor moves a cursor in
/// the other.
#[test]
fn a_pointer_in_one_editor_appears_in_the_other() {
    let mut room = Room::new();
    let (mut a, mut b) = (open(), open());
    a.set_name("Mira");
    b.set_name("Theo");
    let (actor_a, actor_b) = (room.join(), room.join());

    a.point(Some(Cursor::new(720, 450)));
    a.tick(0.0);
    exchange(&mut a, &mut room, actor_a, &mut [(&mut b, actor_b)]);

    let seen: Vec<_> = b.peers().peers().collect();
    assert_eq!(seen.len(), 1, "B sees somebody");
    assert_eq!(seen[0].name, "Mira");
    assert_eq!(seen[0].cursor, Some(Cursor::new(720, 450)));
    assert!(a.peers().is_empty(), "and A does not see itself");
}

/// A cursor must land where the sender's pointer actually was, on a
/// window of a different size. This is what document space is for.
#[test]
fn a_cursor_survives_two_different_window_sizes() {
    let sender = open();
    // A wide window: the pointer is at the middle of an 800x500 plate.
    let at = sender
        .to_document(400.0, 250.0, 800.0, 500.0)
        .expect("a position");
    assert_eq!(at, Cursor::new(720, 450), "the middle of the document");

    // A narrow one, laid out at a different size and offset.
    let mut viewer = open();
    viewer.measured([240.0, 36.0, 400.0, 300.0]);
    let (x, y) = viewer.to_screen(at).expect("a screen position");
    assert!(
        (x - (240.0 + 200.0)).abs() < 0.5 && (y - (36.0 + 150.0)).abs() < 0.5,
        "still the middle of the plate, not the middle of the window: {x},{y}"
    );
}

#[test]
fn a_cursor_is_not_placed_before_the_surface_is_known() {
    let live = open();
    assert_eq!(
        live.to_screen(Cursor::new(0, 0)),
        None,
        "every peer in the corner for one frame is a visible twitch"
    );
}

#[test]
fn a_pointer_outside_a_zero_sized_plate_is_not_a_position() {
    let live = open();
    assert_eq!(live.to_document(1.0, 1.0, 0.0, 0.0), None);
}

/// The conversion must not bias every cursor up and left.
#[test]
fn document_coordinates_round_rather_than_truncate() {
    let live = open();
    // 0.6 of a document point.
    let at = live
        .to_document(0.6, 0.6, DOC[0], DOC[1])
        .expect("a position");
    assert_eq!(at, Cursor::new(1, 1), "rounded, not floored");
}

#[test]
fn a_peer_that_leaves_stops_being_drawn() {
    let mut room = Room::new();
    let (mut a, mut b) = (open(), open());
    a.set_name("Mira");
    let (actor_a, actor_b) = (room.join(), room.join());

    a.point(Some(Cursor::new(1, 1)));
    a.tick(0.0);
    exchange(&mut a, &mut room, actor_a, &mut [(&mut b, actor_b)]);
    assert_eq!(b.peers().len(), 1);

    for reply in room.leave(actor_a) {
        if let Reply::Others(m) = reply {
            b.pump([m]);
        }
    }
    assert!(b.peers().is_empty());
}

/// A tab that crashed never says goodbye.
#[test]
fn a_silent_peer_expires_on_a_tick() {
    let mut room = Room::new();
    let (mut a, mut b) = (open(), open());
    a.set_name("Mira");
    let (actor_a, actor_b) = (room.join(), room.join());
    a.point(Some(Cursor::new(1, 1)));
    a.tick(0.0);
    b.tick(0.0);
    exchange(&mut a, &mut room, actor_a, &mut [(&mut b, actor_b)]);
    assert_eq!(b.peers().len(), 1);

    b.tick(sync::presence::TIMEOUT + 0.1);
    assert!(b.peers().is_empty(), "gone without a goodbye");
}

/// Losing the link must not leave a room full of cursors on screen.
#[test]
fn going_offline_clears_the_other_cursors() {
    let mut room = Room::new();
    let (mut a, mut b) = (open(), open());
    a.set_name("Mira");
    let (actor_a, actor_b) = (room.join(), room.join());
    a.point(Some(Cursor::new(1, 1)));
    a.tick(0.0);
    exchange(&mut a, &mut room, actor_a, &mut [(&mut b, actor_b)]);
    assert_eq!(b.peers().len(), 1);

    b.link.transport_mut().disconnect();
    b.tick(1.0);
    assert!(
        b.peers().is_empty(),
        "their connection is gone, so drawing them is drawing a lie"
    );
}

/// Presence must never become an op, no matter how much the pointer moves.
#[test]
fn moving_the_pointer_never_queues_an_op() {
    let mut room = Room::new();
    let mut live = open();
    let actor = room.join();

    let mut now = 0.0;
    for i in 0..200 {
        now += 0.01;
        live.point(Some(Cursor::new(i, i)));
        live.tick(now);
        exchange(&mut live, &mut room, actor, &mut []);
    }

    assert!(live.link.pending().is_empty(), "nothing queued");
    assert!(room.log().is_empty(), "and nothing logged");
    assert_eq!(live.revision, 0, "and the document never changed");
}

/// An offline editor keeps working, and its cursor is simply not sent.
#[test]
fn an_offline_pointer_is_dropped_rather_than_queued() {
    let mut live = Live::new(super::fixture::seeded(), Loopback::default(), "loopback");
    live.point(Some(Cursor::new(5, 5)));
    live.tick(0.0);

    assert!(live.outbound().is_empty(), "nothing went out");
    assert!(live.link.pending().is_empty(), "and nothing is waiting to");
    assert_eq!(live.status(), Status::Offline);
}

/// A peer nobody can see for three seconds after a reconnect looks broken.
#[test]
fn reconnecting_announces_without_waiting_for_a_heartbeat() {
    let mut live = Live::new(super::fixture::seeded(), Loopback::open(), "loopback");
    live.tick(0.0);
    live.point(Some(Cursor::new(1, 1)));
    live.tick(0.1);
    live.outbound();

    live.link.transport_mut().disconnect();
    live.tick(1.0);
    live.link.transport_mut().reconnect();
    live.tick(1.1);

    let sent = live.outbound();
    assert!(
        sent.iter()
            .any(|m| matches!(m, docwire::ClientMessage::Presence { .. })),
        "said hello straight away: {sent:?}"
    );
}

/// Presence has its own repaint edge: ops return from `receive` and repaint
/// that way; peers do not, and a cursor that only moved when something else
/// caused a frame looked frozen in the first built-app test.
#[test]
fn presence_marks_the_frame_dirty_once() {
    let mut live = open();
    assert!(!live.take_presence_dirty(), "clean until somebody arrives");
    live.pump([docwire::ServerMessage::Presence {
        peer: docwire::Peer {
            actor: 9,
            name: "Mira".into(),
            cursor: Some(Cursor::new(10, 10)),
            following: None,
        },
    }]);
    assert!(live.take_presence_dirty(), "an arrival is a repaint");
    assert!(!live.take_presence_dirty(), "taking it clears it");

    live.pump([docwire::ServerMessage::PresenceLeft { actor: 9 }]);
    assert!(live.take_presence_dirty(), "a leave is a repaint too");
}
