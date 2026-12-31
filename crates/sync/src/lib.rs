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

pub mod assets;
pub mod client;
pub mod link;
/// A real transport over a native WebSocket. Native-only: a browser has no
/// thread to put one on, and `socket` is the same job through `web_sys`.
#[cfg(not(target_arch = "wasm32"))]
pub mod native;
pub mod presence;
pub mod room;
/// A real transport over a browser WebSocket. Browser-only: there is no
/// `WebSocket` on a native host, and `crates/sync` does not own one.
#[cfg(target_arch = "wasm32")]
pub mod socket;
pub mod transport;
#[cfg(not(target_arch = "wasm32"))]
pub mod workspace;

pub use assets::{AssetQueue, Drained, PendingUpload, UploadError};
pub use client::{LOCAL_ACTOR, Status, SyncClient};
pub use docwire::{Cursor, Peer, ServerMessage};
pub use link::{Link, OPTIMISTIC_ACTOR};
#[cfg(not(target_arch = "wasm32"))]
pub use native::{NativeSocket, NativeWake};
pub use presence::{Announcer, Presence, Present};
pub use room::{Reply, Room};
#[cfg(target_arch = "wasm32")]
pub use socket::{SocketTransport, Wake};
pub use transport::{Disconnected, Loopback, Reopen, SendError, Transport};
#[cfg(not(target_arch = "wasm32"))]
pub use workspace::WorkspaceFeed;
