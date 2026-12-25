//! One room for the integration tests, which is `sync::Room`.
//!
//! `offline.rs` and `convergence.rs` each carried their own hand-written copy
//! of the room contract, written before [`sync::Room`] existed. Three
//! transcriptions of one contract drift, and the drift is silent: every copy
//! passes its own tests while describing a server that does not exist (D-068).
//!
//! What is left here is the **adapter**, not the behaviour: these suites drive
//! one client at a time and want a flat list of messages back, so this folds
//! `Reply` down for a single connection.

#![allow(dead_code, unreachable_pub)]

use docwire::{ClientMessage, ServerMessage};
use sync::{Reply, Room};

/// A room, and the flat view of it these suites want.
pub struct Fixture {
    room: Room,
}

impl Default for Fixture {
    fn default() -> Self {
        Self::new()
    }
}

impl Fixture {
    #[must_use]
    pub fn new() -> Self {
        Self { room: Room::new() }
    }

    pub fn join(&mut self) -> u32 {
        self.room.join()
    }

    /// Everything the room would send **to this one connection**.
    ///
    /// `Reply::Others` is dropped rather than flattened: it is addressed to
    /// every connection except this one, and in a one-client test that is
    /// nobody. Which is which is tested in `room.rs`, where a second
    /// connection makes it observable.
    pub fn serve(&mut self, actor: u32, sent: Vec<ClientMessage>) -> Vec<ServerMessage> {
        let mut out = Vec::new();
        for message in sent {
            for reply in self.room.serve(actor, message) {
                if let Reply::Direct(m) | Reply::Broadcast(m) = reply {
                    out.push(m);
                }
            }
        }
        out
    }

    /// What every converged client must agree on.
    #[must_use]
    pub fn document(&self) -> crdt::Document {
        self.room.document()
    }

    #[must_use]
    pub fn log(&self) -> &[docwire::WireOp] {
        self.room.log()
    }
}
