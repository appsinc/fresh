//! The sync client: a local document, an outbound queue, and a link.
//!
//! # Offline is normal operation
//!
//! A design tool on a laptop lid-close is offline several times a day, so this
//! is built for that case rather than treating it as an error. An edit is
//! applied **locally first and always**, queued, and sent when there is a link.
//! Nothing in the editing path waits on a round trip.
//!
//! # Actor 0 is ours, and that is not arbitrary
//!
//! The room assigns an actor per connection and **never tells the client what
//! it is** — `docwire`'s `ServerMessage` has no message for it, and the actor on
//! a client's op is discarded. So a locally applied op cannot carry its real
//! actor.
//!
//! `DocRoom::assign_actor` hands out actors starting at **1**. So the client
//! applies optimistically as **actor 0**, which the CRDT's `(lamport, actor)`
//! tie-break makes strictly weaker than any server actor. When the room echoes
//! the op back with its real actor, that echo wins deterministically and the
//! optimistic version is superseded rather than racing it.
//!
//! The cost, stated: between the local edit and the echo, a concurrent op from
//! another actor at the same lamport beats ours and the screen is briefly wrong.
//! It corrects itself on the echo. The alternative — waiting for the server
//! before showing the user their own typing — is worse.

use alloc::string::String;
use alloc::vec::Vec;

use crdt::{Document, Op, Stamp};
use docwire::{ClientMessage, ServerMessage, WireOp};

use crate::transport::{SendError, Transport};

/// The actor a client uses for its own optimistic edits.
///
/// Never assigned by the room, which starts at 1.
pub const LOCAL_ACTOR: u32 = 0;

/// What the status bar shows — the four states D-53 designs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// No link. Edits still work and still queue.
    Offline,
    /// Linked, with work not yet acknowledged.
    Syncing,
    /// Linked, and the room has everything.
    Synced,
    /// The room rejected something. The document is still usable; this is a
    /// state a person must see rather than a crash.
    Conflict,
}

/// A client's view of one document.
#[derive(Debug)]
pub struct SyncClient<T: Transport> {
    doc: Document,
    link: T,
    /// Ops applied locally and not yet acknowledged by the room. **This is the
    /// thing that survives a disconnection**, and the reason an edit made on a
    /// train is not lost.
    pending: Vec<WireOp>,
    lamport: u64,
    status: Status,
    /// The last reason the room gave for refusing something.
    last_error: Option<String>,
    /// Whether a snapshot has been asked for on this link.
    synced_once: bool,
}

impl<T: Transport> SyncClient<T> {
    #[must_use]
    pub fn new(link: T) -> Self {
        let status = if link.is_open() {
            Status::Syncing
        } else {
            Status::Offline
        };
        Self {
            doc: Document::new(),
            link,
            pending: Vec::new(),
            lamport: 0,
            status,
            last_error: None,
            synced_once: false,
        }
    }

    /// The document as this client currently sees it, optimistic edits included.
    #[must_use]
    pub const fn document(&self) -> &Document {
        &self.doc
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

    /// Why the room last refused something, if it did.
    #[must_use]
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    #[must_use]
    pub const fn link(&self) -> &T {
        &self.link
    }

    pub const fn link_mut(&mut self) -> &mut T {
        &mut self.link
    }

    /// Make an edit.
    ///
    /// Applied locally **before** anything touches the network, so the editor
    /// never waits. `build` receives the next Lamport stamp and returns the op
    /// it wants; the actor is [`LOCAL_ACTOR`], and the room will replace it.
    ///
    /// Returns the stamp the op was applied under, which is what a caller needs
    /// to correlate an undo entry with it.
    pub fn edit(&mut self, build: impl FnOnce(Stamp) -> Op) -> Stamp {
        self.lamport += 1;
        let stamp = Stamp::new(self.lamport, LOCAL_ACTOR);
        let op = build(stamp);
        self.doc.apply(&op);
        self.pending.push(WireOp::of(&op));
        self.flush();
        stamp
    }

    /// Send anything queued, if the link is open.
    ///
    /// Safe to call at any time: offline it does nothing and the queue stands.
    pub fn flush(&mut self) {
        if self.pending.is_empty() {
            self.status = if self.link.is_open() {
                Status::Synced
            } else {
                Status::Offline
            };
            return;
        }
        if !self.link.is_open() {
            self.status = Status::Offline;
            return;
        }
        let message = ClientMessage::Ops {
            ops: self.pending.clone(),
        };
        match self.link.send(&message) {
            Ok(()) => self.status = Status::Syncing,
            // Going offline mid-send is ordinary. The queue is untouched.
            Err(SendError::Closed) => self.status = Status::Offline,
            Err(SendError::Failed(reason)) => {
                self.last_error = Some(reason);
                self.status = Status::Offline;
            }
        }
    }

    /// Tell the client the link is up.
    ///
    /// Asks for a snapshot and re-sends the queue, in that order: the snapshot
    /// is the room's truth and the queue is what the room has not heard.
    /// Re-sending a queued op the room already has is harmless, because applying
    /// the same op twice is the same document — that is what the CRDT is for.
    pub fn connected(&mut self) {
        self.synced_once = false;
        self.status = Status::Syncing;
        if self.link.send(&ClientMessage::Sync).is_ok() {
            self.synced_once = true;
        }
        self.flush();
    }

    /// Tell the client the link is down. The queue stands.
    pub fn disconnected(&mut self) {
        self.synced_once = false;
        self.status = Status::Offline;
    }

    /// Take whatever has arrived and apply it.
    ///
    /// Returns how many ops were applied, which is what a caller redraws on.
    pub fn receive(&mut self) -> usize {
        let mut applied = 0usize;
        for message in self.link.poll() {
            applied += self.handle(message);
        }
        if self.pending.is_empty() && self.link.is_open() && self.status != Status::Conflict {
            self.status = Status::Synced;
        }
        applied
    }

    fn handle(&mut self, message: ServerMessage) -> usize {
        match message {
            ServerMessage::Snapshot { ops } | ServerMessage::Ops { ops } => {
                let mut applied = 0;
                for wire in ops {
                    // The actor on the wire is the room's, and authoritative.
                    let actor = wire.actor;
                    if let Ok(op) = wire.clone().into_op(actor) {
                        self.doc.apply(&op);
                        // Keep our counter ahead of anything we have seen, so a
                        // later local edit cannot be stamped below a remote one
                        // it genuinely follows.
                        self.lamport = self.lamport.max(op.stamp().lamport);
                        self.acknowledge(&wire);
                        applied += 1;
                    }
                }
                applied
            }
            // An MCP reply is addressed to whoever made the call, not to the
            // sync client. The *edits* an agent makes arrive separately as
            // `Ops`, exactly as a person's do — so ignoring this frame loses
            // nothing, and treating it as an error would surface a working
            // agent call as a sync failure.
            ServerMessage::Mcp { .. } => 0,
            // **A headless client has no cursor and draws nothing.** Presence
            // is for an editor with a screen; `SyncClient` exists for the
            // cases that have neither, so these frames are not its business.
            // Dropping them is not a loss: nothing here would do anything with
            // a peer, and `Link` — the editor's path — tracks them properly.
            ServerMessage::Presence { .. } | ServerMessage::PresenceLeft { .. } => 0,
            ServerMessage::Error { reason } => {
                // The room refused a batch. The document is still usable, so
                // this is a state to show, not a panic.
                self.last_error = Some(reason);
                self.status = Status::Conflict;
                0
            }
        }
    }

    /// Drop a pending op the room has now echoed.
    ///
    /// Matched on content, ignoring the actor, because the actor is exactly what
    /// the room changed. Two clients can only collide here by producing a
    /// byte-identical op at the same Lamport — same node, key and value — and in
    /// that case both wanted the same result, so dropping one is harmless.
    fn acknowledge(&mut self, echoed: &WireOp) {
        if let Some(i) = self.pending.iter().position(|p| same_edit(p, echoed)) {
            self.pending.remove(i);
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

#[cfg(test)]
mod mcp_frames {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::*;

    /// An agent's MCP reply travels the same socket as sync traffic. The sync
    /// client must let it pass: the edits themselves arrive as `Ops`, and
    /// treating the reply as an error would show a working agent call as a
    /// sync failure.
    #[test]
    fn an_mcp_reply_is_ignored_rather_than_treated_as_an_error() {
        let mut client = SyncClient::new(crate::transport::Loopback::open());
        let before = client.status();

        let applied = client.handle(ServerMessage::Mcp {
            response: r#"{"jsonrpc":"2.0","id":1,"result":{}}"#.to_owned(),
        });

        assert_eq!(applied, 0, "an MCP reply applies no ops");
        assert_eq!(client.status(), before, "and does not move the sync status");
        assert!(client.last_error().is_none(), "and is not an error");
    }
}
