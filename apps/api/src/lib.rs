//! The Rust Worker: documents, Durable Objects, remote MCP, Artifacts.
//!
//! Rust rather than Hono because local MCP is Rust inside `apps/desktop`. If
//! this were TypeScript, the JSX parser, the CRDT ops and roughly forty tools
//! would exist twice, in the two places where a divergence is a silent
//! correctness bug (D-027). The Durable Object compounds it: the live CRDT
//! lives in DO storage, so the DO itself runs `crdt`'s merge logic.
//!
//! **Auth issues; Rust verifies** (D-045). Nothing here calls `apps/auth` on a
//! request path except to refresh cached keys and plan state, both over
//! service bindings (D-031). See [`auth`] and `specs/0033-api.md`.

#![forbid(unsafe_code)]

use worker::*;

mod auth;
mod db;
mod routes;

mod doc_room;

pub use doc_room::DocRoom;

use ::apiauth::{Denied, authorize};
use ::authz::Capability;

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    Router::new()
        .get("/health", |_, _| Response::ok("ok"))
        // The protected-resource metadata an agent harness discovers before it
        // knows where to authorize. Deliberately unauthenticated: a client
        // that has no token yet has to be able to read it.
        .get("/.well-known/oauth-protected-resource", |_, ctx| {
            let auth_server = ctx.env.var("AUTH_URL").map(|v| v.to_string()).unwrap_or_default();
            let resource = ctx.env.var("API_RESOURCE").map(|v| v.to_string()).unwrap_or_default();
            Response::from_json(&serde_json::json!({
                "resource": resource,
                "authorization_servers": [auth_server],
                "bearer_methods_supported": ["header"],
                "scopes_supported": [],
            }))
        })
        // Who the caller is, as the API sees them. The first endpoint behind
        // the extractor, and the one an agent harness can use to confirm its
        // token works before trying anything that changes something.
        .get_async("/me", |req, ctx| async move {
            let authed = match auth::authenticate(&req, &ctx.env).await {
                Ok(authed) => authed,
                Err(err) => {
                    let (status, message) = auth::refusal(&err);
                    return Response::from_json(&serde_json::json!({ "error": message }))
                        .map(|r| r.with_status(status));
                }
            };
            Response::from_json(&serde_json::json!({
                "user": authed.caller.user_id,
                "workspace": authed.caller.workspace_id,
                "role": authed.caller.role.map(|r| r.as_stored()),
                "may": {
                    "read":   authed.caller.may(Capability::FileRead),
                    "write":  authorize(&authed.caller, authed.plan, Capability::FileUpdate).is_ok(),
                    // Never false. Rendered anyway, because a client reading
                    // this is deciding whether to show an export button, and
                    // the answer should come from the same place as the rest.
                    "export": authorize(&authed.caller, authed.plan, Capability::FileExport).is_ok(),
                },
            }))
        })
        // Files: the control plane. Every one behind the extractor.
        .get_async("/files", routes::list)
        .post_async("/files", routes::create)
        .get_async("/files/:id", routes::get)
        .delete_async("/files/:id", routes::delete)
        .post_async("/files/:id/share", routes::share)
        // The public read path. No session, no bearer token — the share token
        // in the URL is the whole credential (D-058).
        .get_async("/view/:token", routes::view)
        // One Durable Object per document (0007-cloudflare.md). The document
        // id is the DO name, so routing is a lookup rather than a decision.
        //
        // Authorized before the stub is reached: a DO that authorizes itself
        // would be a second place the rules live.
        .on_async("/doc/:id", |req, ctx| async move {
            let Some(id) = ctx.param("id").cloned() else {
                return Response::error("missing document id", 400);
            };

            let authed = match auth::authenticate(&req, &ctx.env).await {
                Ok(authed) => authed,
                Err(err) => {
                    let (status, message) = auth::refusal(&err);
                    return Response::from_json(&serde_json::json!({ "error": message }))
                        .map(|r| r.with_status(status));
                }
            };

            // A read or a write, decided by method rather than by guesswork.
            let capability = match req.method() {
                Method::Get | Method::Head => Capability::FileRead,
                _ => Capability::FileUpdate,
            };

            if let Err(denied) = authorize(&authed.caller, authed.plan, capability) {
                let (status, message) = match denied {
                    // "You may not", regardless of the bill.
                    Denied::Role => (403, "your role does not allow this".to_owned()),
                    // "You may, but the workspace currently may not." A
                    // different problem, for a different person, with a
                    // different fix — so it reads differently (D-050).
                    Denied::Plan(plan) => (
                        402,
                        plan.refusal().unwrap_or("this workspace is read-only").to_owned(),
                    ),
                };
                return Response::from_json(&serde_json::json!({ "error": message }))
                    .map(|r| r.with_status(status));
            }

            let stub = ctx.env.durable_object("DOC_ROOM")?.id_from_name(&id)?.get_stub()?;
            stub.fetch_with_request(req).await
        })
        .run(req, env)
        .await
}
