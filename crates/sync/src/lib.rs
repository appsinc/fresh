//! The client half of collaboration: local op log, transport to a document's
//! Durable Object, offline queue, reconnect.
//!
//! Native and browser wasm only. The Durable Object uses `crdt` directly rather
//! than going through this.
//!
//! Offline is normal operation, not an error state. GUI edits, local MCP and
//! remote MCP all go through the same op log; there is no privileged path.

#![forbid(unsafe_code)]

extern crate alloc;

pub mod client;
pub mod transport;

pub use client::{LOCAL_ACTOR, Status, SyncClient};
pub use transport::{Disconnected, Loopback, SendError, Transport};
