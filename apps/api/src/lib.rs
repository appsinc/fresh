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

use ::apiauth::authorize;
use ::authz::Capability;
use worker::*;

mod access;
mod asset_routes;
mod auth;
mod comment_routes;
mod cors;
mod db;
mod limit;
mod live;
mod manage;
mod mcp_workspace;
mod routes;
mod share_routes;

mod doc_room;
mod workspace_room;

pub use doc_room::DocRoom;

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let origin = req.headers().get("origin").ok().flatten();
    let app_url = env.var("APP_URL").ok().map(|v| v.to_string());
    let api_resource = env.var("API_RESOURCE").ok().map(|v| v.to_string());
    let auth_url = env.var("AUTH_URL").ok().map(|v| v.to_string());
    let allowed = origin.as_deref().and_then(|o| {
        cors::allowed_origin(
            o,
            app_url.as_deref(),
            api_resource.as_deref(),
            auth_url.as_deref(),
        )
    });

    if req.method() == Method::Options {
        let headers = Headers::new();
        headers.set("vary", "Origin")?;
        return if let Some(allowed) = allowed {
            headers.set("access-control-allow-origin", allowed)?;
            headers.set("access-control-allow-methods", cors::ALLOW_METHODS)?;
            headers.set("access-control-allow-headers", cors::ALLOW_HEADERS)?;
            headers.set("access-control-max-age", cors::MAX_AGE)?;
            Ok(Response::empty()?.with_status(204).with_headers(headers))
        } else {
            Ok(Response::empty()?.with_status(403).with_headers(headers))
        };
    }

    let resp = Router::new()
        .get("/health", |_, _| Response::ok("ok"))
        // The protected-resource metadata an agent harness discovers before it
        // knows where to authorize. Deliberately unauthenticated: a client
        // that has no token yet has to be able to read it.
        .get("/.well-known/oauth-protected-resource", |_, ctx| {
            let auth_server = ctx.env.var("AUTH_URL").map(|v| v.to_string()).unwrap_or_default();
            // MCP_RESOURCE, not API_RESOURCE: the metadata names one
            // resource (RFC 9728), while API_RESOURCE is the list of
            // identifiers this Worker accepts tokens for.
            let resource = ctx.env.var("MCP_RESOURCE").map(|v| v.to_string()).unwrap_or_default();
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
            // The names behind those ids, from apps/auth over the binding —
            // the rail says "Puru's workspace", and a token carries ids only
            // (D-086).
            let identity = auth::fetch_identity(
                &ctx.env,
                &authed.caller.user_id,
                authed.caller.workspace_id.as_deref(),
            )
            .await;

            Response::from_json(&serde_json::json!({
                "user": authed.caller.user_id,
                "workspace": authed.caller.workspace_id,
                "name": identity.user_name,
                "email": identity.email,
                "workspaceName": identity.workspace_name,
                "role": authed.caller.role.map(|r| r.as_stored()),
                // What the rail's chip says. See `auth::Authenticated`.
                "plan": authed.plan_label,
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
        // Where a client goes after sign-in: the file to open, and the
        // project and file themselves when the workspace has neither (D-086).
        .post_async("/start", routes::start)
        // Files: the control plane. Every one behind the extractor.
        .get_async("/files", routes::list)
        .post_async("/files", routes::create)
        .get_async("/files/:id", routes::get)
        .delete_async("/files/:id", routes::delete)
        .post_async("/files/:id/share", share_routes::share)
        // The public read path. No session, no bearer token — the share token
        // in the URL is the whole credential (D-058).
        .get_async("/view/:token", share_routes::view)
        .get_async("/view/:token/source", share_routes::view_source)
        .post_async("/view/:token/unlock", share_routes::view_unlock)
        .patch_async("/share-links/:id", share_routes::update_share)
        .delete_async("/share-links/:id", share_routes::revoke_share)
        // The asset pipeline (0045): raw image bytes in, content-addressed
        // name out, and the same bytes back on the way the canvas fetches
        // them. Both behind the extractor like every file route.
        .post_async("/files/:id/assets", asset_routes::upload)
        .get_async("/files/:id/assets/:name", asset_routes::serve)
        .get_async("/files/:id/comments", comment_routes::list_comments)
        .post_async("/files/:id/comments", comment_routes::create_comment)
        .post_async("/comments/:id/resolve", comment_routes::resolve_comment)
        .get_async("/files/:id/move", routes::move_file)
        .post_async("/files/:id/move", routes::move_file)
        .patch_async("/files/:id", manage::rename_file)
        .post_async("/files/:id/restore", manage::restore_file)
        // The trash. Its own path, because `/files/:id` would have swallowed
        // `/files/deleted` and a flag cannot switch a list between two
        // disjoint sets without becoming a second endpoint (D-088, D-08).
        .get_async("/archive", manage::archive)
        .get_async("/folders", routes::list_folders)
        .post_async("/folders", routes::create_folder)
        .patch_async("/folders/:id", manage::rename_folder)
        .delete_async("/folders/:id", manage::delete_folder)
        // One Durable Object per document (0007-cloudflare.md), addressed by
        // the file row's documentId rather than by anything in the URL. The
        // route authorizes before the stub is reached: a DO that authorized
        // itself would be a second place the rules live.
        .on_async("/files/:id/document", routes::document)
        // One MCP call, authorized by role and by plan before it reaches the
        // document. The surface behind it is crates/mcp — the same one
        // apps/desktop serves locally.
        .post_async("/files/:id/mcp", routes::mcp_call)
        // **Two endpoints, one surface** (D-094). A document lives in a
        // Durable Object and is reached by its file's id; files, projects
        // and workspaces are rows and belong to no document. Both return the
        // whole tool list, so an agent learns one vocabulary.
        .post_async("/mcp", mcp_workspace::workspace_mcp)
        // **The dashboard's live channel** (D-098). A socket per open
        // dashboard, a Durable Object per workspace, and a message that says
        // only which slice changed.
        // **No id in the path.** The room is the workspace the token was
        // minted for, so an id here would be a parameter the handler ignores
        // and a caller could reasonably expect to work.
        .get_async("/events", live::events)
        // Rung by `apps/auth` over a service binding when members,
        // invitations or the plan change: those are its tables (D-027), so it
        // is the only app that knows.
        .post_async("/internal/workspace/:id/changed", live::internal_changed)
        .run(req, env)
        .await?;

    // WebSocket 101 responses are immutable in Cloudflare Workers and do not
    // carry CORS headers.
    if resp.status_code() == 101 {
        return Ok(resp);
    }

    if let Some(allowed) = allowed {
        let headers = resp.headers().clone();
        headers.set("access-control-allow-origin", allowed)?;
        let vary = cors::merge_vary(headers.get("vary").ok().flatten().as_deref());
        headers.set("vary", &vary)?;
        return Ok(resp.with_headers(headers));
    }

    Ok(resp)
}
