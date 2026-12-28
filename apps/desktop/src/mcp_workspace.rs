//! Local MCP's workspace half: the file list an agent reads, and the writes
//! it asks for.
//!
//! # The same road as a button
//!
//! A command an agent stages is not carried out here. It is drained by the UI
//! thread and handed to the very function the matching button calls —
//! `State::rename_file`, `State::create_project`, and so on. So an agent's
//! rename is optimistic, idempotent and retried on exactly the same terms as
//! a person's (D-093), and there is no second implementation of "rename a
//! file" to drift from the first.
//!
//! That is the same rule `crates/mcp` states for documents: a tool produces
//! ops and the host applies them, never a privileged path around the model.
//! Here the model is the optimistic fold rather than the CRDT, and the rule
//! is unchanged.
//!
//! # Why a snapshot and not a query
//!
//! [`mcp::Workspace`] is synchronous, and the desktop's rows live behind an
//! HTTP call on another thread. The UI thread already holds them — the fold
//! is what the dashboard draws — so it publishes a copy here after every
//! refold and the agent reads that. An agent therefore sees exactly what the
//! person sees, including their pending changes, which is the honest answer
//! to "what is in this workspace".

use std::sync::{Arc, Mutex, MutexGuard};

use mcp::workspace::{Command, Kind, Page, ProjectRow, Workspace, WorkspaceRow};
use mcp::{FileRow, HostError};

use crate::api;

/// What the UI thread has published and what the agent has asked for.
#[derive(Debug, Default)]
struct Shared {
    workspaces: Vec<WorkspaceRow>,
    projects: Vec<ProjectRow>,
    files: Page,
    current: Option<String>,
    /// Commands waiting for the UI thread to carry out.
    outbox: Vec<Command>,
}

/// A handle to the workspace, cloneable across the transports and threads.
#[derive(Clone, Debug, Default)]
pub(crate) struct LocalWorkspace {
    shared: Arc<Mutex<Shared>>,
}

impl LocalWorkspace {
    /// Publish what the dashboard is currently showing.
    ///
    /// Called from the UI thread after every refold, so the agent's view and
    /// the person's view are the same view. Cheap enough to do unconditionally:
    /// a workspace is a few hundred short rows, and a conditional here would
    /// be a cache with an invalidation rule nobody maintains.
    pub(crate) fn publish(
        &self,
        memberships: &[crate::auth::Membership],
        plan: Option<&str>,
        current: Option<&str>,
        workspace: &api::Workspace,
        archive: &[api::FileRow],
    ) {
        let mut shared = self.lock();
        shared.workspaces = memberships
            .iter()
            .map(|m| WorkspaceRow {
                id: m.id.clone(),
                name: m.name.clone(),
                // **The plan we know is the current workspace's.** The
                // memberships endpoint does not carry one per row, so every
                // other workspace reports `unknown` rather than inheriting
                // this one's — an agent told every workspace is `free` would
                // believe something nobody said.
                plan: match (plan, current) {
                    (Some(plan), Some(here)) if here == m.id => plan.to_owned(),
                    _ => "unknown".to_owned(),
                },
                role: m.role.clone(),
            })
            .collect();
        shared.projects = workspace
            .projects
            .iter()
            .map(|p| ProjectRow {
                id: p.id.clone(),
                name: p.name.clone(),
            })
            .collect();
        let row = |f: &api::FileRow, archived: bool| FileRow {
            id: f.id.clone(),
            name: f.name.clone(),
            project: f.project.clone(),
            updated_at: f.updated_at,
            archived,
        };
        // **The trash is in the list, flagged** — not a second list. An agent
        // restoring a file has to be able to find it, and `workspace::plan`
        // is what decides whether a given call sees it (D-12).
        let mut rows: Vec<FileRow> = workspace.files.iter().map(|f| row(f, false)).collect();
        rows.extend(archive.iter().map(|f| row(f, true)));
        // **No paging here, and that is not an oversight.** The desktop holds
        // the whole workspace in memory already, so a page would be a slice
        // of something this process has — cost without a saving. The agent
        // still gets `total`, which is what tells it the answer is whole. A
        // Worker, which pays per row, pages for real.
        shared.files = Page {
            total: rows.len(),
            rows,
            next: None,
        };
        shared.current = current.map(ToOwned::to_owned);
    }

    /// Commands the agent has staged, taken once.
    ///
    /// Drained by the UI thread, which runs each through the same action the
    /// button runs. Taking rather than peeking means a command is carried out
    /// once — a second delivery would be a second file.
    pub(crate) fn drain(&self) -> Vec<Command> {
        core::mem::take(&mut self.lock().outbox)
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        // A poisoned lock means another thread panicked mid-publish. The
        // rows are a snapshot we are about to overwrite anyway, so carrying
        // on with them is better than taking the app down over a file list.
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// One request's worth of rows, owned.
///
/// [`mcp::Workspace`] hands out borrows, and the rows live behind a mutex
/// shared with the UI thread — so a request copies what it needs out, under
/// the lock, and works on that. The same shape `LocalDoc` uses for the
/// document: replay, dispatch, stage, all as one transaction.
#[derive(Debug, Default)]
pub(crate) struct View {
    workspaces: Vec<WorkspaceRow>,
    projects: Vec<ProjectRow>,
    files: Page,
    current: Option<String>,
    staged: Vec<Command>,
}

impl LocalWorkspace {
    /// A snapshot for one request.
    pub(crate) fn view(&self) -> View {
        let shared = self.lock();
        View {
            workspaces: shared.workspaces.clone(),
            projects: shared.projects.clone(),
            files: shared.files.clone(),
            current: shared.current.clone(),
            staged: Vec::new(),
        }
    }

    /// Hand back what the request staged, for the UI thread to carry out.
    pub(crate) fn commit(&self, view: View) {
        if view.staged.is_empty() {
            return;
        }
        self.lock().outbox.extend(view.staged);
    }
}

impl Workspace for View {
    fn workspaces(&self) -> &[WorkspaceRow] {
        &self.workspaces
    }

    fn projects(&self) -> &[ProjectRow] {
        &self.projects
    }

    fn files(&self) -> &Page {
        &self.files
    }

    fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    fn stage(&mut self, command: Command) -> Result<(), HostError> {
        self.staged.push(command);
        Ok(())
    }

    fn mint(&mut self, kind: Kind) -> String {
        mint(kind)
    }
}

/// A fresh id, from the same generator the UI uses (D-093).
///
/// The clock is read here rather than taken from `State`, because this runs
/// on a transport thread that has no `State` to read it from. Same function,
/// same time-sortable shape, so an agent's file and a person's interleave
/// correctly in a list sorted by id.
pub(crate) fn mint(kind: Kind) -> String {
    let mut random = [0u8; 10];
    getrandom::fill(&mut random).expect("the os random source");
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    ids::resource_id(
        match kind {
            Kind::File => ids::Kind::File,
            Kind::Project => ids::Kind::Folder,
        },
        now_ms,
        random,
    )
}
