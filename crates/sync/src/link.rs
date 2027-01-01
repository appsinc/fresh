//! The queue and the connection, without a document.
//!
//! [`crate::SyncClient`] owns a `Document` because a headless client has nothing
//! else to own one. An **editor** already has a document — with selection,
//! history and command validation attached — and two documents in one app is a
//! divergence waiting to be discovered by a user.
//!
//! So `Link` is the same machinery with the document taken out: it owns the
//! outbound queue, the connection and the status, and hands the caller the ops
//! that arrived rather than applying them itself. What to do with an op is the
//! caller's business; getting it there and back is this crate's.
//!
//! Everything about the offline story is unchanged, because it is the same
//! queue: an edit is recorded locally first, queued, and sent when there is a
//! link.

use alloc::string::String;
use alloc::vec::Vec;

use crdt::Op;
use docwire::{ClientMessage, Cursor, ServerMessage, WireOp};

use crate::client::{LOCAL_ACTOR, Status};
use crate::presence::Presence;
use crate::transport::{SendError, Transport};

/// A connection to a document's room, and the work not yet acknowledged.
#[derive(Debug)]
pub struct Link<T: Transport> {
    transport: T,
    pending: Vec<WireOp>,
    /// How many of `pending` are already on the wire.
    ///
    /// **Without this, `flush` re-sends the whole queue every time it is
    /// called**, and the editor calls it on every frame — an op waiting on a
    /// round trip would go out thirty times a second and the room's log would
    /// grow by thirty copies of it. The CRDT would still converge, which is
    /// exactly why this was worth finding before it shipped: it is invisible in
    /// the document and obvious in the log.
    ///
    /// Reset to zero on a reconnect: whatever was in flight when the socket
    /// died never arrived, so all of it is unsent again.
    sent: usize,
    status: Status,
    last_error: Option<String>,
    /// The host clock, as last reported by [`Link::tick`].
    clock: f64,
    /// Who else is in the file.
    ///
    /// Beside the queue rather than in it, because presence goes the other
    /// way through this type: ops are collected here and sent, peers arrive
    /// here and are read. Nothing about a peer is ever retried.
    peers: Presence,
    /// Whether presence changed since the caller last asked. Ops return from
    /// [`Link::receive`] and repaint that way; peers do not, and a cursor
    /// that only moved when something else caused a frame looked frozen.
    presence_dirty: bool,
}

impl<T: Transport> Link<T> {
    #[must_use]
    pub fn new(transport: T) -> Self {
        let status = if transport.is_open() {
            Status::Syncing
        } else {
            Status::Offline
        };
        Self {
            transport,
            pending: Vec::new(),
            sent: 0,
            status,
            last_error: None,
            clock: 0.0,
            peers: Presence::new(),
            presence_dirty: false,
        }
    }

    #[must_use]
    pub const fn status(&self) -> Status {
        self.status
    }

    /// Ops applied locally that the room has not acknowledged.
    #[must_use]
    pub fn pending(&self) -> &[WireOp] {
        &self.pending
    }

    #[must_use]
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    #[must_use]
    pub const fn transport(&self) -> &T {
        &self.transport
    }

    pub const fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// Queue ops the caller has already applied to its own document.
    ///
    /// Takes `crdt::Op` rather than `WireOp` because that is what an editor
    /// produces, and converting here keeps the encoding in one place.
    pub fn record<'a>(&mut self, ops: impl IntoIterator<Item = &'a Op>) {
        self.pending.extend(ops.into_iter().map(WireOp::of));
        self.flush();
    }

    /// Send whatever is queued and not already in flight.
    ///
    /// Safe to call on every frame: offline it does nothing and the queue
    /// stands, and online it sends only what has not gone out yet.
    pub fn flush(&mut self) {
        if self.pending.is_empty() {
            if self.status != Status::Conflict {
                self.status = if self.transport.is_open() {
                    Status::Synced
                } else {
                    Status::Offline
                };
            }
            return;
        }
        if !self.transport.is_open() {
            self.status = Status::Offline;
            return;
        }
        if self.sent >= self.pending.len() {
            // Everything queued is already on the wire, waiting for its echo.
            self.status = Status::Syncing;
            return;
        }
        let message = ClientMessage::Ops {
            ops: self.pending[self.sent..].to_vec(),
        };
        match self.transport.send(&message) {
            Ok(()) => {
                self.sent = self.pending.len();
                self.status = Status::Syncing;
            }
            Err(SendError::Closed) => self.status = Status::Offline,
            Err(SendError::Failed(reason)) => {
                self.last_error = Some(reason);
                self.status = Status::Offline;
            }
        }
    }

    /// Ask for the room's state and re-send the queue, in that order.
    ///
    /// Re-sending an op the room already has is harmless: applying the same op
    /// twice is the same document, which is what the CRDT is for.
    pub fn connected(&mut self) {
        self.status = Status::Syncing;
        // A new socket has none of the old one's traffic on it.
        self.sent = 0;
        let _ = self.transport.send(&ClientMessage::Sync);
        self.flush();
    }

    /// The link is down. The queue stands, and all of it counts as unsent:
    /// whatever was in flight when the socket died did not arrive.
    ///
    /// **The peers do not stand.** Every one of them was known through a
    /// connection that no longer exists; leaving their cursors on screen would
    /// draw a room that is not there, and the reconnect is told who is here.
    pub fn disconnected(&mut self) {
        self.status = Status::Offline;
        self.sent = 0;
        self.peers.clear();
    }

    /// Say where this editor's pointer is.
    ///
    /// **Never queued.** Offline this does nothing and returns `false`: a
    /// cursor position held until the network returns would be announced as
    /// current when it is minutes stale, and the peer it describes may have
    /// closed the tab. That is the whole difference between this and
    /// [`Link::record`], and it is why presence has its own path rather than
    /// riding the op queue.
    pub fn announce(&mut self, name: &str, cursor: Option<Cursor>, following: Option<u32>) -> bool {
        if !self.transport.is_open() {
            return false;
        }
        let message = ClientMessage::Presence {
            name: name.to_owned(),
            cursor,
            following,
        };
        // A failure here is not an error state either. The next announcement
        // is 50ms away and carries strictly fresher information, so recording
        // a fault for a dropped cursor would put the status strip into
        // `conflict` over something nobody needs to know about.
        self.transport.send(&message).is_ok()
    }

    /// Who else is in the file.
    #[must_use]
    pub const fn peers(&self) -> &Presence {
        &self.peers
    }

    /// Tell the link what time it is, so arriving peers are stamped and stale
    /// ones can be dropped.
    ///
    /// Separate from [`Link::receive`] because the clock is the host's and
    /// this crate has none: it compiles to a browser, where there is no
    /// `std::time::Instant`, and to a Worker, where time barely moves.
    /// Returns how many peers expired.
    pub fn tick(&mut self, now: f64) -> usize {
        self.clock = now;
        let expired = self.peers.expire(now);
        if expired > 0 {
            self.presence_dirty = true;
        }
        expired
    }

    /// Whether a peer arrived, moved, left or expired since the last ask.
    /// Taking it clears it: this is the caller's repaint edge.
    pub const fn take_presence_dirty(&mut self) -> bool {
        let dirty = self.presence_dirty;
        self.presence_dirty = false;
        dirty
    }

    /// Take whatever arrived, and return the ops for the caller to apply.
    ///
    /// **The actor on the wire is the room's and is authoritative.** A local op
    /// was applied optimistically as [`LOCAL_ACTOR`], which the room never
    /// assigns, so the echo supersedes it deterministically (D-062).
    pub fn receive(&mut self) -> Vec<Op> {
        let mut ops = Vec::new();
        for message in self.transport.poll() {
            match message {
                ServerMessage::Snapshot { ops: wire } | ServerMessage::Ops { ops: wire } => {
                    for one in wire {
                        if let Ok(op) = one.clone().into_op(one.actor) {
                            ops.push(op);
                            self.acknowledge(&one);
                        }
                    }
                }
                ServerMessage::Error { reason } => {
                    self.last_error = Some(reason);
                    self.status = Status::Conflict;
                }
                ServerMessage::Presence { peer } => {
                    self.peers.saw(peer, self.clock);
                    self.presence_dirty = true;
                }
                ServerMessage::PresenceLeft { actor } => {
                    self.peers.left(actor);
                    self.presence_dirty = true;
                }
                // MCP replies belong to whoever asked; a document link ignores
                // them rather than treating them as a protocol error.
                ServerMessage::Mcp { .. } => {}
            }
        }
        if self.pending.is_empty() && self.transport.is_open() && self.status != Status::Conflict {
            self.status = Status::Synced;
        }
        ops
    }

    /// Drop a pending op the room has echoed.
    ///
    /// Matched on content and ignoring the actor, because the actor is exactly
    /// what the room changed. Two clients can only collide here by producing a
    /// byte-identical op at the same Lamport, and in that case both wanted the
    /// same result.
    fn acknowledge(&mut self, echoed: &WireOp) {
        if let Some(i) = self.pending.iter().position(|p| same_edit(p, echoed)) {
            self.pending.remove(i);
            // The watermark counts a prefix, so removing from inside it has to
            // shrink it, or the op after the acknowledged one is treated as
            // already sent and never goes out.
            if i < self.sent {
                self.sent -= 1;
            }
        }
    }
}

/// Whether two wire ops are the same edit, ignoring who the room said made it.
fn same_edit(a: &WireOp, b: &WireOp) -> bool {
    a.kind == b.kind
        && a.node == b.node
        && a.lamport == b.lamport
        && a.key == b.key
        && a.value == b.value
        && a.parent == b.parent
        && a.index == b.index
}

/// Re-exported so a caller stamping its own ops cannot pick a different actor.
pub const OPTIMISTIC_ACTOR: u32 = LOCAL_ACTOR;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::{Reply, Room};
    use crate::transport::Loopback;
    use alloc::string::ToString;
    use alloc::vec;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn an_op(lamport: u64, value: &str) -> Op {
        Op::SetProperty {
            node: 1,
            key: "prop:name".to_string(),
            value: value.to_string(),
            stamp: crdt::Stamp::new(lamport, OPTIMISTIC_ACTOR),
        }
    }

    /// Carry everything the link has sent to the room, and everything the room
    /// answered back. The room is `Room`, so this cannot drift from what the
    /// dev server and the socket test do.
    fn exchange(link: &mut Link<Loopback>, room: &mut Room, actor: u32) {
        for message in link.transport_mut().take_outbound() {
            for reply in room.serve(actor, message) {
                // Direct and broadcast both reach this one client; `Others`
                // reaches nobody, because the only other party here is the
                // sender. Which is which is tested in `room.rs`, where a
                // second connection makes it observable.
                let (Reply::Direct(m) | Reply::Broadcast(m)) = reply else {
                    continue;
                };
                link.transport_mut().deliver(m);
            }
        }
    }

    #[test]
    fn a_new_link_knows_whether_it_has_a_connection() {
        assert_eq!(Link::new(Loopback::open()).status(), Status::Syncing);
        assert_eq!(Link::new(Loopback::default()).status(), Status::Offline);
    }

    #[test]
    fn a_recorded_op_is_queued_until_the_room_echoes_it() {
        let mut room = Room::new();
        let actor = room.join();
        let mut link = Link::new(Loopback::open());

        link.record(&[an_op(1, "x")]);
        assert_eq!(link.pending().len(), 1, "queued");
        assert_eq!(link.status(), Status::Syncing, "and in flight");

        exchange(&mut link, &mut room, actor);
        let landed = link.receive();

        assert_eq!(landed.len(), 1, "the echo came back as an op to apply");
        assert!(link.pending().is_empty(), "and the queue drained");
        assert_eq!(link.status(), Status::Synced);
    }

    #[test]
    fn the_echo_carries_the_rooms_actor_not_the_optimistic_one() {
        let mut room = Room::new();
        let actor = room.join();
        let mut link = Link::new(Loopback::open());

        link.record(&[an_op(1, "x")]);
        exchange(&mut link, &mut room, actor);

        let landed = link.receive();
        assert_eq!(landed[0].stamp().actor, actor);
        assert_ne!(landed[0].stamp().actor, OPTIMISTIC_ACTOR);
    }

    #[test]
    fn an_offline_edit_is_held_and_flushed_on_reconnect() {
        let mut room = Room::new();
        let mut link = Link::new(Loopback::default());

        link.record(&[an_op(1, "held")]);
        assert_eq!(link.status(), Status::Offline);
        assert_eq!(link.pending().len(), 1, "nothing was dropped");

        link.transport_mut().reconnect();
        link.connected();
        let actor = room.join();
        exchange(&mut link, &mut room, actor);
        link.receive();

        assert!(link.pending().is_empty());
        assert_eq!(room.log().len(), 1, "the room has the offline edit");
    }

    #[test]
    fn a_socket_that_drops_mid_send_leaves_the_queue_intact() {
        let mut link = Link::new(Loopback::open());
        link.record(&[an_op(1, "x")]);

        // `Loopback::disconnect` clears what was in flight, as a closing socket
        // does. The client's own queue is what saves the edit.
        link.transport_mut().disconnect();
        link.disconnected();
        link.flush();

        assert_eq!(link.status(), Status::Offline);
        assert_eq!(link.pending().len(), 1, "still ours to re-send");
    }

    #[test]
    fn connecting_asks_for_the_log_before_sending_the_queue() {
        let mut link = Link::new(Loopback::default());
        link.record(&[an_op(1, "x")]);
        link.transport_mut().reconnect();
        link.connected();

        let sent = link.transport_mut().take_outbound();
        assert!(
            matches!(
                sent.as_slice(),
                [ClientMessage::Sync, ClientMessage::Ops { .. }]
            ),
            "sync first, then the queue: {sent:?}"
        );
    }

    #[test]
    fn a_refusal_from_the_room_is_a_conflict_with_a_reason() {
        let mut link = Link::new(Loopback::open());
        link.transport_mut().deliver(ServerMessage::Error {
            reason: "refused".to_string(),
        });
        link.receive();

        assert_eq!(link.status(), Status::Conflict);
        assert_eq!(link.last_error(), Some("refused"));
    }

    #[test]
    fn a_conflict_is_not_cleared_by_a_quiet_flush() {
        let mut link = Link::new(Loopback::open());
        link.transport_mut().deliver(ServerMessage::Error {
            reason: "refused".to_string(),
        });
        link.receive();
        link.flush();
        assert_eq!(
            link.status(),
            Status::Conflict,
            "an unexplained return to synced is worse than a stuck badge"
        );
    }

    #[test]
    fn an_mcp_reply_on_a_document_link_is_ignored_rather_than_an_error() {
        let mut link = Link::new(Loopback::open());
        link.transport_mut().deliver(ServerMessage::Mcp {
            response: "{}".to_string(),
        });
        assert!(link.receive().is_empty());
        assert_ne!(
            link.status(),
            Status::Conflict,
            "not our message, not a fault"
        );
    }

    #[test]
    fn a_snapshot_arrives_as_ops_to_apply() {
        let mut room = Room::new();
        let actor = room.join();
        room.serve(
            actor,
            ClientMessage::Ops {
                ops: vec![WireOp::of(&an_op(1, "already here"))],
            },
        );

        let mut link = Link::new(Loopback::open());
        link.connected();
        exchange(&mut link, &mut room, actor);

        let landed = link.receive();
        assert_eq!(landed.len(), 1, "the log came back as ops");
        assert_eq!(landed[0].stamp().actor, actor);
    }

    #[test]
    fn two_ops_in_one_batch_are_both_acknowledged() {
        let mut room = Room::new();
        let actor = room.join();
        let mut link = Link::new(Loopback::open());

        link.record(&[an_op(1, "one"), an_op(2, "two")]);
        assert_eq!(link.pending().len(), 2);

        exchange(&mut link, &mut room, actor);
        assert_eq!(link.receive().len(), 2);
        assert!(link.pending().is_empty(), "both, not just the first");
    }
}

#[cfg(test)]
mod flush_tests {
    use super::*;
    use crate::room::{Reply, Room};
    use crate::transport::Loopback;
    use alloc::string::ToString;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn an_op(lamport: u64) -> Op {
        Op::SetProperty {
            node: 1,
            key: "prop:name".to_string(),
            value: "x".to_string(),
            stamp: crdt::Stamp::new(lamport, OPTIMISTIC_ACTOR),
        }
    }

    /// The editor flushes on every frame. An op waiting on a round trip must go
    /// out **once**, not thirty times a second.
    #[test]
    fn flushing_repeatedly_sends_an_op_once() {
        let mut link = Link::new(Loopback::open());
        link.record(&[an_op(1)]);
        for _ in 0..30 {
            link.flush();
        }

        let sent = link.transport_mut().take_outbound();
        assert_eq!(sent.len(), 1, "one frame's worth, not thirty: {sent:?}");
        assert_eq!(link.status(), Status::Syncing, "still waiting on the echo");
    }

    /// Reconnecting must re-send, because nothing in flight survived the drop.
    #[test]
    fn a_reconnect_resends_what_was_in_flight() {
        let mut link = Link::new(Loopback::open());
        link.record(&[an_op(1)]);
        link.transport_mut().take_outbound();

        link.transport_mut().disconnect();
        link.disconnected();
        link.transport_mut().reconnect();
        link.connected();

        let sent = link.transport_mut().take_outbound();
        assert!(
            sent.iter()
                .any(|m| matches!(m, ClientMessage::Ops { ops } if ops.len() == 1)),
            "the lost op went out again: {sent:?}"
        );
    }

    /// An op recorded while an earlier one is still in flight goes out on its
    /// own, rather than waiting for the first to be acknowledged.
    #[test]
    fn a_second_op_goes_out_while_the_first_is_in_flight() {
        let mut link = Link::new(Loopback::open());
        link.record(&[an_op(1)]);
        link.record(&[an_op(2)]);

        let sent = link.transport_mut().take_outbound();
        let batches: Vec<usize> = sent
            .iter()
            .filter_map(|m| match m {
                ClientMessage::Ops { ops } => Some(ops.len()),
                _ => None,
            })
            .collect();
        assert_eq!(batches, [1, 1], "one each, neither re-sent: {sent:?}");
    }

    /// Acknowledging the first of two in-flight ops must not strand the second.
    #[test]
    fn acknowledging_inside_the_queue_keeps_the_watermark_honest() {
        let mut room = Room::new();
        let actor = room.join();
        let mut link = Link::new(Loopback::open());
        link.record(&[an_op(1), an_op(2)]);

        // The room echoes only the first op.
        for message in link.transport_mut().take_outbound() {
            if let ClientMessage::Ops { ops } = message {
                let first = ops[..1].to_vec();
                for reply in room.serve(actor, ClientMessage::Ops { ops: first }) {
                    let (Reply::Direct(m) | Reply::Broadcast(m)) = reply else {
                        continue;
                    };
                    link.transport_mut().deliver(m);
                }
            }
        }
        link.receive();
        assert_eq!(link.pending().len(), 1, "the second is still ours");

        // A third edit must not be blocked behind a stale watermark.
        link.record(&[an_op(3)]);
        let sent = link.transport_mut().take_outbound();
        assert!(
            !sent.is_empty(),
            "the queue kept moving after a partial acknowledgement"
        );
    }
}

#[cfg(test)]
mod presence_tests {
    use super::*;
    use crate::presence::TIMEOUT;
    use crate::room::{Reply, Room};
    use crate::transport::Loopback;
    use alloc::string::ToString;
    use docwire::Peer;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn seen(actor: u32, name: &str) -> ServerMessage {
        ServerMessage::Presence {
            peer: Peer {
                actor,
                name: name.to_string(),
                cursor: Some(Cursor::new(1, 2)),
                following: None,
            },
        }
    }

    #[test]
    fn announcing_puts_a_presence_message_on_the_wire() {
        let mut link = Link::new(Loopback::open());
        assert!(link.announce("Mira", Some(Cursor::new(3, 4)), None));

        let sent = link.transport_mut().take_outbound();
        assert_eq!(
            sent,
            [ClientMessage::Presence {
                name: "Mira".to_string(),
                cursor: Some(Cursor::new(3, 4)),
                following: None,
            }]
        );
    }

    /// **The difference between presence and an op.** A cursor held until the
    /// network returns would be announced as current when it is minutes stale.
    #[test]
    fn an_offline_announcement_is_dropped_not_queued() {
        let mut link = Link::new(Loopback::default());
        assert!(!link.announce("Mira", Some(Cursor::new(3, 4)), None));

        assert!(link.pending().is_empty(), "nothing queued");
        assert_eq!(link.status(), Status::Offline);
        assert_eq!(link.last_error(), None, "and it is not a fault");
    }

    /// A dropped cursor must not put the status strip into `conflict` over
    /// something nobody needs to know about.
    #[test]
    fn a_failed_announcement_is_not_a_conflict() {
        let mut link = Link::new(Loopback::open());
        link.transport_mut().disconnect();
        link.announce("Mira", Some(Cursor::new(1, 1)), None);
        assert_ne!(link.status(), Status::Conflict);
    }

    #[test]
    fn a_peer_arrives_through_receive() {
        let mut link = Link::new(Loopback::open());
        link.tick(0.0);
        link.transport_mut().deliver(seen(2, "Theo"));

        assert!(link.receive().is_empty(), "a peer is not an op");
        assert_eq!(link.peers().len(), 1);
        assert_eq!(link.peers().get(2).map(|p| p.name.as_str()), Some("Theo"));
    }

    #[test]
    fn a_leaving_peer_is_removed() {
        let mut link = Link::new(Loopback::open());
        link.transport_mut().deliver(seen(2, "Theo"));
        link.receive();

        link.transport_mut()
            .deliver(ServerMessage::PresenceLeft { actor: 2 });
        link.receive();
        assert!(link.peers().is_empty());
    }

    #[test]
    fn a_silent_peer_expires_on_a_tick() {
        let mut link = Link::new(Loopback::open());
        link.tick(0.0);
        link.transport_mut().deliver(seen(2, "Theo"));
        link.receive();

        assert_eq!(link.tick(TIMEOUT - 0.1), 0);
        assert_eq!(link.peers().len(), 1);
        assert_eq!(link.tick(TIMEOUT + 0.1), 1, "gone");
        assert!(link.peers().is_empty());
    }

    /// Every peer was known through a connection that no longer exists.
    #[test]
    fn dropping_the_link_clears_the_room() {
        let mut link = Link::new(Loopback::open());
        link.transport_mut().deliver(seen(2, "Theo"));
        link.receive();
        assert_eq!(link.peers().len(), 1);

        link.transport_mut().disconnect();
        link.disconnected();
        assert!(
            link.peers().is_empty(),
            "leaving them would draw a room that is not there"
        );
    }

    /// Presence travelling with ops must not disturb the queue, and an op
    /// arriving with presence must still be acknowledged.
    #[test]
    fn presence_does_not_interfere_with_the_op_queue() {
        let mut room = Room::new();
        let actor = room.join();
        let mut link = Link::new(Loopback::open());

        link.record(&[Op::SetProperty {
            node: 1,
            key: "prop:name".to_string(),
            value: "x".to_string(),
            stamp: crdt::Stamp::new(1, OPTIMISTIC_ACTOR),
        }]);
        link.announce("Mira", Some(Cursor::new(1, 1)), None);

        for message in link.transport_mut().take_outbound() {
            for reply in room.serve(actor, message) {
                let (Reply::Direct(m) | Reply::Broadcast(m)) = reply else {
                    continue;
                };
                link.transport_mut().deliver(m);
            }
        }
        // A peer moving at the same time.
        link.transport_mut().deliver(seen(9, "Theo"));

        assert_eq!(link.receive().len(), 1, "the op came back");
        assert!(link.pending().is_empty(), "and was acknowledged");
        assert_eq!(link.status(), Status::Synced);
        assert_eq!(link.peers().len(), 1, "and the peer landed too");
        assert_eq!(room.log().len(), 1, "one op in the room, not two");
    }
}
