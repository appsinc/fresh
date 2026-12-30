//! A [`Workspace`] backed by rows held in memory.
//!
//! The counterpart to [`MemoryHost`](crate::MemoryHost), and for the same
//! reason: the suite runs against it without an app, a Worker or a database,
//! and the two real hosts are then checked against the same tests.
//!
//! # It is a holder, not a database
//!
//! A real host is handed the rows a call needs by the transport, which ran
//! [`plan`](crate::workspace::plan) first. This one is handed them by a test.
//! Neither filters: if the rows are wrong, the transport's query was wrong,
//! and a second filter here would hide that — a test double whose behaviour
//! diverges from the thing it doubles is the trap `AGENTS.md` records about
//! `break` where the real code used `?`.
//!
//! The one thing it does for itself is mint ids, because that is what a host
//! is for (D-093), and `staged` records what the transport would carry out.

use crate::HostError;
use crate::workspace::{Command, Kind, Page, ProjectRow, Workspace, WorkspaceRow};

/// Rows in memory, plus whatever the tools staged against them.
#[derive(Debug, Default)]
pub struct MemoryWorkspace {
    pub workspaces: Vec<WorkspaceRow>,
    pub projects: Vec<ProjectRow>,
    pub files: Page,
    pub comments: Vec<crate::workspace::CommentRow>,
    pub current: Option<String>,
    /// Every command a tool produced, in order. The transport's job in a
    /// test: assert the tool asked for what it said it did.
    pub staged: Vec<Command>,
    /// When set, `stage` refuses — the path no happy-path test reaches.
    pub refuse: Option<String>,
    /// Counts up so minted ids are distinct and predictable. A real host
    /// uses `crates/ids`; a test wants to be able to write the id down.
    next: u32,
}

impl MemoryWorkspace {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The same workspace, with comments already on a file.
    #[must_use]
    pub fn with_comments(mut self, comments: Vec<crate::workspace::CommentRow>) -> Self {
        self.comments = comments;
        self
    }

    /// One workspace, current, with the projects and files given.
    #[must_use]
    pub fn with(id: &str, projects: Vec<ProjectRow>, files: Vec<crate::FileRow>) -> Self {
        let total = files.len();
        Self {
            workspaces: vec![WorkspaceRow {
                id: id.to_owned(),
                name: "Test workspace".to_owned(),
                plan: "free".to_owned(),
                role: "owner".to_owned(),
            }],
            projects,
            files: Page {
                rows: files,
                total,
                next: None,
            },
            current: Some(id.to_owned()),
            ..Self::default()
        }
    }
}

impl Workspace for MemoryWorkspace {
    fn workspaces(&self) -> &[WorkspaceRow] {
        &self.workspaces
    }

    fn projects(&self) -> &[ProjectRow] {
        &self.projects
    }

    fn comments(&self) -> &[crate::workspace::CommentRow] {
        &self.comments
    }

    fn files(&self) -> &Page {
        &self.files
    }

    fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    fn stage(&mut self, command: Command) -> Result<(), HostError> {
        if let Some(message) = &self.refuse {
            return Err(HostError {
                message: message.clone(),
            });
        }
        self.staged.push(command);
        Ok(())
    }

    fn mint(&mut self, kind: Kind) -> String {
        self.next += 1;
        let prefix = match kind {
            Kind::Comment => "cmnt",
            Kind::File => "file",
            Kind::Project => "fold",
        };
        format!("{prefix}_test{:04}", self.next)
    }
}
