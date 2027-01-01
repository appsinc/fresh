//! Import: other tools' files become this document format, with receipts.
//!
//! The one thing both importers (Paper JSX, Figma REST) share is the
//! **report**: every class or property that arrived is accounted for as
//! mapped, normalised, preserved inert, or dropped with its reason.
//! Nothing vanishes silently; the report is the feature, not the apology
//! (0047, D-102, D-055).
//!
//! Platform rules: this crate compiles to native, browser wasm and Workers
//! wasm like `doc` does, with no I/O (not `#![no_std]`, because Paper's
//! module slicer shares `doc`'s `oxc_parser` dependency). The Figma API
//! client is a trait the embedder implements; fixtures implement it from
//! recorded JSON.

extern crate alloc;

pub mod figma;
pub mod paper;
pub mod report;
pub mod serial;

pub use report::{Disposition, Entry, Report};

/// The document property the last import's report is stored under, on the
/// root node.
///
/// **On the document, not beside it.** Both MCP hosts rebuild their state
/// from the op log on every request, so a report held in memory would be
/// gone before `import_report` could read it; a report in a side table would
/// exist on one host and not the other. A root property rides the same ops
/// as everything else, survives a restart (D-079's test of done), and never
/// reaches the serialised JSX: `mcp::file_source` prints the first page's
/// subtree, and root properties are not part of any page.
pub const REPORT_KEY: &str = "import:report";
