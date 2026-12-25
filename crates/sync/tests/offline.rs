//! Offline, reconnect and the conflict case.
//!
//! `AGENTS.md` names these as what `crates/sync` must prove: *"Offline queue,
//! reconnect and merge, including the conflict case. Offline is normal
//! operation and must be tested as such."*
//!
//! **Not one of these opens a socket.** The `Loopback` transport puts both ends
//! in the process, and a `Room` below replays `DocRoom`'s contract — assign an
//! actor, echo with it, keep a log. A test that needed a network would be marked
//! flaky and then ignored, and the behaviour it covers is the behaviour a
//! laptop lid-close exercises several times a day.

use crdt::{Document, FracIndex, Op, Stamp};
use docwire::{ClientMessage, ServerMessage, WireOp};
use sync::{Loopback, Status, SyncClient, Transport};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

/// `DocRoom`'s contract, in the process.
///
/// Mirrors `apps/api/src/doc_room.rs`: actors start at **1**, the actor comes
/// from the connection and never from the message, the log is the state, and a
/// batch is accepted whole or not at all.
#[derive(Debug, Default)]
struct Room {
    log: Vec<WireOp>,
    next_actor: u32,
}

impl Room {
    fn new() -> Self {
        Self {
            log: Vec::new(),
            next_actor: 1,
        }
    }

    fn join(&mut self) -> u32 {
        let actor = self.next_actor;
        self.next_actor += 1;
        actor
    }

    /// Take what a client sent and produce what the room would send back.
    fn serve(&mut self, actor: u32, sent: Vec<ClientMessage>) -> Vec<ServerMessage> {
        let mut out = Vec::new();
        for message in sent {
            match message {
                // The fixture room is a sync room; MCP frames belong to the
                // real one in apps/api and are not its business.
                ClientMessage::Mcp { .. } => {}
                ClientMessage::Sync => out.push(ServerMessage::Snapshot {
                    ops: self.log.clone(),
                }),
                ClientMessage::Ops { ops } => {
                    let mut accepted = Vec::new();
                    for mut op in ops {
                        op.actor = actor; // the room's, always
                        accepted.push(op);
                    }
                    self.log.extend(accepted.iter().cloned());
                    out.push(ServerMessage::Ops { ops: accepted });
                }
            }
        }
        out
    }

    /// What every converged client must agree on.
    fn document(&self) -> Document {
        let mut doc = Document::new();
        for wire in &self.log {
            if let Ok(op) = wire.clone().into_op(wire.actor) {
                doc.apply(&op);
            }
        }
        doc
    }
}

/// Set a property on a node — the op every test below edits with.
fn set(node: u64, key: &'static str, value: &'static str) -> impl FnOnce(Stamp) -> Op {
    move |stamp| Op::SetProperty {
        node,
        key: key.to_string(),
        value: value.to_string(),
        stamp,
    }
}

/// Pump one client against the room once.
fn exchange(client: &mut SyncClient<Loopback>, room: &mut Room, actor: u32) {
    let sent = client.link_mut().take_outbound();
    for reply in room.serve(actor, sent) {
        client.link_mut().deliver(reply);
    }
    client.receive();
}

#[test]
fn an_edit_applies_locally_before_anything_is_sent() {
    let mut client = SyncClient::new(Loopback::open());
    client.edit(set(1, "class", "flex"));

    assert_eq!(
        client.document().get(1, "class"),
        Some("flex"),
        "the editor does not wait for a round trip"
    );
    assert_eq!(client.pending().len(), 1, "and the op is queued");
}

/// The case this crate exists for.
#[test]
fn edits_made_offline_queue_and_survive() {
    let mut client = SyncClient::new(Loopback::default()); // never opened
    assert_eq!(client.status(), Status::Offline);

    client.edit(set(1, "class", "flex"));
    client.edit(set(1, "text", "Projects"));
    client.edit(set(2, "class", "p-6"));

    assert_eq!(client.status(), Status::Offline, "still offline");
    assert_eq!(client.pending().len(), 3, "nothing was lost");
    assert_eq!(
        client.document().get(2, "class"),
        Some("p-6"),
        "and the document is fully usable offline"
    );
}

#[test]
fn reconnecting_sends_the_queue_and_reaches_synced() {
    let mut room = Room::new();
    let mut client = SyncClient::new(Loopback::default());

    client.edit(set(1, "class", "flex"));
    client.edit(set(1, "text", "Projects"));
    assert_eq!(client.status(), Status::Offline);

    client.link_mut().reconnect();
    client.connected();
    let actor = room.join();
    exchange(&mut client, &mut room, actor);

    assert!(client.pending().is_empty(), "the queue drained");
    assert_eq!(client.status(), Status::Synced);
    assert_eq!(room.log.len(), 2, "the room has both edits");
    assert_eq!(room.document().get(1, "text"), Some("Projects"));
}

/// Losing the link mid-send must not lose the edit: the transport drops what was
/// in flight, and the client's own queue is what saves it.
#[test]
fn an_edit_in_flight_when_the_link_drops_is_resent() {
    let mut room = Room::new();
    let mut client = SyncClient::new(Loopback::open());

    client.edit(set(1, "class", "flex"));
    assert_eq!(client.pending().len(), 1, "not yet acknowledged");

    client.link_mut().disconnect(); // the in-flight message is gone
    client.disconnected();
    assert_eq!(client.status(), Status::Offline);
    assert_eq!(client.pending().len(), 1, "but the client still holds it");

    client.link_mut().reconnect();
    client.connected();
    let actor = room.join();
    exchange(&mut client, &mut room, actor);

    assert!(client.pending().is_empty());
    assert_eq!(room.log.len(), 1, "the room received it after all");
}

/// The server's actor supersedes the optimistic one, deterministically, because
/// the room never assigns 0.
#[test]
fn the_rooms_actor_replaces_the_optimistic_one() {
    let mut room = Room::new();
    let mut client = SyncClient::new(Loopback::open());
    client.connected();
    let actor = room.join();
    assert_eq!(
        actor, 1,
        "rooms assign from 1, which is why 0 is safe locally"
    );

    client.edit(set(1, "class", "flex"));
    exchange(&mut client, &mut room, actor);

    assert_eq!(room.log[0].actor, 1, "the room stamped it");
    assert_eq!(client.document().get(1, "class"), Some("flex"));
    assert!(client.pending().is_empty(), "and the echo acknowledged it");
}

/// **The conflict case.** Two clients edit the same property while one is
/// offline. The CRDT decides, and sync does not re-invent the decision.
#[test]
fn two_clients_editing_the_same_property_converge() {
    let mut room = Room::new();

    let mut a = SyncClient::new(Loopback::open());
    a.connected();
    let actor_a = room.join();
    exchange(&mut a, &mut room, actor_a);

    let mut b = SyncClient::new(Loopback::open());
    b.connected();
    let actor_b = room.join();
    exchange(&mut b, &mut room, actor_b);

    // B goes offline and edits.
    b.link_mut().disconnect();
    b.disconnected();
    b.edit(set(1, "class", "grid"));

    // A edits the same property, online.
    a.edit(set(1, "class", "flex"));
    exchange(&mut a, &mut room, actor_a);

    // B comes back.
    b.link_mut().reconnect();
    b.connected();
    exchange(&mut b, &mut room, actor_b);

    // And A hears everything the room now has.
    a.link_mut().send(&ClientMessage::Sync).expect("open");
    exchange(&mut a, &mut room, actor_a);

    let settled = room.document();
    let value = settled.get(1, "class").expect("someone set it");
    assert!(
        value == "flex" || value == "grid",
        "one of the two edits wins, not a merge of the strings: {value}"
    );
    assert_eq!(
        a.document().get(1, "class"),
        settled.get(1, "class"),
        "A agrees with the room"
    );
    assert_eq!(
        b.document().get(1, "class"),
        settled.get(1, "class"),
        "and so does B — which is convergence"
    );
    assert!(a.pending().is_empty() && b.pending().is_empty());
}

/// Concurrent edits to *different* nodes both survive — the common case, and the
/// one a naive last-writer-wins over the whole document would lose.
#[test]
fn concurrent_edits_to_different_nodes_both_survive() {
    let mut room = Room::new();
    let (mut a, mut b) = (
        SyncClient::new(Loopback::open()),
        SyncClient::new(Loopback::open()),
    );
    a.connected();
    b.connected();
    let (actor_a, actor_b) = (room.join(), room.join());
    exchange(&mut a, &mut room, actor_a);
    exchange(&mut b, &mut room, actor_b);

    a.edit(set(1, "class", "flex"));
    b.edit(set(2, "class", "grid"));
    exchange(&mut a, &mut room, actor_a);
    exchange(&mut b, &mut room, actor_b);

    // Each hears the other.
    a.link_mut().send(&ClientMessage::Sync).expect("open");
    exchange(&mut a, &mut room, actor_a);
    b.link_mut().send(&ClientMessage::Sync).expect("open");
    exchange(&mut b, &mut room, actor_b);

    for (who, client) in [("a", &a), ("b", &b)] {
        assert_eq!(client.document().get(1, "class"), Some("flex"), "{who}");
        assert_eq!(client.document().get(2, "class"), Some("grid"), "{who}");
    }
}

/// A late joiner gets the whole history, including a node that was removed —
/// tombstones are permanent (D-035) and must survive the snapshot.
#[test]
fn a_late_joiner_receives_the_history() {
    let mut room = Room::new();
    let mut first = SyncClient::new(Loopback::open());
    first.connected();
    let actor_first = room.join();
    exchange(&mut first, &mut room, actor_first);

    first.edit(set(1, "class", "flex"));
    first.edit(move |stamp| Op::InsertNode {
        node: 2,
        parent: 1,
        index: FracIndex::between(None, None),
        stamp,
    });
    first.edit(move |stamp| Op::RemoveNode { node: 2, stamp });
    exchange(&mut first, &mut room, actor_first);

    let mut late = SyncClient::new(Loopback::open());
    late.connected();
    let actor_late = room.join();
    exchange(&mut late, &mut room, actor_late);

    assert_eq!(late.document().get(1, "class"), Some("flex"));
    assert!(
        late.document().is_removed(2),
        "a tombstone is permanent and must arrive in the snapshot"
    );
    assert_eq!(late.status(), Status::Synced);
}

/// A rejected batch is a state a person sees, not a crash — and the document
/// stays usable.
#[test]
fn a_rejection_becomes_a_conflict_state_and_keeps_the_document() {
    let mut client = SyncClient::new(Loopback::open());
    client.edit(set(1, "class", "flex"));

    client.link_mut().deliver(ServerMessage::Error {
        reason: "unknown node".to_string(),
    });
    client.receive();

    assert_eq!(client.status(), Status::Conflict);
    assert_eq!(client.last_error(), Some("unknown node"));
    assert_eq!(
        client.document().get(1, "class"),
        Some("flex"),
        "the local document is still the user's work"
    );
}

/// Re-sending a queued op the room already has must be harmless. It is what
/// reconnect does when an acknowledgement was lost, and the CRDT is what makes
/// it safe.
#[test]
fn replaying_the_queue_twice_changes_nothing() {
    let mut room = Room::new();
    let mut client = SyncClient::new(Loopback::open());
    client.connected();
    let actor = room.join();

    client.edit(set(1, "class", "flex"));
    // The room receives the batch but its acknowledgement never arrives.
    let sent = client.link_mut().take_outbound();
    room.serve(actor, sent);

    // So the client reconnects and sends the same op again.
    client.connected();
    exchange(&mut client, &mut room, actor);

    assert_eq!(room.log.len(), 2, "the room logged it twice");
    assert_eq!(
        room.document().get(1, "class"),
        Some("flex"),
        "and the document is identical, because applying an op twice is the same document"
    );
    assert!(client.pending().is_empty());
}
