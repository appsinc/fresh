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
use apiauth::{Denied, authorize};
use store::{Owner, StoreError};
use worker::{Method, Request, RequestInit, Response, Result, RouteContext};

/// Authenticate, authorize, and connect — the three things every route does.
///
/// Returns the error response rather than an error type so each route is a
/// single `?`-free match, which is what keeps them readable.
async fn ready(
    req: &Request,
    ctx: &RouteContext<()>,
    route: Route,
) -> std::result::Result<(Authenticated, tokio_postgres::Client), Response> {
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

    match db::connect(&ctx.env).await {
        Ok(client) => Ok((authed, client)),
        Err(e) => {
            worker::console_error!("database unavailable: {e}");
            Err(error_response(503, "the database is unavailable"))
        }
    }
}

fn error_response(status: u16, message: &str) -> Response {
    Response::from_json(&serde_json::json!({ "error": message }))
        .map(|r| r.with_status(status))
        .unwrap_or_else(|_| Response::error("internal error", 500).unwrap())
}

/// Where the caller is acting: their workspace, or their personal space.
fn owner_of(authed: &Authenticated) -> Owner {
    match &authed.caller.workspace_id {
        Some(id) => Owner::Workspace(id.clone()),
        None => Owner::Personal(authed.caller.user_id.clone()),
    }
}

/// `NotFound` and `Forbidden` deliberately both become 404 at the edge.
///
/// Telling an unauthorized caller that a file *exists* is the one bit of
/// information they should not get — it turns an id guess into a confirmation.
fn store_error(err: &StoreError) -> Response {
    match err {
        StoreError::NotFound | StoreError::Forbidden => error_response(404, "not found"),
        StoreError::Database(e) => {
            worker::console_error!("store: {e}");
            error_response(500, "internal error")
        }
    }
}

fn file_json(file: &store::File) -> serde_json::Value {
    serde_json::json!({
        "id": file.id,
        "name": file.name,
        "documentId": file.document_id,
        "folderId": file.folder_id,
        "workspace": file.owner.workspace_id(),
        "owner": file.owner.owner_id(),
    })
}

/// `GET /files` — everything the caller can see where they are acting.
pub(crate) async fn list(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let (authed, client) = match ready(&req, &ctx, Route::ListFiles).await {
        Ok(pair) => pair,
        Err(response) => return Ok(response),
    };

    let folder = req
        .url()?
        .query_pairs()
        .find(|(k, _)| k == "folder")
        .map(|(_, v)| v.into_owned());
    match store::list_files(&client, &owner_of(&authed), folder.as_deref()).await {
        Ok(files) => Response::from_json(&serde_json::json!({
            "files": files.iter().map(file_json).collect::<Vec<_>>(),
        })),
        Err(e) => Ok(store_error(&e)),
    }
}

/// `POST /files` — create one, and the document id its DO will be named by.
pub(crate) async fn create(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let (authed, client) = match ready(&req, &ctx, Route::CreateFile).await {
        Ok(pair) => pair,
        Err(response) => return Ok(response),
    };

    let body: serde_json::Value = req.json().await.unwrap_or(serde_json::Value::Null);
    let name = body
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("Untitled");
    let folder = body.get("folderId").and_then(serde_json::Value::as_str);
    let owner = owner_of(&authed);

    // A folder from somebody else's workspace would be a cross-workspace write
    // that every role check above here has already passed.
    if let Some(folder_id) = folder
        && let Err(e) = store::folder_belongs_to(&client, folder_id, &owner).await
    {
        return Ok(store_error(&e));
    }

    let id = new_id(ids::Kind::File);
    let document_id = new_id(ids::Kind::Document);
    match store::create_file(
        &client,
        &id,
        &document_id,
        &owner,
        &authed.caller.user_id,
        name,
        folder,
    )
    .await
    {
        Ok(file) => Response::from_json(&file_json(&file)).map(|r| r.with_status(201)),
        Err(e) => Ok(store_error(&e)),
    }
}

/// `GET /files/:id`
pub(crate) async fn get(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let (authed, client) = match ready(&req, &ctx, Route::GetFile).await {
        Ok(pair) => pair,
        Err(response) => return Ok(response),
    };
    let Some(id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };

    match store::get_file(&client, id).await {
        // The role check said "a viewer may read files". This says "this
        // file". Without it, a token for one workspace reads another's.
        Ok(file) if file.owner == owner_of(&authed) => Response::from_json(&file_json(&file)),
        Ok(_) | Err(StoreError::NotFound | StoreError::Forbidden) => {
            Ok(error_response(404, "not found"))
        }
        Err(e) => Ok(store_error(&e)),
    }
}

/// `DELETE /files/:id` — to the trash, never destroyed.
pub(crate) async fn delete(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let (authed, client) = match ready(&req, &ctx, Route::DeleteFile).await {
        Ok(pair) => pair,
        Err(response) => return Ok(response),
    };
    let Some(id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };

    match store::get_file(&client, id).await {
        Ok(file) if file.owner == owner_of(&authed) => {
            match store::delete_file(&client, id).await {
                Ok(()) => {
                    Response::from_json(&serde_json::json!({ "deleted": id, "restorable": true }))
                }
                Err(e) => Ok(store_error(&e)),
            }
        }
        Ok(_) | Err(StoreError::NotFound | StoreError::Forbidden) => {
            Ok(error_response(404, "not found"))
        }
        Err(e) => Ok(store_error(&e)),
    }
}

/// `POST /files/:id/share` — issue a public link.
///
/// Creating a link is an edit: it changes who can reach the file, so it needs
/// `FileUpdate` rather than `FileRead`. A commenter being able to publish
/// somebody else's work would be a quiet escalation.
pub(crate) async fn share(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let (authed, client) = match ready(&req, &ctx, Route::ShareFile).await {
        Ok(pair) => pair,
        Err(response) => return Ok(response),
    };
    let Some(file_id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };

    match store::get_file(&client, file_id).await {
        Ok(file) if file.owner == owner_of(&authed) => {}
        Ok(_) | Err(StoreError::NotFound | StoreError::Forbidden) => {
            return Ok(error_response(404, "not found"));
        }
        Err(e) => return Ok(store_error(&e)),
    }

    let token = new_share_token();
    match store::create_share_link(
        &client,
        &new_id(ids::Kind::ShareLink),
        file_id,
        &token,
        &authed.caller.user_id,
        None,
    )
    .await
    {
        Ok(link) => Response::from_json(&serde_json::json!({
            "id": link.id,
            // The only time the token is returned. It is a credential, so it
            // is shown once and stored by whoever asked for it.
            "token": link.token,
            "fileId": link.file_id,
        }))
        .map(|r| r.with_status(201)),
        Err(e) => Ok(store_error(&e)),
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
    let client = match db::connect(&ctx.env).await {
        Ok(client) => client,
        Err(e) => {
            worker::console_error!("database unavailable: {e}");
            return Ok(error_response(503, "the database is unavailable"));
        }
    };

    let link = match store::resolve_share_link(&client, token).await {
        Ok(link) => link,
        // A revoked link, an expired one and one that never existed are the
        // same answer. Telling them apart tells a stranger that a file is
        // behind the link they have.
        Err(StoreError::NotFound | StoreError::Forbidden) => {
            return Ok(error_response(404, "not found"));
        }
        Err(e) => return Ok(store_error(&e)),
    };

    if link.has_password {
        // D-66's password gate. The file is not described until the password
        // is given — the name alone can be sensitive.
        return Response::from_json(&serde_json::json!({ "passwordRequired": true }))
            .map(|r| r.with_status(401));
    }

    match store::get_file(&client, &link.file_id).await {
        Ok(file) => Response::from_json(&serde_json::json!({
            "name": file.name,
            "documentId": file.document_id,
            "allowCopy": link.allow_copy,
            "showComments": link.show_comments,
        })),
        Err(e) => Ok(store_error(&e)),
    }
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

    let (authed, client) = match ready(&req, &ctx, route).await {
        Ok(pair) => pair,
        Err(response) => return Ok(response),
    };
    let Some(id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };

    let file = match store::get_file(&client, id).await {
        Ok(file) if file.owner == owner_of(&authed) => file,
        Ok(_) | Err(StoreError::NotFound | StoreError::Forbidden) => {
            return Ok(error_response(404, "not found"));
        }
        Err(e) => return Ok(store_error(&e)),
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

    let (authed, client) = match ready(&req, &ctx, route).await {
        Ok(pair) => pair,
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

    let file = match store::get_file(&client, id).await {
        Ok(file) if file.owner == owner_of(&authed) => file,
        Ok(_) | Err(StoreError::NotFound | StoreError::Forbidden) => {
            return Ok(error_response(404, "not found"));
        }
        Err(e) => return Ok(store_error(&e)),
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
    let (authed, client) = match ready(&req, &ctx, Route::ListFolders).await {
        Ok(pair) => pair,
        Err(response) => return Ok(response),
    };
    let parent = req
        .url()?
        .query_pairs()
        .find(|(k, _)| k == "parent")
        .map(|(_, v)| v.into_owned());

    match store::list_folders(&client, &owner_of(&authed), parent.as_deref()).await {
        Ok(folders) => Response::from_json(&serde_json::json!({
            "folders": folders.iter().map(|f| serde_json::json!({
                "id": f.id,
                "name": f.name,
                "parentId": f.parent_id,
            })).collect::<Vec<_>>(),
        })),
        Err(e) => Ok(store_error(&e)),
    }
}

/// `POST /folders`
pub(crate) async fn create_folder(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let (authed, client) = match ready(&req, &ctx, Route::CreateFolder).await {
        Ok(pair) => pair,
        Err(response) => return Ok(response),
    };
    let body: serde_json::Value = req.json().await.unwrap_or(serde_json::Value::Null);
    let name = body
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("Untitled folder");
    let parent = body.get("parentId").and_then(serde_json::Value::as_str);
    let owner = owner_of(&authed);

    // A parent from another workspace would put this folder somewhere the
    // caller cannot see, which every role check above here already passed.
    if let Some(parent_id) = parent
        && let Err(e) = store::folder_belongs_to(&client, parent_id, &owner).await
    {
        return Ok(store_error(&e));
    }

    match store::create_folder(&client, &new_id(ids::Kind::Folder), &owner, name, parent).await {
        Ok(folder) => Response::from_json(&serde_json::json!({
            "id": folder.id,
            "name": folder.name,
            "parentId": folder.parent_id,
        }))
        .map(|r| r.with_status(201)),
        Err(e) => Ok(store_error(&e)),
    }
}

/// `POST /files/:id/move` — between folders, and possibly between owners.
///
/// Changing owner is a column write and nothing else, which is what D-046
/// bought: the document id does not move, so no share link breaks and the
/// Durable Object behind the file is untouched.
pub(crate) async fn move_file(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let (authed, client) = match ready(&req, &ctx, Route::MoveFile).await {
        Ok(pair) => pair,
        Err(response) => return Ok(response),
    };
    let Some(id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };

    // The caller must already own the file where it is...
    match store::get_file(&client, id).await {
        Ok(file) if file.owner == owner_of(&authed) => {}
        Ok(_) | Err(StoreError::NotFound | StoreError::Forbidden) => {
            return Ok(error_response(404, "not found"));
        }
        Err(e) => return Ok(store_error(&e)),
    }

    let body: serde_json::Value = req.json().await.unwrap_or(serde_json::Value::Null);
    let folder = body.get("folderId").and_then(serde_json::Value::as_str);
    // ...and the destination must be somewhere they may put it. Without this,
    // a legitimate caller could file somebody else'"'"'s work into their own tree.
    let destination = owner_of(&authed);
    if let Some(folder_id) = folder
        && let Err(e) = store::folder_belongs_to(&client, folder_id, &destination).await
    {
        return Ok(store_error(&e));
    }

    match store::move_file(&client, id, &destination, folder).await {
        Ok(file) => Response::from_json(&file_json(&file)),
        Err(e) => Ok(store_error(&e)),
    }
}

/// A resource id: type prefix, then a time-sortable UUIDv7 (D-058).
fn new_id(kind: ids::Kind) -> String {
    let mut random = [0u8; 10];
    fill_random(&mut random);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let now = worker::Date::now().as_millis();
    ids::resource_id(kind, now, random)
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
