//! The seam between the sync client and a socket.
//!
//! A trait, for two reasons that are both load-bearing:
//!
//! 1. **The same client serves a browser WebSocket and a desktop socket.** The
//!    two shells may not fork (`apps/web/README.md`), and the way to guarantee
//!    that is for the logic above this line to be identical.
//! 2. **The offline tests must never open a socket.** `AGENTS.md` requires this
//!    crate to test the offline queue, reconnect and the conflict case. A test
//!    that needs a network is a test that gets marked flaky and then ignored.
//!
//! Poll-based rather than `async`, because this crate compiles to native *and*
//! browser wasm and may not pull in `tokio` — the contract in the README. A
//! real transport pushes arriving messages into a buffer; [`Transport::poll`]
//! drains it whenever the host's event loop runs.

use alloc::string::String;
use alloc::vec::Vec;

use docwire::{ClientMessage, ServerMessage};

/// Why a send failed.
///
/// Deliberately not an error the caller must handle at the call site: going
/// offline mid-edit is **normal operation**, not an exception. The client keeps
/// the op queued and carries on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    /// The socket is not open. The op stays queued.
    Closed,
    /// The transport failed for a reason it can describe.
    Failed(String),
}

/// A link to a document's room.
pub trait Transport {
    /// Whether the link is usable right now.
    fn is_open(&self) -> bool;

    /// Send one message.
    ///
    /// # Errors
    /// [`SendError::Closed`] when offline, which the caller treats as ordinary.
    fn send(&mut self, message: &ClientMessage) -> Result<(), SendError>;

    /// Take everything that has arrived since the last call.
    fn poll(&mut self) -> Vec<ServerMessage>;
}

/// Build the link again after it has dropped.
///
/// Separate from [`Transport`] because reconnecting is the one thing only the
/// concrete transport can do — a browser socket is replaced, a native one is
/// dialled again, and the in-process `Loopback` simply opens. Before this trait
/// the state machine around it carried a `cfg` for each, which meant the shells
/// could not share it and the desktop had none at all.
///
/// **A transport keeps its own wake across a reopen.** The alternative — the
/// caller re-attaching it — is a silently dead link the first time somebody
/// forgets, which is exactly the bug `apps/web` recorded against itself.
pub trait Reopen: Transport {
    /// Try the room again, in place. Any queue lives in [`crate::Link`], not
    /// here, so nothing is lost by replacing the transport underneath it.
    ///
    /// # Errors
    /// What to tell a person when another attempt cannot even be started.
    fn reopen(&mut self) -> Result<(), String>;
}

/// A transport that is never open, for a client that has not connected yet.
///
/// Not a test fixture: starting offline is the honest default for a local-first
/// editor, and it means [`crate::SyncClient`] has no "not yet connected" state
/// distinct from "offline".
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Disconnected;

impl Transport for Disconnected {
    fn is_open(&self) -> bool {
        false
    }

    fn send(&mut self, _message: &ClientMessage) -> Result<(), SendError> {
        Err(SendError::Closed)
    }

    fn poll(&mut self) -> Vec<ServerMessage> {
        Vec::new()
    }
}

/// Nothing to reopen: a client with no transport stays offline, which is a
/// state and not a failure.
impl Reopen for Disconnected {
    fn reopen(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// A transport whose two ends are in the same process.
///
/// This is how the offline, reconnect and conflict tests run two real clients
/// against one room without a network. It is in the crate rather than in
/// `tests/` because the integration tests and the unit tests both need it, and
/// because a second copy would drift.
#[derive(Debug, Default)]
pub struct Loopback {
    open: bool,
    /// What the client has sent and the room has not yet taken.
    pub outbound: Vec<ClientMessage>,
    /// What the room has sent and the client has not yet polled.
    inbound: Vec<ServerMessage>,
}

impl Loopback {
    #[must_use]
    pub fn open() -> Self {
        Self {
            open: true,
            ..Self::default()
        }
    }

    /// Take everything the client has sent, as a room would.
    pub fn take_outbound(&mut self) -> Vec<ClientMessage> {
        core::mem::take(&mut self.outbound)
    }

    /// Deliver a message from the room to the client.
    pub fn deliver(&mut self, message: ServerMessage) {
        self.inbound.push(message);
    }

    /// Drop the link. Queued outbound messages are **lost**, exactly as they
    /// would be when a socket closes mid-send — which is what makes the client's
    /// own queue the thing that saves the edit.
    pub fn disconnect(&mut self) {
        self.open = false;
        self.outbound.clear();
    }

    pub fn reconnect(&mut self) {
        self.open = true;
    }
}

impl Transport for Loopback {
    fn is_open(&self) -> bool {
        self.open
    }

    fn send(&mut self, message: &ClientMessage) -> Result<(), SendError> {
        if !self.open {
            return Err(SendError::Closed);
        }
        self.outbound.push(message.clone());
        Ok(())
    }

    fn poll(&mut self) -> Vec<ServerMessage> {
        core::mem::take(&mut self.inbound)
    }
}

/// There is no socket to rebuild, so the link is simply opened again. The
/// state machine above it is identical either way, which is what makes a
/// reconnect testable with `cargo test` and no network.
impl Reopen for Loopback {
    fn reopen(&mut self) -> Result<(), String> {
        self.reconnect();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn a_disconnected_transport_refuses_to_send_and_delivers_nothing() {
        let mut link = Disconnected;
        assert!(!link.is_open());
        assert_eq!(link.send(&ClientMessage::Sync), Err(SendError::Closed));
        assert!(link.poll().is_empty());
    }

    #[test]
    fn a_closed_loopback_loses_what_was_in_flight() {
        let mut link = Loopback::open();
        link.send(&ClientMessage::Sync).expect("open");
        assert_eq!(link.outbound.len(), 1);
        link.disconnect();
        assert!(link.outbound.is_empty(), "in-flight messages are lost");
        assert_eq!(link.send(&ClientMessage::Sync), Err(SendError::Closed));
    }

    #[test]
    fn polling_drains() {
        let mut link = Loopback::open();
        link.deliver(ServerMessage::Snapshot { ops: Vec::new() });
        assert_eq!(link.poll().len(), 1);
        assert!(link.poll().is_empty(), "a message is delivered once");
    }
}
