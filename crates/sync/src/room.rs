//! The room contract, with the I/O taken out.
//!
//! # Why this lives in the client crate
//!
//! Three things need to agree about what a room does: the development server
//! (`examples/room.rs`), the socket integration test (`tests/socket.rs`), and
//! the editor's own tests in `apps/web`. Each was holding its own copy — three
//! transcriptions of one contract, free to drift from each other and from
//! `apps/api`'s `DocRoom` without anything failing.
//!
//! So the contract is here once, as a pure state machine: messages in, messages
//! out, no socket, no runtime, no `tokio`. The dev server wraps it in tokio and
//! the test wraps it in tokio; both get the same behaviour because it is the
//! same code.
//!
//! # What this is not
//!
//! **It is not the Durable Object**, and it must never be mistaken for proof
//! that the deployed path works. The deployed path to a room is
//! `GET /files/:id/document`, which authenticates through `apps/auth` and reads
//! a file row from Postgres — a stack that has never run against real
//! infrastructure (`0028-auth-deployment`) and which `apps/api` owns rather
//! than path C.
//!
//! What it is, is the contract `DocRoom` implements, stated in one place:
//!
//! - actors assigned from **1**, from the connection, never from a message
//! - the **op log is the state**; the room never materialises a document
//! - `Sync` is answered with the whole log, to the asker alone
//! - accepted ops are **broadcast to everyone including the sender**, because
//!   the sender's echo is what acknowledges them
//! - a batch is accepted whole or rejected whole
//!
//! It holds no merge logic, exactly as `DocRoom` holds none: the merge is
//! `crates/crdt`'s, which is what keeps that crate's convergence suite
//! meaningful about what actually runs (D-035).

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crdt::Document;
use docwire::{ClientMessage, Peer, ServerMessage, WireOp};

/// Who a reply goes to.
///
/// The distinction is load-bearing. `Sync` answers one connection; accepted ops
/// go to **all** of them. A room that replied privately to an `Ops` would leave
/// every other editor unaware of the edit, and nothing about the message itself
/// says which it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// To the connection that asked, and nobody else.
    Direct(ServerMessage),
    /// To every connection, the sender included.
    Broadcast(ServerMessage),
    /// To every connection **except** the sender.
    ///
    /// Presence only. An editor draws every cursor it is told about, so its
    /// own coming back would be a second cursor chasing the real one — and
    /// unlike an op, there is nothing here to acknowledge, so the echo buys
    /// nothing to pay for that with.
    Others(ServerMessage),
}

impl Reply {
    /// The message, whoever it is for.
    #[must_use]
    pub const fn message(&self) -> &ServerMessage {
        match self {
            Self::Direct(m) | Self::Broadcast(m) | Self::Others(m) => m,
        }
    }
}

/// A document room: the op log, and the next actor to hand out.
#[derive(Debug, Clone)]
pub struct Room {
    log: Vec<WireOp>,
    next_actor: u32,
    /// Who is here, and what they last said about themselves.
    ///
    /// **Deliberately not in `log`.** Presence is ephemeral: it is not
    /// persisted, not replayed, and a room restarted from its log comes back
    /// with an empty one of these, which is correct — the connections are gone
    /// too. A test asserts the log is untouched by any amount of pointer
    /// movement, because the day that stops being true is the day a design
    /// file's history fills with mouse positions.
    present: BTreeMap<u32, Peer>,
}

impl Default for Room {
    fn default() -> Self {
        Self::new()
    }
}

impl Room {
    #[must_use]
    pub fn new() -> Self {
        Self {
            present: BTreeMap::new(),
            log: Vec::new(),
            // Actors start at **1**. A client edits optimistically as actor 0
            // and relies on never being assigned it, so that the room's echo
            // deterministically supersedes the optimistic op (D-062). A room
            // that handed out 0 would break that tie-break silently.
            next_actor: 1,
        }
    }

    /// An actor id for a new connection.
    pub const fn join(&mut self) -> u32 {
        let actor = self.next_actor;
        self.next_actor = self.next_actor.saturating_add(1);
        actor
    }

    /// The log, oldest first.
    #[must_use]
    pub fn log(&self) -> &[WireOp] {
        &self.log
    }

    /// Handle one message from a connection.
    ///
    /// `actor` is the id this room assigned that connection. It is applied to
    /// every op in the batch, overwriting whatever the client put there: a
    /// client that could name its own actor could forge another editor's writes
    /// and win a last-writer-wins tie-break on purpose.
    pub fn serve(&mut self, actor: u32, message: ClientMessage) -> Vec<Reply> {
        match message {
            ClientMessage::Sync => {
                // The document, then who is already in it. A newcomer that
                // learned about peers only when they next moved would open to
                // an empty room that filled in as people happened to twitch.
                let mut replies = vec![Reply::Direct(ServerMessage::Snapshot {
                    ops: self.log.clone(),
                })];
                replies.extend(self.present.iter().filter(|(a, _)| **a != actor).map(
                    |(_, peer)| Reply::Direct(ServerMessage::Presence { peer: peer.clone() }),
                ));
                replies
            }
            ClientMessage::Ops { ops } => self.accept(actor, ops),
            ClientMessage::Mcp { .. } => vec![Reply::Direct(ServerMessage::Error {
                reason: "this room serves documents, not MCP".into(),
            })],
            ClientMessage::Presence {
                name,
                cursor,
                following,
            } => self.announce(actor, name, cursor, following),
        }
    }

    /// Record a peer's presence and tell everyone else.
    ///
    /// The actor is the connection's, exactly as it is for an op: an editor
    /// that could name its own actor could put another editor's name and
    /// colour on its cursor.
    fn announce(
        &mut self,
        actor: u32,
        name: String,
        cursor: Option<docwire::Cursor>,
        following: Option<u32>,
    ) -> Vec<Reply> {
        let peer = Peer {
            actor,
            name,
            cursor,
            following,
        };
        self.present.insert(actor, peer.clone());
        // **Nothing touches `self.log` here.** That is the whole point.
        vec![Reply::Others(ServerMessage::Presence { peer })]
    }

    /// A connection closed: forget them and say so.
    ///
    /// Called by the transport, because only the transport knows a socket
    /// closed. A room that was never told simply expires the peer on the
    /// clients instead, which is why the expiry exists.
    pub fn leave(&mut self, actor: u32) -> Vec<Reply> {
        if self.present.remove(&actor).is_none() {
            // Never announced, so nobody is drawing them.
            return Vec::new();
        }
        vec![Reply::Others(ServerMessage::PresenceLeft { actor })]
    }

    /// Who the room currently believes is here.
    pub fn present(&self) -> impl Iterator<Item = &Peer> {
        self.present.values()
    }

    /// Validate a batch, extend the log, and echo it to everyone.
    ///
    /// Whole or nothing: a partially applied batch is a document state no client
    /// asked for and none can reproduce.
    fn accept(&mut self, actor: u32, ops: Vec<WireOp>) -> Vec<Reply> {
        let mut accepted = Vec::with_capacity(ops.len());
        for mut op in ops {
            op.actor = actor;
            // Decoding is the validation: an op that cannot become a `crdt::Op`
            // is one the room would store and no client could ever apply.
            if let Err(e) = op.clone().into_op(actor) {
                return vec![Reply::Direct(ServerMessage::Error {
                    reason: e.to_string(),
                })];
            }
            accepted.push(op);
        }

        if accepted.is_empty() {
            return Vec::new();
        }

        self.log.extend(accepted.iter().cloned());
        vec![Reply::Broadcast(ServerMessage::Ops { ops: accepted })]
    }

    /// The document the log describes.
    ///
    /// The protocol never ships this — it ships ops — but a test asserting that
    /// two clients agree needs something to compare, and "the same op log" is a
    /// weaker claim than "the same document".
    #[must_use]
    pub fn document(&self) -> Document {
        let mut doc = Document::new();
        for wire in &self.log {
            if let Ok(op) = wire.clone().into_op(wire.actor) {
                doc.apply(&op);
            }
        }
        doc
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn an_op(actor: u32, lamport: u64) -> WireOp {
        WireOp::of(&crdt::Op::SetProperty {
            node: 1,
            key: "prop:name".to_string(),
            value: "x".to_string(),
            stamp: crdt::Stamp::new(lamport, actor),
        })
    }

    #[test]
    fn actors_start_at_one_so_the_optimistic_actor_is_never_assigned() {
        let mut room = Room::new();
        assert_eq!(room.join(), 1);
        assert_eq!(room.join(), 2);
        assert_ne!(crate::OPTIMISTIC_ACTOR, 1);
    }

    #[test]
    fn sync_answers_the_asker_with_the_whole_log() {
        let mut room = Room::new();
        let actor = room.join();
        room.serve(
            actor,
            ClientMessage::Ops {
                ops: vec![an_op(0, 1)],
            },
        );

        let replies = room.serve(actor, ClientMessage::Sync);
        assert!(
            matches!(replies.as_slice(), [Reply::Direct(_)]),
            "the asker alone"
        );
        assert_eq!(
            replies[0].message(),
            &ServerMessage::Snapshot {
                ops: room.log().to_vec()
            }
        );
    }

    #[test]
    fn an_accepted_batch_is_broadcast_not_replied_to() {
        let mut room = Room::new();
        let actor = room.join();
        let replies = room.serve(
            actor,
            ClientMessage::Ops {
                ops: vec![an_op(0, 1)],
            },
        );
        assert!(
            matches!(replies.as_slice(), [Reply::Broadcast(_)]),
            "everyone, including the sender"
        );
    }

    #[test]
    fn the_actor_comes_from_the_connection_not_the_message() {
        let mut room = Room::new();
        let actor = room.join();
        // A client claiming to be actor 99.
        room.serve(
            actor,
            ClientMessage::Ops {
                ops: vec![an_op(99, 1)],
            },
        );
        assert_eq!(room.log()[0].actor, actor, "the room overwrote the claim");
    }

    #[test]
    fn mcp_is_refused_with_a_reason_rather_than_ignored() {
        let mut room = Room::new();
        let actor = room.join();
        let replies = room.serve(
            actor,
            ClientMessage::Mcp {
                request: "{}".to_string(),
            },
        );
        assert!(matches!(replies[0].message(), ServerMessage::Error { .. }));
    }

    #[test]
    fn an_empty_batch_says_nothing_to_anyone() {
        let mut room = Room::new();
        let actor = room.join();
        assert!(
            room.serve(actor, ClientMessage::Ops { ops: Vec::new() })
                .is_empty(),
            "no reply, and no empty broadcast for every peer to decode"
        );
    }

    #[test]
    fn the_log_replays_to_a_document() {
        let mut room = Room::new();
        let actor = room.join();
        room.serve(
            actor,
            ClientMessage::Ops {
                ops: vec![an_op(0, 1)],
            },
        );
        assert_eq!(room.document().get(1, "prop:name"), Some("x"));
    }
}

#[cfg(test)]
mod presence_tests {
    use super::*;
    use alloc::string::ToString;
    use docwire::Cursor;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn moving(name: &str, x: i32, y: i32) -> ClientMessage {
        ClientMessage::Presence {
            name: name.to_string(),
            cursor: Some(Cursor::new(x, y)),
            following: None,
        }
    }

    fn an_op(lamport: u64) -> WireOp {
        WireOp::of(&crdt::Op::SetProperty {
            node: 1,
            key: "prop:name".to_string(),
            value: "x".to_string(),
            stamp: crdt::Stamp::new(lamport, 0),
        })
    }

    /// **The invariant.** A design file's history must never fill up with
    /// mouse positions.
    #[test]
    fn no_amount_of_pointer_movement_touches_the_op_log() {
        let mut room = Room::new();
        let a = room.join();
        let b = room.join();

        for i in 0..500 {
            room.serve(a, moving("Mira", i, i));
            room.serve(b, moving("Theo", -i, i));
        }

        assert!(room.log().is_empty(), "not one op");
        assert_eq!(room.document(), Document::new(), "and not one change");
    }

    /// The same, but with real edits interleaved: the log must contain exactly
    /// the edits and nothing else.
    #[test]
    fn a_log_with_presence_in_the_middle_is_the_log_without_it() {
        let mut quiet = Room::new();
        let mut busy = Room::new();
        let (qa, ba) = (quiet.join(), busy.join());

        for i in 0..3 {
            quiet.serve(
                qa,
                ClientMessage::Ops {
                    ops: vec![an_op(i)],
                },
            );

            busy.serve(ba, moving("Mira", i as i32, 0));
            busy.serve(
                ba,
                ClientMessage::Ops {
                    ops: vec![an_op(i)],
                },
            );
            busy.serve(ba, moving("Mira", 0, i as i32));
        }

        assert_eq!(busy.log(), quiet.log(), "byte for byte");
    }

    /// An editor draws every cursor it is told about, so its own coming back
    /// would be a second cursor chasing the real one.
    #[test]
    fn a_cursor_is_not_echoed_to_the_editor_it_came_from() {
        let mut room = Room::new();
        let a = room.join();
        let replies = room.serve(a, moving("Mira", 5, 5));
        assert!(
            matches!(replies.as_slice(), [Reply::Others(_)]),
            "everyone except the sender: {replies:?}"
        );
    }

    #[test]
    fn the_actor_on_a_peer_comes_from_the_connection() {
        let mut room = Room::new();
        room.join();
        let b = room.join();
        let replies = room.serve(b, moving("Theo", 1, 2));
        let ServerMessage::Presence { peer } = replies[0].message() else {
            panic!("a presence reply");
        };
        assert_eq!(peer.actor, b, "not anything the client said");
    }

    /// A newcomer that learned about peers only when they next moved would
    /// open to an empty room that filled in as people happened to twitch.
    #[test]
    fn a_newcomer_is_told_who_is_already_here() {
        let mut room = Room::new();
        let a = room.join();
        let b = room.join();
        room.serve(a, moving("Mira", 5, 5));
        room.serve(b, moving("Theo", 6, 6));

        let c = room.join();
        let replies = room.serve(c, ClientMessage::Sync);

        let names: Vec<&str> = replies
            .iter()
            .filter_map(|r| match r.message() {
                ServerMessage::Presence { peer } => Some(peer.name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(names, ["Mira", "Theo"]);
        assert!(
            matches!(replies[0], Reply::Direct(ServerMessage::Snapshot { .. })),
            "the document first"
        );
        assert!(
            replies.iter().all(|r| matches!(r, Reply::Direct(_))),
            "to the newcomer alone — nobody else needs telling"
        );
    }

    #[test]
    fn a_newcomer_is_not_told_about_itself() {
        let mut room = Room::new();
        let a = room.join();
        room.serve(a, moving("Mira", 1, 1));

        // The same connection re-syncs, as it does on every reconnect.
        let replies = room.serve(a, ClientMessage::Sync);
        assert!(
            !replies
                .iter()
                .any(|r| matches!(r.message(), ServerMessage::Presence { .. })),
            "its own cursor would chase itself: {replies:?}"
        );
    }

    #[test]
    fn a_closing_connection_tells_everyone_else() {
        let mut room = Room::new();
        let a = room.join();
        room.serve(a, moving("Mira", 1, 1));

        let replies = room.leave(a);
        assert!(
            matches!(
                replies.as_slice(),
                [Reply::Others(ServerMessage::PresenceLeft { actor })] if *actor == a
            ),
            "{replies:?}"
        );
        assert_eq!(room.present().count(), 0);
    }

    #[test]
    fn a_connection_that_never_announced_leaves_quietly() {
        let mut room = Room::new();
        let a = room.join();
        assert!(
            room.leave(a).is_empty(),
            "nobody was drawing them, so nobody needs telling"
        );
    }

    /// Presence is not persisted, so a room rebuilt from its log has nobody in
    /// it — which is correct, because the connections are gone too.
    #[test]
    fn presence_does_not_survive_the_room() {
        let mut room = Room::new();
        let a = room.join();
        room.serve(
            a,
            ClientMessage::Ops {
                ops: vec![an_op(1)],
            },
        );
        room.serve(a, moving("Mira", 1, 1));

        let mut rebuilt = Room::new();
        let b = rebuilt.join();
        rebuilt.serve(
            b,
            ClientMessage::Ops {
                ops: room.log().to_vec(),
            },
        );

        assert_eq!(
            rebuilt.log().len(),
            room.log().len(),
            "the document returns"
        );
        assert_eq!(rebuilt.present().count(), 0, "the people do not");
    }
}
