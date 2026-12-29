//! Keeping every open dashboard in a workspace in step (D-098).
//!
//! Two halves: the socket a client holds, and the call a mutation makes.
//! `workspace_room.rs` is the Durable Object between them and says why a
//! change is a doorbell rather than a payload.
//!
//! # Notifying never fails a request
//!
//! Every `notify` here swallows its error and logs. The write has already
//! happened and the caller is entitled to its 200; failing the response
//! because a fan-out hiccuped would turn a cosmetic staleness into a visible
//! error, and the client would then show a change the server had in fact
//! made. The worst case is a colleague who sees it on their next refresh,
//! which is exactly where we were before this existed.

use worker::{Env, Method, Request, RequestInit, Response, Result, RouteContext};

use crate::access::Route;
use crate::auth::Authenticated;
use crate::routes::{error_response, ready};
use crate::workspace_room::{Change, Kind};

/// The binding name, in one place so a typo is one typo.
const ROOM: &str = "FRESH_WORKSPACE_ROOM";

/// `GET /events`: the socket a dashboard holds open.
///
/// Authorized as a read of the workspace: hearing that something changed
/// tells you no more than listing the files does, and anyone who can do the
/// latter can do this.
pub(crate) async fn events(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let authed = match ready(&req, &ctx, Route::ListFiles).await {
        Ok(authed) => authed,
        Err(response) => return Ok(response),
    };

    // **The caller does not name the room.** It is the workspace their token
    // was minted for, so a guessed id in the URL reaches nothing — the same
    // rule the document socket follows about addressing by `documentId`.
    let Some(room) = scope(&authed) else {
        return Ok(error_response(400, "this token names no workspace"));
    };
    let stub = ctx
        .env
        .durable_object(ROOM)?
        .id_from_name(&room)?
        .get_stub()?;
    stub.fetch_with_request(req).await
}

/// Which room this caller belongs to.
///
/// A personal owner gets a room of their own, keyed by their user id. They
/// have no colleagues to hear from today, and giving them a socket anyway
/// means the client has one code path rather than two.
fn scope(authed: &Authenticated) -> Option<String> {
    authed
        .caller
        .workspace_id
        .clone()
        .or_else(|| Some(authed.caller.user_id.clone()))
}

/// Tell the workspace's open dashboards that a slice changed.
///
/// Call it **after** the write has succeeded. Before, and a refusal still
/// rings the bell; every listener then refetches and sees nothing different,
/// which teaches them to distrust the bell.
pub(crate) async fn notify(env: &Env, workspace: &str, kind: Kind) {
    if let Err(error) = ring(env, workspace, kind).await {
        // Logged, never raised: see the module note.
        worker::console_error!("workspace fan-out failed ({workspace}): {error}");
    }
}

/// `notify`, for a caller that already has the request context.
pub(crate) async fn notify_caller(ctx: &RouteContext<()>, authed: &Authenticated, kind: Kind) {
    if let Some(room) = scope(authed) {
        notify(&ctx.env, &room, kind).await;
    }
}

async fn ring(env: &Env, workspace: &str, kind: Kind) -> Result<()> {
    let stub = env
        .durable_object(ROOM)?
        .id_from_name(workspace)?
        .get_stub()?;
    let body = serde_json::to_string(&Change::Changed { kind })
        .map_err(|e| worker::Error::RustError(e.to_string()))?;
    let request = Request::new_with_init(
        "https://do/changed",
        RequestInit::new()
            .with_method(Method::Post)
            .with_body(Some(body.into())),
    )?;
    stub.fetch_with_request(request).await.map(|_| ())
}

/// `POST /internal/workspace/:id/changed` — the same bell, for `apps/auth`.
///
/// Members, invitations and the plan live in that app's tables (D-027), so it
/// is the only one that knows when they change. It reaches this over a
/// **service binding** and never over public HTTPS (D-031).
///
/// # Why it still checks
///
/// The custom domain routes *every* path to this Worker, so "internal" is a
/// naming convention and not a boundary. The first version of this comment
/// claimed nothing outside our Workers could address it, and a `curl` from
/// anywhere disproved that in a second.
///
/// The gate is `Request::cf`. Cloudflare populates it on a request that
/// arrived from the internet and leaves it empty on one that arrived over a
/// service binding, so its presence is exactly the thing being refused. That
/// is a property of the platform rather than a secret we hold, which is why
/// there is no key to rotate or leak.
///
/// What it is worth: this route grants nothing and discloses nothing, and
/// the worst a caller could do is make some dashboards refetch. It is closed
/// because an unauthenticated endpoint that fans out to every open client is
/// an amplifier, and because a door marked internal should be one.
pub(crate) async fn internal_changed(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    // **Measured, not assumed.** A diagnostic deployed against the real
    // domain answered `cf-connecting-ip` present and `cf` populated for a
    // request off the internet; a service binding carries neither.
    if req.cf().is_some() {
        // The same answer an unrouted path gets, so a prober learns nothing
        // about what does exist here.
        return Ok(error_response(404, "not found"));
    }
    let Some(id) = ctx.param("id").cloned() else {
        return Ok(error_response(400, "missing workspace id"));
    };
    let change: Change = match req.json().await {
        Ok(change) => change,
        Err(e) => return Ok(error_response(400, &format!("expected a change: {e}"))),
    };
    let Change::Changed { kind } = change;
    notify(&ctx.env, &id, kind).await;
    Response::empty()
}
