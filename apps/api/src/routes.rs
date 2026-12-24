//! The file routes, every one of them behind the extractor.
//!
//! Each takes `(user, workspace, role)` from [`crate::auth::authenticate`] and
//! calls `authorize` before touching the store. None re-derives who the caller
//! is: a route that authorizes itself is a route that will eventually
//! authorize itself wrongly, and the wrong version looks exactly like the
//! right one.

use crate::auth::{Authenticated, authenticate, refusal};
use crate::db;
use apiauth::{Denied, authorize};
use authz::Capability;
use store::{Owner, StoreError};
use worker::{Request, Response, Result, RouteContext};

/// Authenticate, authorize, and connect — the three things every route does.
///
/// Returns the error response rather than an error type so each route is a
/// single `?`-free match, which is what keeps them readable.
async fn ready(
    req: &Request,
    ctx: &RouteContext<()>,
    capability: Capability,
) -> std::result::Result<(Authenticated, tokio_postgres::Client), Response> {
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
    let (authed, client) = match ready(&req, &ctx, Capability::FileRead).await {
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
    let (authed, client) = match ready(&req, &ctx, Capability::FileCreate).await {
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
    let (authed, client) = match ready(&req, &ctx, Capability::FileRead).await {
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
    let (authed, client) = match ready(&req, &ctx, Capability::FileDelete).await {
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
    let (authed, client) = match ready(&req, &ctx, Capability::FileUpdate).await {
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
