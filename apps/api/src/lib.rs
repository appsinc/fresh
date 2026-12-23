//! The Rust Worker: documents, Durable Objects, remote MCP, Artifacts.
//!
//! Rust rather than Hono because local MCP is Rust inside `apps/desktop`. If
//! this were TypeScript, the JSX parser, the CRDT ops and roughly forty tools
//! would exist twice, in the two places where a divergence is a silent
//! correctness bug (D-027). The Durable Object compounds it: the live CRDT lives
//! in DO storage, so the DO itself runs `crdt`'s merge logic.
//!
//! Verifies tokens, never issues them — `apps/auth` issues. Prefer org and role
//! claims inside the token so verification is local and a tool call costs no
//! round trip.
//!
//! Owns `file`, `folder`, `share_link`, `comment`, `usage`. Reads auth's
//! membership tables read-only, and never writes them.
//!
//! Durable Objects in Rust is the one unverified assumption here:
//! `docs/todos/02-up-next/0014-rust-durable-objects-spike.md`.

#![forbid(unsafe_code)]
