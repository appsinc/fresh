//! The runtime document model: a node tree with stable IDs, the op set, and merge.
//!
//! CRDT the tree, not the text (D-010). Fractional indexing for child order from
//! day one — retrofitting ordering is a rewrite.
//!
//! `apps/api`'s Durable Object runs this crate's merge logic directly, so it is
//! platform-agnostic like `doc`.
//!
//! Blocked on `docs/todos/02-up-next/0008-crdt-choice.md`: prototype before committing.

#![forbid(unsafe_code)]
