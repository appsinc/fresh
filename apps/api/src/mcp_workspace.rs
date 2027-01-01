//! `POST /mcp` — remote MCP's workspace half (D-094).
//!
//! # Why this is not the document endpoint
//!
//! `POST /files/:id/mcp` forwards to a file's Durable Object, because a
//! document *is* that object and a call against it has to run where the CRDT
//! lives. Files, projects and workspaces are rows in Postgres and belong to
//! no document, so there is no object to forward to and no id in the URL to
//! name one.
//!
//! Two endpoints, therefore — and one surface. `tools/list` here returns the
//! whole list, exactly as the desktop's does, so an agent reads one set of
//! tools and learns one vocabulary. A document tool sent here is refused with
//! a sentence naming the endpoint that serves it, rather than answered
//! wrongly against an empty document.
//!
//! # What the transport does, and what it must not
//!
//! It loads rows and carries out commands. It does not decide what a tool
//! means, which rows a call needs, or whether a name is a tool — those come
//! from `crates/mcp`, so the two transports cannot drift (D-020).
//!
//! `mcp::workspace::plan` is the whole of "which rows": one call, one query
//! plan, derived from the call's own arguments. Without it this file would
//! hold a second list of which tool needs what, and that list would be wrong
//! the first time a tool was added.

use crate::workspace_room::Kind as Slice;
use mcp::workspace::{Command, FileQuery, Kind, Page, ProjectRow, Workspace, WorkspaceRow, plan};
use mcp::{FileRow, HostError, LogHost, Scope, Server};
use serde_json::{Value, json};
use worker::{Request, Response, Result, RouteContext};

use crate::access::Route;
use crate::auth::Authenticated;
use crate::routes::{error_response, new_id, owner_of, query, ready, store_error};
use crate::{db, limit};

/// The actor a remote agent writes as.
///
/// Only reached when a document tool is dispatched here, which this endpoint
/// refuses — it exists because `Server` needs a document host even when
/// every call is a workspace call.
const AGENT_ACTOR: u32 = 0xA6E7;

/// One MCP call against the caller's workspace.
pub(crate) async fn workspace_mcp(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let body: Value = match req.json().await {
        Ok(body) => body,
        Err(e) => {
            return Ok(error_response(
                400,
                &format!("expected a JSON-RPC body: {e}"),
            ));
        }
    };

    let method = body.get("method").and_then(Value::as_str);
    let tool = body
        .get("params")
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str);

    // Decided before the caller is looked at, so the answer cannot depend on
    // who is asking. The same rule, and the same source, as the document
    // endpoint: `mcp::tools::mutates`, never a list kept here.
    let route = match (method, tool) {
        (Some("tools/call"), Some(name)) if mcp::tools::mutates(name) => Route::McpWrite,
        (Some("tools/call"), None) => Route::McpWrite,
        _ => Route::McpRead,
    };

    let authed = match ready(&req, &ctx, route).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };

    // **Remote only** (D-020, `limit.rs`), after authentication so the key is
    // the token's subject, and before Postgres so a throttled call costs
    // nothing we pay for.
    let key = limit::subject(
        &authed.caller.user_id,
        authed.caller.workspace_id.as_deref(),
    );
    if limit::check(&ctx.env, &key).await == limit::Decision::Deny {
        return Ok(limit::throttled(body.get("id")));
    }

    // A document tool has no document here. Refused by name rather than run
    // against an empty one, which would answer "this file has no nodes" —
    // true of the empty document and false of the file the agent meant.
    if let Some(name) = tool
        && mcp::tools::scope(name) == Some(Scope::Document)
    {
        return Ok(rpc_error(
            body.get("id"),
            &format!(
                "`{name}` acts on a document: call it at POST /files/:id/mcp, \
                 with the id from list_files"
            ),
        ));
    }

    let host = match load(&ctx, &authed, method, tool, &body).await {
        Ok(host) => host,
        Err(response) => return Ok(response),
    };

    let mut server = Server::with_workspace(LogHost::replay(&[], AGENT_ACTOR), host);
    let Some(reply) = server.handle_text(&body.to_string()) else {
        // A notification. Answering one is a protocol error some clients
        // drop the connection over.
        return Response::empty().map(|r| r.with_status(204));
    };

    let (_, host) = server.into_parts();
    if let Err(response) = carry_out(&ctx, &authed, host.staged).await {
        return Ok(response);
    }

    Response::ok(reply).map(|r| {
        let mut r = r;
        let _ = r
            .headers_mut()
            .set("content-type", "application/json; charset=utf-8");
        r
    })
}

/// The rows this one call needs, and nothing else.
async fn load(
    ctx: &RouteContext<()>,
    authed: &Authenticated,
    method: Option<&str>,
    tool: Option<&str>,
    body: &Value,
) -> std::result::Result<Rows, Response> {
    // **A person with no workspace still has one, from here.** `owner_of`
    // already treats them as `Owner::Personal` and the dashboard calls it
    // "Your workspace"; a surface that reported no current workspace would
    // refuse every write for a caller the product serves perfectly well.
    let mut rows = Rows {
        current: Some(scope(authed)),
        ..Rows::default()
    };

    // `initialize`, `tools/list` and `ping` touch nothing. Asking Postgres
    // for a workspace in order to answer a handshake is the kind of cost
    // nobody notices until it is every call.
    let (Some("tools/call"), Some(name)) = (method, tool) else {
        return Ok(rows);
    };
    let args = body
        .get("params")
        .and_then(|p| p.get("arguments"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let want = plan(name, &args);
    if want.is_empty() {
        return Ok(rows);
    }

    if want.workspaces {
        // **From `apps/auth`, because `organization` and `member` are its
        // tables** (D-027). The token already carries the one workspace this
        // caller is acting in, and that is the only one this app can speak
        // for without reaching into another app's schema.
        rows.workspaces = vec![WorkspaceRow {
            id: scope(authed),
            name: if authed.caller.workspace_id.is_some() {
                // `organization.name` is `apps/auth`'s column and this app
                // never reads another app's tables (D-027). Empty rather
                // than invented — a name we made up would be worse than none.
                String::new()
            } else {
                "Personal".to_owned()
            },
            plan: authed.plan_label.to_owned(),
            // The token is issued for a role; `ready` has already refused
            // anything this role may not do. A personal owner owns it.
            role: authed
                .caller
                .role
                .map_or("owner", authz::Role::as_stored)
                .to_owned(),
        }];
    }

    let owner = owner_of(authed);
    if want.projects.is_some() {
        let owner = owner.clone();
        let folders = query(ctx, |client| async move {
            store::list_folders(&client, &owner, None).await
        })
        .await?;
        rows.projects = folders
            .into_iter()
            .map(|f| ProjectRow {
                id: f.id,
                name: f.name,
            })
            .collect();
    }

    if let Some(q) = want.files {
        rows.files = page(ctx, &owner, &q).await?;
    }

    if let Some(file) = want.comments {
        rows.comments = comments(ctx, &owner, file).await?;
    }

    Ok(rows)
}

/// A file's comments, one connection for one query (D-091).
async fn comments(
    ctx: &RouteContext<()>,
    owner: &store::Owner,
    file: String,
) -> std::result::Result<Vec<mcp::workspace::CommentRow>, Response> {
    let owner = owner.clone();
    let fetched = query(ctx, |client| async move {
        store::list_comments(&client, &file, &owner).await
    })
    .await?;
    Ok(fetched.iter().map(comment_row).collect())
}

/// A store comment as the tools return one.
fn comment_row(comment: &store::Comment) -> mcp::workspace::CommentRow {
    mcp::workspace::CommentRow {
        id: comment.id.clone(),
        parent_id: comment.parent_id.clone(),
        author: comment.author.clone(),
        node_id: comment.node_id.clone(),
        body: comment.body.clone(),
        via_agent: comment.via_agent,
        resolved: comment.resolved,
        created_at: comment
            .created_at
            .duration_since(std::time::UNIX_EPOCH)
            .map(|age| age.as_secs())
            .unwrap_or_default(),
    }
}

/// One page of files, through the paged read `crates/store` exposes for this.
async fn page(
    ctx: &RouteContext<()>,
    owner: &store::Owner,
    q: &FileQuery,
) -> std::result::Result<Page, Response> {
    let owner = owner.clone();
    let (project, search, cursor) = (q.project.clone(), q.search.clone(), q.cursor.clone());
    let (archived, limit) = (q.archived, q.limit);

    let paged = query(ctx, move |client| async move {
        let request = store::FilePage {
            folder: project.as_ref().map(|p| p.as_deref()),
            search: search.as_deref(),
            archived,
            limit,
            cursor: cursor.as_deref(),
        };
        store::page_files(&client, &owner, &request).await
    })
    .await?;

    Ok(Page {
        rows: paged
            .rows
            .into_iter()
            .map(|f| FileRow {
                id: f.id,
                name: f.name,
                project: f.folder_id,
                updated_at: f.updated_at,
                archived: f.deleted,
            })
            .collect(),
        total: paged.total as usize,
        next: paged.next,
    })
}

/// Carry out what the tools staged.
///
/// # One store call per function (D-091)
///
/// Each command gets its own function with exactly one `store::` call in it,
/// which is the rule `xtask`'s pooling guard holds. A single function with a
/// seven-armed match would read as one query and count as seven, and the
/// guard would be right to count: a connection that serves a second query
/// abandons the first mid-conversation and poisons the pool for whoever
/// borrows it next.
///
/// **One command, not a batch.** A tool stages exactly one write and a
/// request calls exactly one tool, so there is never a second — and if there
/// ever is, it goes one connection at a time, each drained before the next
/// opens, which is what `db::with` guarantees.
async fn carry_out(
    ctx: &RouteContext<()>,
    authed: &Authenticated,
    staged: Vec<Command>,
) -> std::result::Result<(), Response> {
    // **An agent's write rings the same bell as a person's.** A teammate
    // watching the dashboard should not be able to tell which of the two
    // made a file appear, and MCP does not go through the routes that
    // notify (D-098).
    let ringing = !staged.is_empty();
    let owner = owner_of(authed);
    for command in staged {
        let outcome = match command {
            Command::CreateFile {
                id, name, project, ..
            } => create_file(ctx, &owner, &authed.caller.user_id, id, name, project).await,
            Command::RenameFile { id, name } => rename_file(ctx, &owner, id, name).await,
            Command::MoveFile { id, project } => move_file(ctx, &owner, id, project).await,
            Command::SetFileArchived { id, archived: true } => archive(ctx, &owner, id).await,
            Command::SetFileArchived {
                id,
                archived: false,
            } => restore(ctx, &owner, id).await,
            Command::CreateProject { id, name, .. } => create_project(ctx, &owner, id, name).await,
            Command::RenameProject { id, name } => rename_project(ctx, &owner, id, name).await,
            Command::AddComment {
                id,
                file,
                body,
                node,
                parent,
            } => {
                add_comment(
                    ctx,
                    &owner,
                    &authed.caller.user_id,
                    id,
                    file,
                    body,
                    node,
                    parent,
                )
                .await
            }
            Command::ResolveComment { id, .. } => {
                resolve_comment(ctx, &owner, &authed.caller.user_id, id).await
            }
            Command::UploadAsset {
                file,
                name,
                content_type,
                bytes,
            } => store_asset(ctx, &owner, file, name, content_type, bytes).await,
        };
        outcome?;
    }
    if ringing {
        crate::live::notify_caller(ctx, authed, Slice::Files).await;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn add_comment(
    ctx: &RouteContext<()>,
    owner: &store::Owner,
    author: &str,
    id: String,
    file: String,
    body: String,
    node: Option<String>,
    parent: Option<String>,
) -> Wrote {
    let owner = owner.clone();
    let author = author.to_owned();
    wrote(
        db::with(&ctx.env, move |client| async move {
            store::create_comment(
                &client,
                &id,
                &file,
                &author,
                &body,
                node.as_deref(),
                parent.as_deref(),
                // The transport's fact (D-49): this path *is* the agent path.
                true,
                &owner,
            )
            .await
            .map(|_| ())
        })
        .await,
    )
}

async fn resolve_comment(
    ctx: &RouteContext<()>,
    owner: &store::Owner,
    by: &str,
    id: String,
) -> Wrote {
    let owner = owner.clone();
    let by = by.to_owned();
    wrote(
        db::with(&ctx.env, move |client| async move {
            store::resolve_comment(&client, &id, &by, &owner)
                .await
                .map(|_| ())
        })
        .await,
    )
}

/// What one write returns: nothing, or the response the caller gets instead.
type Wrote = std::result::Result<(), Response>;

/// An agent's upload (0045): the row, then the object, exactly as the HTTP
/// route stores one. The name was minted by the tool from the bytes, and
/// `record_asset` keeps the file check as a predicate inside the insert.
async fn store_asset(
    ctx: &RouteContext<()>,
    owner: &store::Owner,
    file: String,
    name: String,
    content_type: String,
    bytes: Vec<u8>,
) -> Wrote {
    let size = bytes.len() as u64;
    let (owner_for_row, row_name, row_type) = (owner.clone(), name.clone(), content_type.clone());
    let recorded = db::with(&ctx.env, move |client| async move {
        store::record_asset(&client, &file, &owner_for_row, &row_name, &row_type, size).await
    })
    .await;
    let created = match recorded {
        Ok(Ok((_, created))) => created,
        Ok(Err(e)) => return Err(store_error(&e)),
        Err(e) => {
            worker::console_error!("database unavailable: {e}");
            return Err(error_response(503, "the database is unavailable"));
        }
    };

    let key = crate::asset_routes::object_key(owner, &name);
    crate::asset_routes::store_bytes(&ctx.env, &key, &content_type, bytes, created)
        .await
        .map_err(|e| {
            worker::console_error!("asset store: {e}");
            error_response(503, "the asset store is unavailable")
        })
}

async fn create_file(
    ctx: &RouteContext<()>,
    owner: &store::Owner,
    created_by: &str,
    id: String,
    name: String,
    project: Option<String>,
) -> Wrote {
    let (owner, created_by) = (owner.clone(), created_by.to_owned());
    // The document id is the server's, always: it names the Durable Object,
    // and a caller that chose one could point a new row at another's room.
    let document_id = new_id(ids::Kind::Document);
    wrote(
        db::with(&ctx.env, move |client| async move {
            store::create_file(
                &client,
                &id,
                &document_id,
                &owner,
                &created_by,
                &name,
                project.as_deref(),
            )
            .await
            .map(|_| ())
        })
        .await,
    )
}

async fn rename_file(
    ctx: &RouteContext<()>,
    owner: &store::Owner,
    id: String,
    name: String,
) -> Wrote {
    let owner = owner.clone();
    wrote(
        db::with(&ctx.env, move |client| async move {
            store::rename_file(&client, &id, &owner, &name)
                .await
                .map(|_| ())
        })
        .await,
    )
}

/// The same owner on both sides: an agent moves a file between projects,
/// never between workspaces. Changing owner is a different operation and the
/// surface does not offer it.
async fn move_file(
    ctx: &RouteContext<()>,
    owner: &store::Owner,
    id: String,
    project: Option<String>,
) -> Wrote {
    let owner = owner.clone();
    wrote(
        db::with(&ctx.env, move |client| async move {
            store::move_file(&client, &id, &owner, &owner, project.as_deref())
                .await
                .map(|_| ())
        })
        .await,
    )
}

async fn archive(ctx: &RouteContext<()>, owner: &store::Owner, id: String) -> Wrote {
    let owner = owner.clone();
    wrote(
        db::with(&ctx.env, move |client| async move {
            store::delete_file(&client, &id, &owner).await
        })
        .await,
    )
}

async fn restore(ctx: &RouteContext<()>, owner: &store::Owner, id: String) -> Wrote {
    let owner = owner.clone();
    wrote(
        db::with(&ctx.env, move |client| async move {
            store::restore_file(&client, &id, &owner).await.map(|_| ())
        })
        .await,
    )
}

async fn create_project(
    ctx: &RouteContext<()>,
    owner: &store::Owner,
    id: String,
    name: String,
) -> Wrote {
    let owner = owner.clone();
    wrote(
        db::with(&ctx.env, move |client| async move {
            store::create_folder(&client, &id, &owner, &name, None)
                .await
                .map(|_| ())
        })
        .await,
    )
}

async fn rename_project(
    ctx: &RouteContext<()>,
    owner: &store::Owner,
    id: String,
    name: String,
) -> Wrote {
    let owner = owner.clone();
    wrote(
        db::with(&ctx.env, move |client| async move {
            store::rename_folder(&client, &id, &owner, &name)
                .await
                .map(|_| ())
        })
        .await,
    )
}

/// One write's two failure modes, turned into the response the caller sees.
fn wrote(outcome: worker::Result<store::Result<()>>) -> Wrote {
    match outcome {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(store_error(&e)),
        Err(e) => {
            worker::console_error!("database unavailable: {e}");
            Err(error_response(503, "the database is unavailable"))
        }
    }
}

/// The rows one call was handed, and what it staged against them.
#[derive(Debug, Default)]
pub(crate) struct Rows {
    workspaces: Vec<WorkspaceRow>,
    projects: Vec<ProjectRow>,
    files: Page,
    comments: Vec<mcp::workspace::CommentRow>,
    current: Option<String>,
    staged: Vec<Command>,
}

impl Workspace for Rows {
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

    fn stage(&mut self, command: Command) -> std::result::Result<(), HostError> {
        self.staged.push(command);
        Ok(())
    }

    fn mint(&mut self, kind: Kind) -> String {
        let mut random = [0u8; 10];
        getrandom::fill(&mut random).expect("the platform random source");
        ids::resource_id(
            match kind {
                Kind::File => ids::Kind::File,
                Kind::Project => ids::Kind::Folder,
                Kind::Comment => ids::Kind::Comment,
            },
            worker::Date::now().as_millis(),
            random,
        )
    }
}

/// What this caller's "current workspace" is: their workspace, or themselves.
///
/// The same split `owner_of` makes, said in the surface's vocabulary.
fn scope(authed: &Authenticated) -> String {
    authed
        .caller
        .workspace_id
        .clone()
        .unwrap_or_else(|| authed.caller.user_id.clone())
}

/// A JSON-RPC error, shaped the way the rest of the surface shapes one.
fn rpc_error(id: Option<&Value>, message: &str) -> Response {
    Response::from_json(&json!({
        "jsonrpc": "2.0",
        "id": id.cloned().unwrap_or(Value::Null),
        "error": { "code": -32_601, "message": message },
    }))
    .unwrap_or_else(|_| error_response(500, "internal error"))
}
