//! The GPU renderer for canvas content: node store, layout, culling, instance buffer.
//!
//! # The one rule
//!
//! This crate must not depend on `rune` (D-006) — only `rune-layout`,
//! `rune-justify` and `rune-motion`, which are Rune-independent. That is what
//! keeps Rune a swappable shell, and `cargo xtask check` enforces it.
//!
//! Canvas content is not Rune elements (D-005): the canvas is a single Rune
//! element owning a custom GPU draw, with our own node store behind it. Editor
//! chrome is a normal Rune app and lives in `ui`.
//!
//! The two render paths stay separate — the fast path must never silently
//! converge with the exact path that export and the CI pixel-diff measure.

#![forbid(unsafe_code)]
