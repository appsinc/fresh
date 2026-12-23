//! The runtime document model: a node tree with stable IDs, the op set, and merge.
//!
//! **Last-writer-wins per property, with fractional indexing for child order**
//! (D-035). Not Automerge, not Yjs: a general CRDT solves collaborative text
//! editing, which we barely have, and carries per-element metadata that grows with
//! edit history. Ours is O(document), not O(history) — memory and load time must
//! not scale with how long a file has been worked on.
//!
//! CRDT the tree, not the text (D-010). JSX source is what we write at commit
//! time; this is the runtime model.
//!
//! Compiles to native, browser wasm and Workers wasm. No filesystem, no `tokio`,
//! no ambient I/O — `apps/api`'s Durable Object runs this merge directly.
//!
//! MCP is never a privileged path around this. An agent mutation is an [`Op`] like
//! any other (D-020).

#![forbid(unsafe_code)]

extern crate alloc;

mod doc;
mod frac;
mod op;

pub use doc::Document;
pub use frac::{FracIndex, rebalance};
pub use op::{Actor, Lamport, NodeId, Op, Stamp};
