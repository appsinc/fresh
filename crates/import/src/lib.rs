//! Import: other tools' files become this document format, with receipts.
//!
//! The one thing both importers (Paper JSX, Figma REST) share is the
//! **report**: every class or property that arrived is accounted for as
//! mapped, normalised, preserved inert, or dropped with its reason.
//! Nothing vanishes silently; the report is the feature, not the apology
//! (0047, D-102, D-055).
//!
//! Platform rules: this crate compiles to native, browser wasm and Workers
//! wasm like `doc` does, so it owns no I/O. The Figma API client is a trait
//! the embedder implements; fixtures implement it from recorded JSON.

#![no_std]
extern crate alloc;

pub mod figma;
pub mod report;

pub use report::{Disposition, Entry, Report};
