//! The workspace half of the surface: files, projects and the workspaces
//! they live in.
//!
//! # Why this exists at all
//!
//! [`Host`](crate::Host) is a *document*: a node tree, ops, a Lamport clock.
//! Everything the dashboard does — make a file, rename it, move it into a
//! project, put it in the trash — happens outside any document, and until now
//! an agent could do none of it (D-094). It could edit inside a file it was
//! handed and could not find one, make one, or put it anywhere.
//!
//! # Why it is synchronous
//!
//! Reading a file list is I/O on both transports: an HTTP call from the
//! desktop, Postgres from the Worker. An `async` trait here would make
//! [`Server::handle`](crate::Server::handle) async and ripple through the
//! desktop's stdio loop and the Durable Object, and this crate compiles to
//! Workers wasm where there is no ambient runtime to do it on.
//!
//! So it takes the shape the document half already has. [`Host::apply`] does
//! not write to disk either — it *stages* ops that the transport persists
//! afterwards. Here the host answers from rows the transport has already
//! loaded, and writes [`Command`]s the transport carries out. The crate still
//! opens no socket and knows no platform type.
//!
//! [`plan`] is what makes the loading honest: it says, for one call, exactly
//! which rows that call will touch. The transport reads it instead of keeping
//! its own list of which tool needs what — the same reason
//! [`Tool::mutates`](crate::Tool::mutates) lives on the descriptor and not in
//! `apps/api`.
//!
//! # What a host must guarantee
//!
//! Rows handed to [`Workspace::rows`] are already scoped to the caller. This
//! crate does no authorization and must not start: `apps/auth` issues and
//! `apps/api` verifies (D-027), and a tool that filtered by owner would be a
//! third opinion about who may see what.

use serde::{Deserialize, Serialize};

/// A workspace the caller belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRow {
    pub id: String,
    pub name: String,
    /// `free` or `team`, as the billing tables spell it.
    pub plan: String,
    /// The caller's role here — `owner`, `editor`, `viewer`.
    pub role: String,
}

/// A project (a folder, in the API's vocabulary) inside a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRow {
    pub id: String,
    pub name: String,
}

/// A file, as a list shows one.
///
/// **No document in it, ever.** A file list that carried node trees would
/// spend an agent's whole context on one call, which is the failure D-094
/// names. `get_document` is one call away once the agent knows the id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileRow {
    pub id: String,
    pub name: String,
    /// The project it sits in, or `None` for a file at the workspace root.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Seconds since the epoch, as the API returns it.
    pub updated_at: u64,
    /// In the trash. Archived files are excluded from a list unless asked for,
    /// because the trash is a state and not a delete (D-12).
    pub archived: bool,
}

/// A comment, as the tools return one. Flat, with `parentId` carrying the
/// threading: the fold is one pass for any caller, and a pre-nested answer
/// would spend tokens repeating every root under its own replies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentRow {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// The author's display name. `viaAgent` says when it was an agent.
    pub author: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    pub body: String,
    pub via_agent: bool,
    pub resolved: bool,
    /// Seconds since the epoch.
    pub created_at: u64,
}

/// One page of files, with enough to know it is a page.
///
/// `total` beside the rows is not decoration. A truncated answer that looks
/// complete is the Paper trap written down in `AGENTS.md`, and it is worse
/// than an error: the agent proceeds confidently on two thirds of the data.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Page {
    pub rows: Vec<FileRow>,
    /// How many files match the query in total, ignoring the page.
    pub total: usize,
    /// Pass back as `cursor` for the next page. `None` when this is the last.
    pub next: Option<String>,
}

/// Which files a call wants.
///
/// Built by [`plan`] from a call's arguments, so the transport loads one
/// query rather than a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileQuery {
    /// The workspace to look in. `None` means the caller's current one, which
    /// only a host with a notion of "current" can resolve.
    pub workspace: Option<String>,
    /// Restrict to one project. `Some(None)` means files with no project.
    pub project: Option<Option<String>>,
    /// A name search, matched the way the dashboard's own search matches.
    pub search: Option<String>,
    /// Include files in the trash. Off by default.
    pub archived: bool,
    pub limit: usize,
    pub cursor: Option<String>,
}

/// The default page size, and the cap on an explicit `limit`.
///
/// Fifty rows is roughly 4 kB of JSON — a size an agent can read and still
/// have room to act on. The cap exists because a caller asking for 10,000
/// rows does not know what that costs them; `total` tells them there is more.
pub const PAGE: usize = 50;
pub const MAX_PAGE: usize = 200;

/// What one call needs loaded before it can run.
///
/// Returned by [`plan`]. Everything `false`/`None` means the call touches no
/// rows at all — `initialize`, `tools/list`, and the document tools.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Load {
    /// The caller's workspaces.
    pub workspaces: bool,
    /// Projects in this workspace. `Some(None)` means the current one.
    pub projects: Option<Option<String>>,
    /// A page of files.
    pub files: Option<FileQuery>,
    /// Every live comment on this file (D-49, D-50).
    pub comments: Option<String>,
}

impl Load {
    /// Whether this call needs nothing loaded.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        !self.workspaces
            && self.projects.is_none()
            && self.files.is_none()
            && self.comments.is_none()
    }
}

/// The rows a call was given, and the writes it produced.
///
/// A host is a plain holder: the transport fills it from [`plan`], the tools
/// read it, and the transport carries out whatever was staged.
pub trait Workspace {
    /// The workspaces the caller belongs to.
    fn workspaces(&self) -> &[WorkspaceRow];

    /// The projects loaded for this call.
    fn projects(&self) -> &[ProjectRow];

    /// The page of files loaded for this call.
    fn files(&self) -> &Page;

    /// The comments loaded for this call (empty unless the plan asked).
    fn comments(&self) -> &[CommentRow];

    /// Which workspace a call with no explicit one means.
    ///
    /// The desktop has one — the workspace the window is showing. A Worker
    /// resolves it from the token's claim. `None` is a real answer, and the
    /// tools turn it into [`ToolError::NoWorkspace`](crate::ToolError), not a
    /// guess at the first row.
    fn current(&self) -> Option<&str>;

    /// Record a write for the transport to carry out.
    ///
    /// # Errors
    /// When the host will not accept it — no permission, or nothing loaded.
    fn stage(&mut self, command: Command) -> Result<(), crate::HostError>;

    /// A fresh id of this kind, minted by the host.
    ///
    /// **The client mints ids** (D-093), which is what makes a create
    /// idempotent and lets the caller know the id before the write lands. Not
    /// a parameter: an agent that chose its own id could collide with a row
    /// it cannot see.
    fn mint(&mut self, kind: Kind) -> String;
}

/// What kind of id to mint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Project,
    Comment,
}

/// A write a tool decided on, for the transport to carry out.
///
/// Values, not statements: the desktop turns one into the same optimistic
/// change the UI makes (D-093), and the Worker turns it into a `crates/store`
/// call. Neither reinterprets what it means.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "camelCase")]
pub enum Command {
    #[serde(rename_all = "camelCase")]
    CreateFile {
        id: String,
        workspace: String,
        name: String,
        project: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    RenameFile { id: String, name: String },
    #[serde(rename_all = "camelCase")]
    MoveFile { id: String, project: Option<String> },
    #[serde(rename_all = "camelCase")]
    SetFileArchived { id: String, archived: bool },
    #[serde(rename_all = "camelCase")]
    CreateProject {
        id: String,
        workspace: String,
        name: String,
    },
    #[serde(rename_all = "camelCase")]
    RenameProject { id: String, name: String },
    /// A comment or a reply (D-49). `via_agent` is stamped by the transport,
    /// not carried here: both transports *are* the agent path, so every
    /// staged comment is an agent's.
    #[serde(rename_all = "camelCase")]
    AddComment {
        id: String,
        file: String,
        body: String,
        node: Option<String>,
        parent: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ResolveComment { id: String, file: String },
    /// Image bytes for the asset store (0045). The name is already the
    /// content hash (`doc::assets`), computed by the tool, so the transport
    /// carries bytes it never has to interpret: the Worker puts them in R2
    /// and records the row, the desktop caches them and queues the upload.
    #[serde(rename_all = "camelCase")]
    UploadAsset {
        file: String,
        name: String,
        content_type: String,
        bytes: Vec<u8>,
    },
}

/// What one call will touch, decided from its name and arguments alone.
///
/// Pure, and tested against the tool list so a workspace tool cannot be added
/// without one — a tool whose plan is `Load::default()` would run against no
/// rows and report an empty workspace rather than failing.
#[must_use]
pub fn plan(name: &str, args: &serde_json::Value) -> Load {
    let text = |key: &str| {
        args.get(key)
            .and_then(serde_json::Value::as_str)
            .map(ToOwned::to_owned)
    };
    let workspace = text("workspace");

    match name {
        "list_workspaces" => Load {
            workspaces: true,
            ..Load::default()
        },
        "list_projects" => Load {
            workspaces: true,
            projects: Some(workspace),
            ..Load::default()
        },
        // A create needs the workspaces to check the caller is in the one
        // named, and the projects to check the parent exists.
        "create_project" | "create_file" => Load {
            workspaces: true,
            projects: Some(workspace),
            ..Load::default()
        },
        "list_files" | "search_files" => Load {
            workspaces: true,
            projects: Some(workspace.clone()),
            files: Some(file_query(name, args, workspace)),
            comments: None,
        },
        // Every write to a file needs the file itself in hand, which is a
        // one-row page keyed by its id.
        "rename_file" | "move_file" | "archive_file" | "restore_file" => Load {
            workspaces: true,
            projects: Some(workspace.clone()),
            files: Some(FileQuery {
                workspace,
                archived: true,
                limit: MAX_PAGE,
                ..FileQuery::default()
            }),
            comments: None,
        },
        "rename_project" => Load {
            workspaces: true,
            projects: Some(workspace),
            ..Load::default()
        },
        // An upload needs the file in hand: the file id is what authorizes
        // it, and validating against the loaded page is what keeps a foreign
        // id the same NoSuchFile answer everywhere.
        "upload_asset" => Load {
            workspaces: true,
            files: Some(FileQuery {
                workspace,
                limit: MAX_PAGE,
                ..FileQuery::default()
            }),
            ..Load::default()
        },
        // The comment tools need the file in hand (the id is validated
        // against the page) and the file's comments.
        "list_comments" | "add_comment" | "resolve_comment" => Load {
            workspaces: true,
            files: Some(FileQuery {
                workspace,
                archived: true,
                limit: MAX_PAGE,
                ..FileQuery::default()
            }),
            comments: text("file"),
            ..Load::default()
        },
        _ => Load::default(),
    }
}

fn file_query(name: &str, args: &serde_json::Value, workspace: Option<String>) -> FileQuery {
    let text = |key: &str| {
        args.get(key)
            .and_then(serde_json::Value::as_str)
            .map(ToOwned::to_owned)
    };
    // `search_files` is `list_files` with the term in a different argument,
    // kept as two tools because an agent looking for "the search tool" should
    // find one rather than learn an argument.
    let search = if name == "search_files" {
        text("query")
    } else {
        text("search")
    };
    let project = if args.get("project").is_some() {
        // `null` is meaningful: files with no project at all.
        Some(text("project"))
    } else {
        None
    };
    let limit = args
        .get("limit")
        .and_then(serde_json::Value::as_u64)
        .map_or(PAGE, |n| (n as usize).clamp(1, MAX_PAGE));
    FileQuery {
        workspace,
        project,
        search,
        archived: args
            .get("archived")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        limit,
        cursor: text("cursor"),
    }
}

#[cfg(test)]
mod tests {
    use super::{Load, MAX_PAGE, PAGE, plan};
    use serde_json::json;

    /// **Every workspace tool plans something.** A tool with no plan runs
    /// against no rows and answers "your workspace is empty", which is a lie
    /// an agent cannot tell from the truth.
    #[test]
    fn every_workspace_tool_has_a_plan() {
        for tool in crate::tools::all() {
            if tool.scope != crate::tool::Scope::Workspace {
                continue;
            }
            assert_ne!(
                plan(tool.name, &json!({})),
                Load::default(),
                "{} is a workspace tool with no plan",
                tool.name,
            );
        }
    }

    /// A document tool loads nothing. The Worker skips Postgres entirely for
    /// one, which is the whole point of asking.
    #[test]
    fn a_document_tool_loads_nothing() {
        for tool in crate::tools::all() {
            if tool.scope == crate::tool::Scope::Document {
                assert!(
                    plan(tool.name, &json!({})).is_empty(),
                    "{} is a document tool that wants rows",
                    tool.name,
                );
            }
        }
    }

    /// A caller asking for ten thousand rows does not know what that costs
    /// them. The cap is ours to apply; `total` is how they learn there is more.
    #[test]
    fn a_limit_is_clamped_rather_than_obeyed() {
        let huge = plan("list_files", &json!({ "limit": 10_000 }));
        assert_eq!(huge.files.unwrap().limit, MAX_PAGE);
        let zero = plan("list_files", &json!({ "limit": 0 }));
        assert_eq!(
            zero.files.unwrap().limit,
            1,
            "a zero page is a bug, not a page"
        );
        let absent = plan("list_files", &json!({}));
        assert_eq!(absent.files.unwrap().limit, PAGE);
    }

    /// `project: null` is a filter, not an absent argument: it means the
    /// files that sit at the workspace root. Collapsing the two would make
    /// "show me the loose files" unexpressible.
    #[test]
    fn a_null_project_differs_from_no_project_argument() {
        let loose = plan("list_files", &json!({ "project": null }));
        assert_eq!(loose.files.unwrap().project, Some(None));
        let any = plan("list_files", &json!({}));
        assert_eq!(any.files.unwrap().project, None);
    }

    /// The trash is a state, not a delete (D-12), so it is excluded until
    /// asked for — but a write to a file has to find an archived one, or
    /// `restore_file` could never reach its target.
    #[test]
    fn a_list_hides_the_trash_and_a_write_can_still_reach_it() {
        assert!(!plan("list_files", &json!({})).files.unwrap().archived);
        assert!(plan("restore_file", &json!({})).files.unwrap().archived);
    }
}
