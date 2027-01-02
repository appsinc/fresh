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

use mcp::workspace::{Command, FileQuery, Kind, Load, Page, ProjectRow, Workspace, WorkspaceRow};
use mcp::{FileRow, HostError};

use crate::api;

/// What `current` reports when the person is in no workspace.
///
/// A name rather than an id because the desktop has none to give: the
/// Worker uses the user id, which this process never learns. Nothing reads
/// the value — the token scopes every write — so the two transports
/// differing here costs nothing, in the same way their node ids differ.
const PERSONAL: &str = "personal";

/// What the UI thread has published and what the agent has asked for.
#[derive(Debug, Default)]
struct Shared {
    workspaces: Vec<WorkspaceRow>,
    projects: Vec<ProjectRow>,
    files: Page,
    current: Option<String>,
    /// The caller the comment reads go through. Comments are not published
    /// rows: the server owns them, and a stale copy here would let the
    /// local and remote transports answer differently (D-020).
    api: Option<api::Api>,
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
        // **A person with no workspace still has one, from here.** The API
        // treats them as a personal owner and the rail says "Your
        // workspace"; reporting no current workspace would make the agent
        // refuse every write for a person the product serves fine. The id
        // differs from the Worker's — it knows the user id and this does not
        // — and nothing downstream reads it: the token is what scopes a
        // write, on both transports.
        shared.current = Some(current.unwrap_or(PERSONAL).to_owned());
        if shared.workspaces.is_empty() {
            shared.workspaces = vec![WorkspaceRow {
                id: shared.current.clone().unwrap_or_default(),
                name: workspace
                    .me
                    .workspace
                    .clone()
                    .unwrap_or_else(|| "Personal".to_owned()),
                plan: plan.unwrap_or("unknown").to_owned(),
                role: "owner".to_owned(),
            }];
        }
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
    comments: Vec<mcp::workspace::CommentRow>,
    current: Option<String>,
    staged: Vec<Command>,
}

impl LocalWorkspace {
    /// A snapshot for one request, holding exactly the rows that call asked
    /// for.
    ///
    /// **The query is applied here, not skipped.** The desktop has the whole
    /// workspace in memory, so it is tempting to hand all of it over and let
    /// the tool return everything — and that is what the first version did.
    /// An agent that asked for three files got thirty-eight: a cap ignored
    /// rather than a cap reported, which is the failure D-094 names, and the
    /// two transports disagreeing about what one call means.
    ///
    /// So the same `plan` the Worker runs against Postgres runs here against
    /// the published rows. Same filters, same page, same `total`.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn view(&self, want: &Load) -> View {
        #[cfg(not(target_arch = "wasm32"))]
        let (mut view, api) = {
            let shared = self.lock();
            (
                View {
                    workspaces: shared.workspaces.clone(),
                    projects: shared.projects.clone(),
                    files: want
                        .files
                        .as_ref()
                        .map_or_else(Page::default, |q| select(&shared.files.rows, q)),
                    comments: Vec::new(),
                    current: shared.current.clone(),
                    staged: Vec::new(),
                },
                shared.api.clone(),
            )
        };
        #[cfg(target_arch = "wasm32")]
        let view = {
            let shared = self.lock();
            View {
                workspaces: shared.workspaces.clone(),
                projects: shared.projects.clone(),
                files: want
                    .files
                    .as_ref()
                    .map_or_else(Page::default, |q| select(&shared.files.rows, q)),
                comments: Vec::new(),
                current: shared.current.clone(),
                staged: Vec::new(),
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let (Some(file), Some(api)) = (want.comments.as_ref(), api)
            && let Ok(rows) = api.list_comments(file)
        {
            view.comments = rows.iter().map(comment_row).collect();
        }
        view
    }

    /// Give the transport the caller its comment reads go through.
    pub(crate) fn set_api(&self, api: Option<api::Api>) {
        self.lock().api = api;
    }

    /// Hand back what the request staged, for the UI thread to carry out.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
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

    fn comments(&self) -> &[mcp::workspace::CommentRow] {
        &self.comments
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

/// The page of a published list that one query names.
///
/// The in-memory twin of `store::page_files`, and it has to agree with it:
/// same order (most recently edited first, id breaking ties), same
/// exclusions, same cursor format. A difference here is a tool that means
/// one thing locally and another remotely, which is the whole thing D-020
/// forbids.
fn select(rows: &[FileRow], q: &FileQuery) -> Page {
    let search = q.search.as_ref().map(|s| s.to_lowercase());
    let mut matched: Vec<FileRow> = rows
        .iter()
        .filter(|f| q.archived || !f.archived)
        .filter(|f| match &q.project {
            None => true,
            Some(project) => f.project.as_deref() == project.as_deref(),
        })
        .filter(|f| {
            search
                .as_ref()
                .is_none_or(|needle| f.name.to_lowercase().contains(needle))
        })
        .cloned()
        .collect();
    matched.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(b.id.cmp(&a.id)));

    let total = matched.len();
    // The cursor is the last row of the previous page, in the same
    // `seconds|id` form `crates/store` emits. An unreadable one starts over
    // rather than erroring, because unlike the database there is no query to
    // refuse — but it can only ever cost a repeated page, never a wrong one.
    let start = q.cursor.as_ref().map_or(0, |cursor| {
        cursor.split_once('|').map_or(0, |(_, id)| {
            matched.iter().position(|f| f.id == id).map_or(0, |i| i + 1)
        })
    });
    let window: Vec<FileRow> = matched.into_iter().skip(start).take(q.limit).collect();
    let next = if start + window.len() < total {
        window.last().map(|f| format!("{}|{}", f.updated_at, f.id))
    } else {
        None
    };
    Page {
        rows: window,
        total,
        next,
    }
}

/// A desktop comment row as the tools return one.
#[cfg(not(target_arch = "wasm32"))]
fn comment_row(comment: &api::CommentRow) -> mcp::workspace::CommentRow {
    mcp::workspace::CommentRow {
        id: comment.id.clone(),
        parent_id: comment.parent_id.clone(),
        author: comment.author.clone(),
        node_id: comment.node_id.clone(),
        body: comment.body.clone(),
        via_agent: comment.via_agent,
        resolved: comment.resolved,
        created_at: comment.created_at,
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
    let now_ms = crate::host::now_millis();
    ids::resource_id(
        match kind {
            Kind::File => ids::Kind::File,
            Kind::Project => ids::Kind::Folder,
            Kind::Comment => ids::Kind::Comment,
        },
        now_ms,
        random,
    )
}

/// Carry out what an agent asked for over MCP, and publish the result back.
///
/// **Through the same actions the buttons call** (D-094). `create_file` here
/// is `State::new_file`; `rename_file` is the one the dialog commits. So an
/// agent's write is optimistic, idempotent and retried on exactly the terms a
/// person's is (D-093), and there is no second implementation of any of these
/// to drift from the first.
///
/// Publishing afterwards — every frame, not only when something was staged —
/// is what keeps the agent's view and the person's view the same view. A
/// person renaming a file must change what the agent reads next.
pub(crate) fn agent_commands(s: &mut crate::State) -> bool {
    use mcp::workspace::Command;

    let mut acted = false;
    for command in s.agent.commands() {
        acted = true;
        match command {
            Command::CreateFile {
                id,
                name,
                project,
                workspace: _,
            } => {
                // **The agent's id, not a fresh one.** It was minted by the
                // host and already returned to the caller, so the row the
                // agent was told about and the row that appears must be the
                // same row (D-093).
                let name = if name.is_empty() {
                    let mut seed = [0u8; 16];
                    getrandom::fill(&mut seed).expect("the os random source");
                    ids::file_name(u128::from_le_bytes(seed))
                } else {
                    name
                };
                s.create_file_with(id, name, project);
            }
            Command::RenameFile { id, name } => s.rename_file(id, name),
            Command::MoveFile { id, project } => s.move_file(id, project),
            Command::SetFileArchived { id, archived } => {
                if archived {
                    s.delete_file(id);
                } else {
                    s.restore_file(id);
                }
            }
            Command::CreateProject {
                id,
                name,
                workspace: _,
            } => s.create_project_with(id, name),
            Command::RenameProject { id, name } => s.rename_project(id, name),
            Command::AddComment {
                id,
                file,
                body,
                node,
                parent,
            } => s.agent_comment(&id, &file, &body, node.as_deref(), parent.as_deref()),
            Command::ResolveComment { id, .. } => s.agent_resolve(&id),
            // The same store the Image tool will use (0045): cache now, so
            // the canvas draws it this frame; the upload queue drains through
            // the frame loop the moment there is a token to drain with.
            Command::UploadAsset {
                file,
                content_type,
                bytes,
                ..
            } => {
                let _ = s.assets.place(&file, bytes, &content_type);
            }
        }
    }

    s.publish_to_agent();
    acted
}

#[cfg(test)]
mod tests {
    use super::select;
    use mcp::workspace::{FileQuery, FileRow};

    fn rows() -> Vec<FileRow> {
        vec![
            file("file_01", "Checkout flow", Some("fold_01"), 300, false),
            file("file_02", "Pricing page", None, 200, false),
            file("file_03", "Old draft", None, 100, true),
            file("file_04", "Checkout tests", Some("fold_01"), 250, false),
        ]
    }

    fn file(id: &str, name: &str, project: Option<&str>, at: u64, archived: bool) -> FileRow {
        FileRow {
            id: id.to_owned(),
            name: name.to_owned(),
            project: project.map(ToOwned::to_owned),
            updated_at: at,
            archived,
        }
    }

    fn query(limit: usize) -> FileQuery {
        FileQuery {
            limit,
            ..FileQuery::default()
        }
    }

    /// **The cap the agent asked for is the cap it gets.** The first version
    /// published the whole workspace and ignored `limit` — three asked for,
    /// thirty-eight returned — which is the silent truncation in reverse and
    /// made the two transports disagree about one call (D-094).
    #[test]
    fn a_limit_is_obeyed_and_the_rest_is_counted() {
        let page = select(&rows(), &query(2));
        assert_eq!(page.rows.len(), 2);
        // Three live files; the archived one is not in the default list.
        assert_eq!(page.total, 3);
        assert!(page.next.is_some(), "there is another page to ask for");
    }

    /// Most recently edited first, with the id breaking ties — the order
    /// `store::page_files` uses, because a cursor into a different order is
    /// a cursor into a different list.
    #[test]
    fn the_order_matches_the_databases() {
        let page = select(&rows(), &query(10));
        let ids: Vec<&str> = page.rows.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, vec!["file_01", "file_04", "file_02"]);
    }

    /// The cursor reaches the next page rather than the first again — the
    /// bug that presents as a working loop.
    #[test]
    fn a_cursor_continues_where_the_page_stopped() {
        let first = select(&rows(), &query(2));
        let cursor = first.next.clone().expect("another page");
        let second = select(
            &rows(),
            &FileQuery {
                limit: 2,
                cursor: Some(cursor),
                ..FileQuery::default()
            },
        );
        assert_eq!(second.rows.len(), 1);
        assert_eq!(second.rows[0].id, "file_02");
        assert!(second.next.is_none(), "that was the last page");
    }

    /// The trash is a state, not a delete (D-12): out of the list unless
    /// asked for, and reachable when it is.
    #[test]
    fn the_trash_is_excluded_until_asked_for() {
        assert_eq!(select(&rows(), &query(10)).total, 3);
        let with_trash = select(
            &rows(),
            &FileQuery {
                limit: 10,
                archived: true,
                ..FileQuery::default()
            },
        );
        assert_eq!(with_trash.total, 4);
    }

    /// `project: null` means the files in no project — a filter, distinct
    /// from not filtering at all.
    #[test]
    fn a_null_project_selects_the_loose_files() {
        let loose = select(
            &rows(),
            &FileQuery {
                limit: 10,
                project: Some(None),
                ..FileQuery::default()
            },
        );
        assert_eq!(loose.total, 1);
        assert_eq!(loose.rows[0].id, "file_02");

        let filed = select(
            &rows(),
            &FileQuery {
                limit: 10,
                project: Some(Some("fold_01".to_owned())),
                ..FileQuery::default()
            },
        );
        assert_eq!(filed.total, 2);
    }

    /// Search matches the way the dashboard's does: anywhere in the name,
    /// ignoring case.
    #[test]
    fn search_matches_part_of_a_name_in_any_case() {
        let found = select(
            &rows(),
            &FileQuery {
                limit: 10,
                search: Some("CHECKOUT".to_owned()),
                ..FileQuery::default()
            },
        );
        assert_eq!(found.total, 2);
    }
}
