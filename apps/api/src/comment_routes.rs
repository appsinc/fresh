//! Comments over HTTP: list a file's threads, write one, resolve one.
//!
//! D-49 and D-50's server half. A reply is a comment with a parent, the
//! shape the store keeps; threading is the client's fold. Access control is
//! two-layered the way every file route is: the role gate in `ready`
//! (commenters may comment on files they cannot edit), then the ownership
//! predicate inside the store's own statement (D-091).

use worker::{Request, Response, Result, RouteContext};

use crate::access::Route;
use crate::routes::{error_response, new_id, owner_of, query, ready};

/// One comment, as every route here returns it.
fn comment_json(comment: &store::Comment) -> serde_json::Value {
    let created_at = comment
        .created_at
        .duration_since(std::time::UNIX_EPOCH)
        .map(|age| age.as_secs())
        .unwrap_or_default();
    serde_json::json!({
        "id": comment.id,
        "parentId": comment.parent_id,
        "authorId": comment.author_id,
        "author": comment.author,
        "nodeId": comment.node_id,
        "body": comment.body,
        "viaAgent": comment.via_agent,
        "resolved": comment.resolved,
        "createdAt": created_at,
    })
}

/// `GET /files/:id/comments` — every live comment, oldest first.
pub(crate) async fn list_comments(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::ListComments).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let Some(file_id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };
    let file_id = file_id.clone();
    let owner = owner_of(&authed);
    match query(&ctx, |client| async move {
        store::list_comments(&client, &file_id, &owner).await
    })
    .await
    {
        Ok(comments) => {
            let rows: Vec<serde_json::Value> = comments.iter().map(comment_json).collect();
            Response::from_json(&serde_json::json!({
                "comments": rows,
                "count": rows.len(),
            }))
        }
        Err(response) => Ok(response),
    }
}

/// `POST /files/:id/comments` — a new thread, or a reply when `parentId`
/// names one. `viaAgent` is set by the MCP transports, never by an agent's
/// own argument: attribution is the transport's fact, not the caller's claim.
pub(crate) async fn create_comment(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::CreateComment).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let Some(file_id) = ctx.param("id") else {
        return Ok(error_response(400, "missing file id"));
    };
    let body: serde_json::Value = match req.json().await {
        Ok(body) => body,
        Err(e) => return Ok(error_response(400, &format!("expected JSON: {e}"))),
    };
    let Some(text) = body
        .get("body")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
    else {
        return Ok(error_response(400, "a comment needs a body"));
    };
    if text.len() > 4000 {
        return Ok(error_response(400, "a comment is at most 4000 bytes"));
    }
    let node_id = body.get("nodeId").and_then(serde_json::Value::as_str);
    let parent_id = body.get("parentId").and_then(serde_json::Value::as_str);
    let via_agent = body
        .get("viaAgent")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);

    // The client's id when it sent a well-formed one (D-093): an agent
    // holds the id from the tool's reply before this write lands. Anything
    // else gets a fresh one; a malformed id is optimism, not an error.
    let id = body
        .get("id")
        .and_then(serde_json::Value::as_str)
        .filter(|id| ids::Kind::of(id) == Some(ids::Kind::Comment))
        .map_or_else(|| new_id(ids::Kind::Comment), str::to_owned);
    let file_id = file_id.clone();
    let author = authed.caller.user_id.clone();
    let owner = owner_of(&authed);
    let text = text.to_owned();
    let node_id = node_id.map(ToOwned::to_owned);
    let parent_id = parent_id.map(ToOwned::to_owned);
    match query(&ctx, |client| async move {
        store::create_comment(
            &client,
            &id,
            &file_id,
            &author,
            &text,
            node_id.as_deref(),
            parent_id.as_deref(),
            via_agent,
            &owner,
        )
        .await
    })
    .await
    {
        Ok(comment) => Ok(Response::from_json(&comment_json(&comment))?.with_status(201)),
        Err(response) => Ok(response),
    }
}

/// `POST /comments/:id/resolve` — close a thread (D-49's Resolve).
pub(crate) async fn resolve_comment(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::ResolveComment).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };
    let Some(comment_id) = ctx.param("id") else {
        return Ok(error_response(400, "missing comment id"));
    };
    let comment_id = comment_id.clone();
    let by = authed.caller.user_id.clone();
    let owner = owner_of(&authed);
    match query(&ctx, |client| async move {
        store::resolve_comment(&client, &comment_id, &by, &owner).await
    })
    .await
    {
        Ok(comment) => Response::from_json(&comment_json(&comment)),
        Err(response) => Ok(response),
    }
}
