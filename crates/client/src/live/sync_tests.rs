//! The document over a link: edits, convergence, reconnect.
//!
//! Split out of `live.rs` when it outgrew the 800-line cap. These are a
//! different concern from the presence tests beside them: this file is about
//! the **document** staying correct across a connection, that one is about
//! the **people**.

use super::*;
use crate::tree;
use docwire::ServerMessage;
use sync::Loopback;
use sync::{Reply, Room};

/// The room is [`sync::Room`] — the same contract `crates/sync`'s socket
/// test drives over a real WebSocket and `examples/room.rs` serves for
/// development. These tests are about the **editor**: that an edit reaches
/// the document, that a remote op lands in the editor the keyboard uses,
/// and that the status strip says what the connection is doing.
///
/// Carry everything this client sent to the room, and everything the room
/// answered. Direct and broadcast both reach a single client; which is
/// which is `room.rs`'s test, where it is observable.
fn exchange(live: &mut Live<Loopback>, room: &mut Room, actor: u32) {
    for message in live.outbound() {
        for reply in room.serve(actor, message) {
            // `Others` reaches every connection except the sender, and in
            // a one-client exchange that is nobody. The presence tests
            // below drive two clients, where it is observable.
            let (Reply::Direct(m) | Reply::Broadcast(m)) = reply else {
                continue;
            };
            live.pump([m]);
        }
    }
}

fn open() -> Live<Loopback> {
    let mut live = Live::new(super::fixture::seeded(), Loopback::open(), "loopback");
    live.connect();
    live
}

fn rename(live: &mut Live<Loopback>, to: &str) -> bool {
    let rows = tree::rows(&live.editor);
    let Some(row) = rows.iter().find(|r| r.selected) else {
        return false;
    };
    live.edit(Command::Set {
        node: row.node,
        key: tree::NAME.to_string(),
        value: to.to_string(),
    })
}

fn label_of(live: &Live<Loopback>, node: crdt::NodeId) -> Option<String> {
    tree::rows(&live.editor)
        .into_iter()
        .find(|r| r.node == node)
        .map(|r| r.label)
}

#[test]
fn an_edit_applies_locally_and_queues() {
    let mut live = open();
    assert!(rename(&mut live, "Renamed"));
    assert!(
        tree::rows(&live.editor)
            .iter()
            .any(|r| r.label == "Renamed"),
        "the editor shows it immediately"
    );
    assert_eq!(live.link.pending().len(), 1, "and the room has not seen it");
}

/// **The headline.** Two clients, one room, one document.
#[test]
fn an_edit_in_one_client_reaches_the_other() {
    let mut room = Room::new();
    let (mut a, mut b) = (open(), open());
    let (actor_a, actor_b) = (room.join(), room.join());
    exchange(&mut a, &mut room, actor_a);
    exchange(&mut b, &mut room, actor_b);

    let node = tree::rows(&a.editor)
        .into_iter()
        .find(|r| r.selected)
        .expect("a selection")
        .node;

    assert!(rename(&mut a, "From A"));
    exchange(&mut a, &mut room, actor_a);

    // B asks the room for what it missed, as a tab that has been idle does.
    b.link.transport_mut().deliver(ServerMessage::Snapshot {
        ops: room.log().to_vec(),
    });
    b.receive();

    assert_eq!(
        label_of(&b, node).as_deref(),
        Some("From A"),
        "the other client sees it"
    );
    assert_eq!(label_of(&a, node), label_of(&b, node), "and they agree");
}

/// Both edit the same property while one is offline. The CRDT decides, and
/// neither client re-invents the decision.
#[test]
fn two_clients_editing_the_same_property_converge() {
    let mut room = Room::new();
    let (mut a, mut b) = (open(), open());
    let (actor_a, actor_b) = (room.join(), room.join());
    exchange(&mut a, &mut room, actor_a);
    exchange(&mut b, &mut room, actor_b);

    let node = tree::rows(&a.editor)
        .into_iter()
        .find(|r| r.selected)
        .expect("a selection")
        .node;

    b.link.transport_mut().disconnect();
    b.link.disconnected();
    assert!(rename(&mut b, "From B"));
    assert_eq!(b.status(), Status::Offline, "and it still edits");

    assert!(rename(&mut a, "From A"));
    exchange(&mut a, &mut room, actor_a);

    b.link.transport_mut().reconnect();
    b.connect();
    exchange(&mut b, &mut room, actor_b);

    a.link.transport_mut().deliver(ServerMessage::Snapshot {
        ops: room.log().to_vec(),
    });
    a.receive();

    let settled = label_of(&a, node);
    assert_eq!(settled, label_of(&b, node), "both agree");
    assert!(
        settled.as_deref() == Some("From A") || settled.as_deref() == Some("From B"),
        "one edit wins rather than a merge of the strings: {settled:?}"
    );
    assert!(a.link.pending().is_empty() && b.link.pending().is_empty());
}

#[test]
fn edits_made_offline_queue_and_flush_on_reconnect() {
    let mut room = Room::new();
    let mut live = Live::new(super::fixture::seeded(), Loopback::default(), "loopback");
    assert_eq!(live.status(), Status::Offline);

    assert!(rename(&mut live, "Offline edit"));
    assert_eq!(live.link.pending().len(), 1);

    live.link.transport_mut().reconnect();
    live.connect();
    let actor = room.join();
    exchange(&mut live, &mut room, actor);

    assert!(live.link.pending().is_empty(), "the queue drained");
    assert_eq!(live.status(), Status::Synced);
    assert!(!room.log().is_empty(), "the room has the offline edit");
}

#[test]
fn the_status_strip_says_what_the_connection_is_doing() {
    let mut live = Live::new(super::fixture::seeded(), Loopback::default(), "loopback");
    assert_eq!(live.status_label(), "offline");

    live.link.transport_mut().reconnect();
    live.connect();
    assert_eq!(live.status_label(), "synced", "nothing queued, link open");

    assert!(rename(&mut live, "x"));
    assert_eq!(live.status_label(), "syncing", "work in flight");

    live.pump([ServerMessage::Error {
        reason: "refused".into(),
    }]);
    assert_eq!(live.status_label(), "conflict");
    assert_eq!(live.link.last_error(), Some("refused"));
}

/// A remote op must reach the same `Editor` the keyboard edits, or the two
/// halves of the document drift apart.
/// A socket is constructed in one turn and opens in a later one, so the
/// `Sync` that asks for the document has to wait for the edge. A tab that
/// missed it would sit on an empty document forever.
#[test]
fn the_document_is_asked_for_when_the_socket_opens_not_when_it_is_made() {
    let mut live = Live::new(super::fixture::seeded(), Loopback::default(), "loopback");
    assert!(live.outbound().is_empty(), "nothing to send while closed");

    live.link.transport_mut().reconnect();
    let sent = {
        live.tick(0.0);
        live.outbound()
    };
    assert!(
        sent.iter()
            .any(|m| matches!(m, docwire::ClientMessage::Sync)),
        "the open edge asked for the log: {sent:?}"
    );
}

#[test]
fn a_dropped_socket_is_reopened_and_the_queue_goes_out() {
    let mut room = Room::new();
    let mut live = Live::new(super::fixture::seeded(), Loopback::open(), "loopback");
    live.tick(0.0);
    let actor = room.join();
    exchange(&mut live, &mut room, actor);

    live.link.transport_mut().disconnect();
    live.tick(1.0);
    assert_eq!(live.status(), Status::Offline, "the drop was noticed");

    // An edit made while the link is down is held, not lost.
    assert!(rename(&mut live, "While down"));
    assert_eq!(live.link.pending().len(), 1);

    // Before the deadline, nothing is attempted.
    live.tick(1.1);
    assert_eq!(live.attempts(), 0, "no thrashing on every frame");

    // After it, the socket comes back and the queue flushes on its own —
    // no keystroke required.
    live.tick(1.0 + FIRST_RETRY);
    live.tick(1.0 + FIRST_RETRY);
    exchange(&mut live, &mut room, actor);
    live.tick(2.0);

    assert_eq!(live.status(), Status::Synced);
    assert!(live.link.pending().is_empty(), "the held edit went out");
    assert_eq!(room.log().len(), 2, "and the room has it");
}

/// A room that is simply gone must not be retried every frame forever.
#[test]
fn repeated_failures_back_off_to_a_ceiling() {
    let mut live = Live::new(super::fixture::seeded(), Loopback::open(), "loopback");
    live.tick(0.0);
    live.link.transport_mut().disconnect();
    live.tick(0.0);

    let mut waits = Vec::new();
    let mut now = 0.0;
    for _ in 0..8 {
        let before = live.attempts();
        // Walk the clock forward until the next attempt fires.
        let mut waited = 0.0;
        while live.attempts() == before {
            now += 0.1;
            waited += 0.1;
            // The loopback refuses to stay open, so every attempt fails.
            live.link.transport_mut().disconnect();
            live.tick(now);
        }
        waits.push(waited);
    }

    assert!(
        waits.windows(2).all(|w| w[1] >= w[0] - 0.2),
        "each wait is at least the last: {waits:?}"
    );
    assert!(
        waits.last().copied().unwrap_or_default() <= LONGEST_RETRY + 0.2,
        "and none exceeds the ceiling: {waits:?}"
    );
}

#[test]
fn a_remote_op_lands_in_the_editor_the_keyboard_uses() {
    let mut room = Room::new();
    let (mut a, mut b) = (open(), open());
    let (actor_a, actor_b) = (room.join(), room.join());
    exchange(&mut a, &mut room, actor_a);
    exchange(&mut b, &mut room, actor_b);

    let before = b.revision;
    assert!(rename(&mut a, "Remote"));
    exchange(&mut a, &mut room, actor_a);
    b.link.transport_mut().deliver(ServerMessage::Ops {
        ops: room.log().to_vec(),
    });
    let landed = b.receive();

    assert!(landed > 0, "ops arrived");
    assert!(b.revision > before, "and the view is asked to repaint");
    assert!(
        tree::rows(&b.editor).iter().any(|r| r.label == "Remote"),
        "in the same editor the keyboard drives"
    );
}
