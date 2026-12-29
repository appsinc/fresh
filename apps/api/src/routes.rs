//! The file routes, every one of them behind the extractor.
//!
//! Each takes `(user, workspace, role)` from [`crate::auth::authenticate`] and
//! calls `authorize` before touching the store. None re-derives who the caller
//! is: a route that authorizes itself is a route that will eventually
//! authorize itself wrongly, and the wrong version looks exactly like the
//! right one.

use crate::access::Route;
use crate::auth::{Authenticated, authenticate, refusal};
use crate::db;
use crate::limit;
use crate::workspace_room::Kind;
use apiauth::{Denied, authorize};
use store::{Owner, StoreError};
use worker::{Method, Request, RequestInit, Response, Result, RouteContext};

/// Authenticate, authorize, and connect — the three things every route does.
///
/// Returns the error response rather than an error type so each route is a
/// single `?`-free match, which is what keeps them readable.
pub(crate) async fn ready(
    req: &Request,
    ctx: &RouteContext<()>,
    route: Route,
) -> std::result::Result<Authenticated, Response> {
    let capability = route.capability();
    let authed = match authenticate(req, &ctx.env).await {
        Ok(authed) => authed,
        Err(err) => {
            let (status, message) = refusal(&err);
            return Err(error_response(status, &message));
        }
    };

    if let Err(denied) = authorize(&authed.caller, authed.plan, capability) {
        return Err(match denied {
            // Two different problems, for two different people, with two
            // different fixes — so they read differently (D-050).
            Denied::Role => error_response(403, "your role does not allow this"),
            Denied::Plan(plan) => {
                error_response(402, plan.refusal().unwrap_or("this workspace is read-only"))
            }
        });
    }
    Ok(authed)
}

/// Run one query, and turn anything that went wrong into a response.
///
/// **The connection lives and dies inside this call** (D-091). `db::with`
/// closes it before returning, so it goes back to Hyperdrive's pool clean —
/// an abandoned one is read as garbage by whoever borrows it next, and the
/// failure lands on *their* request.
pub(crate) async fn query<T, F, Fut>(
    ctx: &RouteContext<()>,
    body: F,
) -> std::result::Result<T, Response>
where
    F: FnOnce(tokio_postgres::Client) -> Fut,
    Fut: Future<Output = store::Result<T>>,
{
    match db::with(&ctx.env, body).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(e)) => Err(store_error(&e)),
        Err(e) => {
            worker::console_error!("database unavailable: {e}");
            Err(error_response(503, "the database is unavailable"))
        }
    }
}

pub(crate) fn error_response(status: u16, message: &str) -> Response {
    Response::from_json(&serde_json::json!({ "error": message }))
        .map(|r| r.with_status(status))
        .unwrap_or_else(|_| Response::error("internal error", 500).unwrap())
}

/// Where the caller is acting: their workspace, or their personal space.
pub(crate) fn owner_of(authed: &Authenticated) -> Owner {
    match &authed.caller.workspace_id {
        Some(id) => Owner::Workspace(id.clone()),
        None => Owner::Personal(authed.caller.user_id.clone()),
    }
}

/// `NotFound` and `Forbidden` deliberately both become 404 at the edge.
///
/// Telling an unauthorized caller that a file *exists* is the one bit of
/// information they should not get — it turns an id guess into a confirmation.
pub(crate) fn store_error(err: &StoreError) -> Response {
    match err {
        StoreError::NotFound | StoreError::Forbidden => error_response(404, "not found"),
        // 400, not 404: the caller sent something unreadable, and telling
        // them "not found" would send them looking for a row instead of at
        // the cursor they passed.
        StoreError::Invalid(what) => error_response(400, &format!("`{what}` cannot be read")),
        StoreError::Database(e) => {
            // The whole chain, not just `Display`. `tokio_postgres::Error`
            // renders as the bare word `db error` and keeps Postgres's actual
            // complaint in its source — which is the only part worth having in
            // a log, and it cost a deploy to find that out.
            let mut detail = e.to_string();
            let mut source: Option<&(dyn std::error::Error + 'static)> =
                std::error::Error::source(e);
            while let Some(cause) = source {
                detail.push_str(" <- ");
                detail.push_str(&cause.to_string());
                source = cause.source();
            }
            worker::console_error!("store: {detail}");
            error_response(500, "internal error")
        }
    }
}

pub(crate) fn file_json(file: &store::File) -> serde_json::Value {
    serde_json::json!({
        "id": file.id,
        "name": file.name,
        "documentId": file.document_id,
        "folderId": file.folder_id,
        "workspace": file.owner.workspace_id(),
        "owner": file.owner.owner_id(),
        // Unix seconds, so the dashboard's `Edited` column has a time to
        // render and neither side needs a date library to agree on a format.
        "updatedAt": file.updated_at,
    })
}

/// `GET /files` — everything the caller can see where they are acting.
pub(crate) async fn list(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::ListFiles).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };

    let url = req.url()?;
    let param = |key: &str| {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    };
    let folder = param("folder");
    // `?q=` searches the whole workspace rather than the folder filter, which
    // is what a person expects of a search box in a sidebar: they are looking
    // for the file they cannot find, and it is by definition not where they
    // are looking (D-088, D-10).
    // Named `term`, not `query`: `query` is the helper that runs the statement.
    let term = param("q")
        .map(|q| q.trim().to_owned())
        .filter(|q| !q.is_empty());

    // one-connection-ok: these are two arms of one match — exactly one of them
    // runs, so this is a single query however it is read (D-091).
    let owner = owner_of(&authed);
    let found = query(&ctx, |client| async move {
        match &term {
            Some(q) => store::search_files(&client, &owner, q).await,
            None => store::list_files(&client, &owner, folder.as_deref()).await,
        }
    })
    .await;
    match found {
        Ok(files) => Response::from_json(&serde_json::json!({
            "files": files.iter().map(file_json).collect::<Vec<_>>(),
        })),
        Err(response) => Ok(response),
    }
}

/// `POST /files` — create one, and the document id its DO will be named by.
pub(crate) async fn create(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::CreateFile).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };

    let body: serde_json::Value = req.json().await.unwrap_or(serde_json::Value::Null);
    // Named here rather than by the client, so the desktop, the browser,
    // `fresh.new` and an agent creating a file over MCP draw from one
    // vocabulary instead of three (D-086).
    let generated = new_file_name();
    let name = body
        .get("name")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(&generated);
    let folder = body
        .get("folderId")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let owner = owner_of(&authed);

    // The folder's ownership is checked **inside** the insert (D-091): a
    // folder from somebody else's workspace would be a cross-workspace write
    // that every role check above here has already passed.
    //
    // **The client may bring its own id** (D-093). The desktop mints one so a
    // new file is on screen before this request is sent; sending it back means
    // the row it drew and the row we store are the same row, and that a retry
    // cannot make a second one. Anything that is not one of our file ids is
    // ignored rather than refused — an id is a detail of the caller's
    // optimism, not something to fail a create over.
    let id = body
        .get("id")
        .and_then(serde_json::Value::as_str)
        .filter(|id| ids::Kind::of(id) == Some(ids::Kind::File))
        .map_or_else(|| new_id(ids::Kind::File), str::to_owned);
    let document_id = new_id(ids::Kind::Document);
    let name = name.to_owned();
    let created_by = authed.caller.user_id.clone();
    match query(&ctx, |client| async move {
        store::create_file(
            &client,
            &id,
            &document_id,
            &owner,
            &created_by,
            &name,
            folder.as_deref(),
        )
        .await
    })
    .await
    {
        Ok(file) => {
            crate::live::notify_caller(&ctx, &authed, Kind::Files).await;
            Response::from_json(&file_json(&file)).map(|r| r.with_status(201))
        }
        Err(response) => Ok(response),
    }
}

/// `POST /start` — where a client goes after sign-in (D-086).
///
/// Returns the file to open. When the caller has none — a new account, which
/// is every account at some point — it creates the project and the file
/// first, names the file itself, and says so.
///
/// **One endpoint rather than a sequence the client runs.** The alternative is
/// `GET /files` → `POST /folders` → `POST /files` in each shell, which is the
/// same three steps written twice and a first-run flow that can half-happen if
/// the second call fails. Here, a client asks the question it actually has.
///
/// **Which file.** The newest, which on first run is the one just made. A true
/// *most recently opened* needs a column and a client that reports opening,
/// and neither exists yet — `0013-screen-d06-landing` says so rather than
/// letting `createdAt` quietly pass for it.
pub(crate) async fn start(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    // Listing is the capability this needs to answer at all. Creating is a
    // *different* capability, and a viewer may land in a file without being
    // able to conjure one — so the create half is refused for them below
    // rather than being attempted and failing on a permission.
    let authed = match ready(&req, &ctx, Route::ListFiles).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let owner = owner_of(&authed);
    let may_create = authorize(&authed.caller, authed.plan, Route::CreateFile.capability()).is_ok();

    let folder_id = new_id(ids::Kind::Folder);
    // **One query for both halves** (D-091): the CTE returns the newest file
    // when there is one and creates the project and the first file when there
    // is not. Two clients calling this at once on an empty workspace would
    // each create a file — two files on a desk rather than a corrupt row, and
    // the alternative is a constraint the product does not have.
    let owner_for_start = owner.clone();
    let created_by = authed.caller.user_id.clone();
    let project = folder_id.clone();
    let file_id = new_id(ids::Kind::File);
    let document_id = new_id(ids::Kind::Document);
    let file_name = new_file_name();
    let started = query(&ctx, |client| async move {
        store::start_workspace(
            &client,
            &project,
            FIRST_PROJECT,
            &file_id,
            &document_id,
            &owner_for_start,
            &created_by,
            &file_name,
        )
        .await
    })
    .await;

    match started {
        Ok((file, created)) if created && !may_create => {
            // A viewer in an empty workspace. The row exists now, which is a
            // wart worth naming: refusing *before* the statement would need a
            // second query, and the whole point of the statement is that there
            // is only one. A workspace with no files and a viewer-only token
            // is not a state the product can reach today.
            worker::console_error!("viewer landed in an empty workspace: {}", file.id);
            Ok(error_response(403, "your role does not allow this"))
        }
        Ok((file, created)) => {
            let body = if created {
                serde_json::json!({
                    "file": file_json(&file),
                    "project": { "id": folder_id, "name": FIRST_PROJECT },
                    "created": true,
                })
            } else {
                serde_json::json!({ "file": file_json(&file), "created": false })
            };
            Response::from_json(&body).map(|r| r.with_status(if created { 201 } else { 200 }))
        }
        Err(response) => Ok(response),
    }
}

/// `GET /files/:id`
pub(crate) async fn get(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::GetFile).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let Some(id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };

    let id = id.clone();
    let owner = owner_of(&authed);
    match query(
        &ctx,
        |client| async move { store::get_file(&client, &id).await },
    )
    .await
    {
        // The role check said "a viewer may read files". This says "this
        // file". Without it, a token for one workspace reads another's.
        Ok(file) if file.owner == owner => Response::from_json(&file_json(&file)),
        Ok(_) => Ok(error_response(404, "not found")),
        Err(response) => Ok(response),
    }
}

/// `DELETE /files/:id` — to the trash, never destroyed.
pub(crate) async fn delete(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::DeleteFile).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let Some(id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };

    // One query, owner checked inside it (D-091).
    let owner = owner_of(&authed);
    let target = id.clone();
    match query(&ctx, |client| async move {
        store::delete_file(&client, &target, &owner).await
    })
    .await
    {
        Ok(()) => {
            crate::live::notify_caller(&ctx, &authed, Kind::Files).await;
            Response::from_json(&serde_json::json!({ "deleted": id, "restorable": true }))
        }
        Err(response) => Ok(response),
    }
}

/// `POST /files/:id/share` — issue a public link.
///
/// Creating a link is an edit: it changes who can reach the file, so it needs
/// `FileUpdate` rather than `FileRead`. A commenter being able to publish
/// somebody else's work would be a quiet escalation.
pub(crate) async fn share(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::ShareFile).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let Some(file_id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };

    let token = new_share_token();
    // One query: the file's ownership is a predicate inside the `INSERT`
    // (D-091). Publishing somebody else's work is the escalation this check
    // exists to stop, and it is now inseparable from the write.
    let link_id = new_id(ids::Kind::ShareLink);
    let file_id = file_id.clone();
    let share_token = token.clone();
    let created_by = authed.caller.user_id.clone();
    let owner = owner_of(&authed);
    match query(&ctx, |client| async move {
        store::create_share_link(
            &client,
            &link_id,
            &file_id,
            &share_token,
            &created_by,
            &owner,
        )
        .await
    })
    .await
    {
        Ok(link) => Response::from_json(&serde_json::json!({
            "id": link.id,
            // The only time the token is returned. It is a credential, so it
            // is never read back out of the API afterwards.
            "token": token,
            "allowCopy": link.allow_copy,
            "showComments": link.show_comments,
        }))
        .map(|r| r.with_status(201)),
        Err(response) => Ok(response),
    }
}

/// `GET /view/:token` — the public read path.
///
/// **Takes no token of its own and no session**: this is what a link recipient
/// hits, and they have no account. The share token is the entire credential,
/// which is why it is 128 bits and not an id (D-058).
pub(crate) async fn view(_req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let Some(token) = ctx.param("token") else {
        return Ok(error_response(400, "missing token"));
    };
    // One query: the link and the file it points at, joined (D-091). It was a
    // resolve followed by a read, which needed a second connection.
    let token = token.clone();
    let (link, name, document) = match query(&ctx, |client| async move {
        store::resolve_share_target(&client, &token).await
    })
    .await
    {
        Ok(found) => found,
        Err(response) => return Ok(response),
    };

    if link.revoked {
        return Ok(error_response(404, "not found"));
    }
    if link.has_password {
        // D-66's password gate. The file is not described until the password
        // is given — the name alone can be sensitive.
        return Response::from_json(&serde_json::json!({ "passwordRequired": true }))
            .map(|r| r.with_status(401));
    }

    Response::from_json(&serde_json::json!({
        "name": name,
        "documentId": document,
        "allowCopy": link.allow_copy,
        "showComments": link.show_comments,
    }))
}

/// `GET /files/:id/document` — open the document socket for a file.
///
/// **This is where a file row becomes a Durable Object.** The route takes a
/// *file* id, loads the row, checks the caller owns it, and then addresses the
/// DO by the row's `documentId` — which is stable for the file's life, so
/// renaming or moving never strands the document behind it.
///
/// The spike addressed the DO by whatever string was in the URL, which meant
/// any caller could open any room by guessing a name, and a renamed file would
/// have pointed at a different one.
pub(crate) async fn document(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    // A socket that can send ops is a write, even though opening it looks like
    // a read. `?mode=read` is how a viewer follows along.
    let read_only = req
        .url()?
        .query_pairs()
        .any(|(k, v)| k == "mode" && v == "read");
    let route = if read_only {
        Route::OpenDocumentRead
    } else {
        Route::OpenDocumentWrite
    };

    let authed = match ready(&req, &ctx, route).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let Some(id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };

    let target = id.clone();
    let owner = owner_of(&authed);
    let file = match query(&ctx, |client| async move {
        store::get_file(&client, &target).await
    })
    .await
    {
        Ok(file) if file.owner == owner => file,
        Ok(_) => return Ok(error_response(404, "not found")),
        Err(response) => return Ok(response),
    };

    // Addressed by documentId, never by the file id and never by user input.
    let stub = ctx
        .env
        .durable_object("FRESH_DOC_ROOM")?
        .id_from_name(&file.document_id)?
        .get_stub()?;
    stub.fetch_with_request(req).await
}

/// `POST /files/:id/mcp` — one MCP call against a file's document.
///
/// The transport, and only the transport. It decides **who** may call and
/// **whether this call may write**; the tool surface itself is `crates/mcp`,
/// identical to the one `apps/desktop` serves locally (D-020).
///
/// The role gate reads `mcp::tools::mutates` rather than a list of names kept
/// here. A list here would be a second source of truth, and it would drift
/// the first time a tool is added — silently, in the direction of allowing
/// writes.
pub(crate) async fn mcp_call(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let body: serde_json::Value = match req.json().await {
        Ok(body) => body,
        Err(e) => {
            return Ok(error_response(
                400,
                &format!("expected a JSON-RPC body: {e}"),
            ));
        }
    };

    // Which capability this call needs, decided before the caller is even
    // looked at, so the answer cannot depend on who is asking.
    let tool = body
        .get("params")
        .and_then(|p| p.get("name"))
        .and_then(serde_json::Value::as_str);
    let route = match (body.get("method").and_then(serde_json::Value::as_str), tool) {
        (Some("tools/call"), Some(name)) if mcp::tools::mutates(name) => Route::McpWrite,
        (Some("tools/call"), None) => Route::McpWrite,
        // initialize, tools/list, ping and every read tool.
        _ => Route::McpRead,
    };

    let authed = match ready(&req, &ctx, route).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };

    // **Remote only** (D-020, `limit.rs`). Counted after authentication so the
    // key is the token's subject rather than an address, and before the Durable
    // Object is touched so a throttled call costs nothing we are paying for.
    // The local transport in `apps/desktop` has no counterpart to this and
    // deliberately never will.
    let key = limit::subject(
        &authed.caller.user_id,
        authed.caller.workspace_id.as_deref(),
    );
    if limit::check(&ctx.env, &key).await == limit::Decision::Deny {
        return Ok(limit::throttled(body.get("id")));
    }

    let Some(id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };

    let target = id.clone();
    let owner = owner_of(&authed);
    let file = match query(&ctx, |client| async move {
        store::get_file(&client, &target).await
    })
    .await
    {
        Ok(file) if file.owner == owner => file,
        Ok(_) => return Ok(error_response(404, "not found")),
        Err(response) => return Ok(response),
    };

    // Addressed by documentId, never by anything in the URL, exactly as the
    // document socket is.
    let stub = ctx
        .env
        .durable_object("FRESH_DOC_ROOM")?
        .id_from_name(&file.document_id)?
        .get_stub()?;

    let forwarded = Request::new_with_init(
        "https://do/mcp",
        RequestInit::new()
            .with_method(Method::Post)
            .with_body(Some(body.to_string().into())),
    )?;
    stub.fetch_with_request(forwarded).await
}

/// `GET /folders` — folders at the root, or inside `?parent=`.
pub(crate) async fn list_folders(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::ListFolders).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let parent = req
        .url()?
        .query_pairs()
        .find(|(k, _)| k == "parent")
        .map(|(_, v)| v.into_owned());

    let owner = owner_of(&authed);
    match query(&ctx, |client| async move {
        store::list_folders(&client, &owner, parent.as_deref()).await
    })
    .await
    {
        Ok(folders) => Response::from_json(&serde_json::json!({
            "folders": folders.iter().map(|f| serde_json::json!({
                "id": f.id,
                "name": f.name,
                "parentId": f.parent_id,
            })).collect::<Vec<_>>(),
        })),
        Err(response) => Ok(response),
    }
}

/// `POST /folders`
pub(crate) async fn create_folder(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::CreateFolder).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let body: serde_json::Value = req.json().await.unwrap_or(serde_json::Value::Null);
    let name = body
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("Untitled folder");
    let parent = body
        .get("parentId")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let owner = owner_of(&authed);
    let name = name.to_owned();
    // The client's id when it brought one, for the reason `POST /files` takes
    // one (D-093).
    let id = body
        .get("id")
        .and_then(serde_json::Value::as_str)
        .filter(|id| ids::Kind::of(id) == Some(ids::Kind::Folder))
        .map_or_else(|| new_id(ids::Kind::Folder), str::to_owned);

    // A parent from another workspace would put this folder somewhere the
    // caller cannot see, which every role check above here already passed.
    match query(&ctx, |client| async move {
        store::create_folder(&client, &id, &owner, &name, parent.as_deref()).await
    })
    .await
    {
        Ok(folder) => {
            crate::live::notify_caller(&ctx, &authed, Kind::Files).await;
            Response::from_json(&serde_json::json!({
                "id": folder.id,
                "name": folder.name,
                "parentId": folder.parent_id,
            }))
            .map(|r| r.with_status(201))
        }
        Err(response) => Ok(response),
    }
}

/// `POST /files/:id/move` — between folders, and possibly between owners.
///
/// Changing owner is a column write and nothing else, which is what D-046
/// bought: the document id does not move, so no share link breaks and the
/// Durable Object behind the file is untouched.
pub(crate) async fn move_file(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::MoveFile).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let Some(id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };

    let body: serde_json::Value = req.json().await.unwrap_or(serde_json::Value::Null);
    let folder = body
        .get("folderId")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);

    // **One query.** It used to be three — read the file, read the destination
    // folder, then write — each needing its own connection, and an abandoned
    // connection poisons Hyperdrive's pool for whoever borrows it next
    // (D-091). Both ownership checks are predicates inside the `UPDATE` now,
    // which is also the only version with no gap between checking and writing.
    // Same owner on both sides: this route moves a file *within* a
    // workspace. `store::move_file` can change owner too, which is how a
    // personal workspace converts (D-046), and no route exposes that.
    let owner = owner_of(&authed);
    let target = id.clone();
    match query(&ctx, |client| async move {
        store::move_file(&client, &target, &owner, &owner, folder.as_deref()).await
    })
    .await
    {
        Ok(file) => {
            crate::live::notify_caller(&ctx, &authed, Kind::Files).await;
            Response::from_json(&file_json(&file))
        }
        Err(response) => Ok(response),
    }
}

/// A resource id: type prefix, then a time-sortable UUIDv7 (D-058).
pub(crate) fn new_id(kind: ids::Kind) -> String {
    let mut random = [0u8; 10];
    fill_random(&mut random);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let now = worker::Date::now().as_millis();
    ids::resource_id(kind, now, random)
}

/// What first run calls the project it has to create (D-086).
const FIRST_PROJECT: &str = "Drafts";

/// A name for a file nobody has named yet: `Inventive quartz` (D-086).
fn new_file_name() -> String {
    let mut random = [0u8; 16];
    fill_random(&mut random);
    ids::file_name(u128::from_be_bytes(random))
}

/// A share-link token: 128 bits, no prefix, no timestamp (D-058).
///
/// Not an id. `view.` takes no login, so this is the only thing protecting
/// the file.
fn new_share_token() -> String {
    let mut random = [0u8; 16];
    fill_random(&mut random);
    ids::share_token(random)
}

/// The host's CSPRNG. `getrandom` is configured for the `wasm_js` backend,
/// which is this same source — going through it keeps one path rather than
/// two that could diverge.
fn fill_random(buffer: &mut [u8]) {
    getrandom::fill(buffer).expect("the Worker runtime always provides crypto");
}
