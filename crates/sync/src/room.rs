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

use alloc::vec;
use alloc::vec::Vec;

use crdt::Document;
use docwire::{ClientMessage, ServerMessage, WireOp};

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
}

impl Reply {
    /// The message, whoever it is for.
    #[must_use]
    pub const fn message(&self) -> &ServerMessage {
        match self {
            Self::Direct(m) | Self::Broadcast(m) => m,
        }
    }
}

/// A document room: the op log, and the next actor to hand out.
#[derive(Debug, Clone)]
pub struct Room {
    log: Vec<WireOp>,
    next_actor: u32,
}

impl Default for Room {
    fn default() -> Self {
        Self::new()
    }
}

impl Room {
    #[must_use]
    pub const fn new() -> Self {
        Self {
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
            ClientMessage::Sync => vec![Reply::Direct(ServerMessage::Snapshot {
                ops: self.log.clone(),
            })],
            ClientMessage::Ops { ops } => self.accept(actor, ops),
            ClientMessage::Mcp { .. } => vec![Reply::Direct(ServerMessage::Error {
                reason: "this room serves documents, not MCP".into(),
            })],
        }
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
