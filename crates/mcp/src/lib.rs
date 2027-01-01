//! The tool surface. Defined once.
//!
//! `apps/desktop` serves this locally over stdio and localhost HTTP against
//! the in-memory document; `apps/api` serves it remotely against the
//! document's Durable Object. **The same crate, so "byte-identical across
//! both transports" (D-020) is a compile-time fact rather than a promise kept
//! by discipline.**
//!
//! Nothing here knows whether it is local or remote. Transport and
//! authorization live in the apps; tool names, parameters and semantics live
//! here. The crate takes a [`Host`] and never opens a socket, reads a file or
//! names a platform type.
//!
//! **Intent, not primitives** (`0009-mcp-surface.md`). A surface of
//! `create_rect(x, y, w, h, fill)` is easy to build and useless in practice,
//! because an agent composing an interface from rectangles has no notion of
//! structure, rhythm or system.
//!
//! **Every mutating tool supports a dry run**, returning the diff it would
//! apply. That is not a nicety for later: an agent will eventually try to
//! wreck a live file, and preview is what makes an unlimited free surface safe
//! to offer.

#![forbid(unsafe_code)]

pub mod diff;
pub mod log_host;
pub mod memory;
pub mod memory_workspace;
pub mod protocol;
pub mod server;
pub mod tool;
pub mod tools;
pub mod workspace;

pub use diff::{Change, Diff};

/// The document as JSX source: the first page's subtree, printed through the
/// file's own printer, under a fixed component name.
///
/// What a share page renders (D-51): `apps/site` parses this with
/// `doc::jsx::parse_frame`, reading the component name back out of the
/// source itself, so the name here only has to be a valid identifier. A
/// document from before pages existed has its root printed instead, and
/// the reserved nodes (`#theme`, `#component`) are never part of a page.
#[must_use]
pub fn file_source(doc: &crdt::Document) -> String {
    let root: crdt::NodeId = 0;
    let page = doc
        .children(root)
        .into_iter()
        .find(|node| doc.get(*node, "tag") == Some("#page"))
        .unwrap_or(root);
    let mut printed = tools::components::printed(doc, page);
    // `#page` is a reserved tag the parser refuses as an element; as the
    // frame's root it is just the frame, which is a `div`.
    if printed.tag() == "#page" {
        printed.set("tag", "div");
    }
    doc::jsx::print_frame(&doc::jsx::Tree {
        name: "Frame".to_owned(),
        props: doc::jsx::Props::default(),
        cva: std::collections::BTreeMap::new(),
        root: printed,
    })
}
pub use log_host::LogHost;
pub use memory::MemoryHost;
pub use memory_workspace::MemoryWorkspace;
pub use protocol::{Request, Response, RpcError};
pub use server::Server;
pub use tool::{Scope, Tool, ToolError, ToolResult};
pub use workspace::{Command, FileRow, Page, ProjectRow, Workspace, WorkspaceRow};

use crdt::{Actor, Document, Lamport, Op};

/// What the crate needs from whoever is hosting it.
///
/// Two implementations exist by design and must behave identically: the
/// desktop app's in-memory document, and the Durable Object's. A third would
/// be a mistake — the point of one trait is that a tool cannot tell them
/// apart.
///
/// **Never a privileged path around the CRDT.** `apply` takes ops, so an MCP
/// edit travels the same road as a GUI edit and merges the same way. A host
/// that applied changes some other way would make MCP a second editor with
/// its own bugs.
pub trait Host {
    /// The document as it stands.
    fn document(&self) -> &Document;

    /// Apply ops the tools produced.
    ///
    /// # Errors
    /// Whatever the host's storage does when it cannot accept a write.
    fn apply(&mut self, ops: &[Op]) -> Result<(), HostError>;

    /// This connection's actor id, assigned by the host.
    ///
    /// Not a parameter the caller supplies: an agent that could name its own
    /// actor could forge another editor's writes and win a last-writer-wins
    /// tie-break on purpose.
    fn actor(&self) -> Actor;

    /// The next Lamport value for this connection.
    fn next_lamport(&mut self) -> Lamport;

    /// The token set the document is designed against, if the host has one.
    ///
    /// `None` is a real answer rather than an error: a document can be opened
    /// before its theme is parsed, and a tool that needs tokens should say so
    /// rather than inventing them.
    fn theme(&self) -> Option<&doc::Theme> {
        None
    }

    /// Fetch and map a Figma file for `import_figma` (0047).
    ///
    /// A host that holds a Figma token (the desktop app's keychain, or a
    /// future API binding) overrides this. The default refuses honestly so
    /// the tool never accepts a personal access token as an argument.
    ///
    /// # Errors
    /// [`ToolError::HostRefused`] when the host has no Figma credentials or
    /// the fetch fails.
    fn fetch_figma(
        &mut self,
        _file_key: &str,
        _convert_auto_layout: bool,
    ) -> Result<import::figma::Prepared, ToolError> {
        Err(ToolError::HostRefused {
            message:
                "Figma import is not configured on this host: connect a Figma token in Fresh first"
                    .to_owned(),
        })
    }
}

/// Why a host refused a write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostError {
    pub message: String,
}

impl core::fmt::Display for HostError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for HostError {}
