//! The share routes: minting a public link, and the public read path.
//!
//! Split from `routes.rs` at the 800-line cap. The seam is D-058's: every
//! route here is reachable with the token as the entire credential (or
//! mints one), and nothing else in `routes.rs` is.

use worker::{Request, Response, Result, RouteContext};

use crate::access::Route;
use crate::routes::{error_response, new_id, new_share_token, owner_of, query, ready};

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

/// `GET /view/:token/source` — the public document, as JSX source.
///
/// What `view.` renders (D-51). The token is the entire credential, exactly
/// as it is for `GET /view/:token`; the body is the file's source as the
/// Durable Object prints it, so a share page shows byte-for-byte what a
/// commit would write.
pub(crate) async fn view_source(_req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let Some(token) = ctx.param("token") else {
        return Ok(error_response(400, "missing token"));
    };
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
        return Response::from_json(&serde_json::json!({ "passwordRequired": true }))
            .map(|r| r.with_status(401));
    }
    source_reply(&ctx, &document, &name).await
}

/// `POST /view/:token/unlock` — exchange a password for the document.
///
/// A link with no password is already open and unlocking it is the same as
/// reading it. A link **with** one cannot be opened yet: nothing sets a
/// password today (D-52 owns that, and the KDF choice belongs to the code
/// that writes the hash), so until it exists every attempt is refused — the
/// honest answer, and the same thing a wrong password will say.
pub(crate) async fn view_unlock(_req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let Some(token) = ctx.param("token") else {
        return Ok(error_response(400, "missing token"));
    };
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
        return Response::from_json(&serde_json::json!({ "passwordRequired": true }))
            .map(|r| r.with_status(401));
    }
    source_reply(&ctx, &document, &name).await
}

/// The share page's body: the name from Postgres, the source and frame map from the DO.
async fn source_reply(ctx: &RouteContext<()>, document_id: &str, name: &str) -> Result<Response> {
    let stub = ctx
        .env
        .durable_object("FRESH_DOC_ROOM")?
        .id_from_name(document_id)?
        .get_stub()?;
    let mut reply = stub.fetch_with_str("https://do/share").await?;
    let payload: crate::doc_room::SharePayload = reply.json().await?;
    Response::from_json(&serde_json::json!({
        "name": name,
        "source": payload.source,
        "frames": payload.frames,
    }))
}

/// `PATCH /share-links/:id` — change a link's settings (D-52).
///
/// The two settings the store carries today: who may copy, and when the
/// link stops working. The password is deliberately not here yet — the KDF
/// decision belongs to the change that writes the hash, and a weak default
/// chosen in passing would outlive this comment.
pub(crate) async fn update_share(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::ShareFile).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let Some(link_id) = ctx.param("id") else {
        return Ok(error_response(400, "missing link id"));
    };
    let body: serde_json::Value = match req.json().await {
        Ok(body) => body,
        Err(e) => return Ok(error_response(400, &format!("expected JSON: {e}"))),
    };
    let allow_copy = body.get("allowCopy").and_then(serde_json::Value::as_bool);
    let show_comments = body
        .get("showComments")
        .and_then(serde_json::Value::as_bool);
    // Three states on the wire, matching the store's: absent leaves the
    // expiry alone, null clears it, a number sets it that many hours out.
    let expires_hours = match body.get("expiresInHours") {
        None => None,
        Some(serde_json::Value::Null) => Some(None),
        Some(value) => match value.as_i64() {
            Some(hours) if hours > 0 => Some(Some(hours)),
            _ => {
                return Ok(error_response(
                    400,
                    "expiresInHours must be positive or null",
                ));
            }
        },
    };

    let link_id = link_id.clone();
    let owner = owner_of(&authed);
    match query(&ctx, |client| async move {
        store::update_share_link(
            &client,
            &link_id,
            &owner,
            allow_copy,
            show_comments,
            expires_hours,
        )
        .await
    })
    .await
    {
        Ok(link) => Response::from_json(&serde_json::json!({
            "id": link.id,
            "allowCopy": link.allow_copy,
            "showComments": link.show_comments,
        })),
        Err(response) => Ok(response),
    }
}

/// `DELETE /share-links/:id`: turn the link off (D-52's "Only invited
/// people"). The tombstone stays so the token can never be re-minted; a
/// file made public again gets a fresh link with a fresh token.
pub(crate) async fn revoke_share(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::ShareFile).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let Some(link_id) = ctx.param("id") else {
        return Ok(error_response(400, "missing link id"));
    };
    let link_id = link_id.clone();
    let owner = owner_of(&authed);
    match query(&ctx, |client| async move {
        store::revoke_share_link(&client, &link_id, &owner).await
    })
    .await
    {
        Ok(()) => Response::from_json(&serde_json::json!({ "revoked": true })),
        Err(response) => Ok(response),
    }
}
