//! The MCP tool surface. Defined once.
//!
//! `apps/desktop` serves it locally over stdio and localhost HTTP against the
//! in-memory document; `apps/api` serves it remotely against the document's
//! Durable Object. Same crate — that is what makes D-020's "byte-identical
//! across both" a compile-time fact rather than a promise.
//!
//! This crate does not know whether it is local or remote. Transport and
//! authorization belong to the apps; tool names, parameters and semantics
//! belong here.
//!
//! Expose intent, not primitives (`docs/specs/0009-mcp-surface.md`).

#![forbid(unsafe_code)]
