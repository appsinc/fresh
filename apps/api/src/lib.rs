//! The Rust Worker: documents, Durable Objects, remote MCP, Artifacts.
//!
//! Rust rather than Hono because local MCP is Rust inside `apps/desktop`. If this
//! were TypeScript, the JSX parser, the CRDT ops and roughly forty tools would
//! exist twice, in the two places where a divergence is a silent correctness bug
//! (D-027). The Durable Object compounds it: the live CRDT lives in DO storage,
//! so the DO itself runs `crdt`'s merge logic.
//!
//! **Spike status.** This is `0014-rust-durable-objects-spike`, not the real API.
//! It exists to answer one question: can a Rust Durable Object hold CRDT state in
//! DO storage and serve a WebSocket with hibernation? Everything here is throwaway.

#![forbid(unsafe_code)]

use worker::*;

mod doc_room;
pub use doc_room::DocRoom;

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    Router::new()
        .get("/health", |_, _| Response::ok("ok"))
        // One Durable Object per document (0007-cloudflare.md). The document id
        // is the DO name, so routing is a lookup rather than a decision.
        .on_async("/doc/:id", |req, ctx| async move {
            let Some(id) = ctx.param("id").cloned() else {
                return Response::error("missing document id", 400);
            };
            let stub = ctx
                .durable_object("DOC_ROOM")?
                .id_from_name(&id)?
                .get_stub()?;
            stub.fetch_with_request(req).await
        })
        .run(req, env)
        .await
}
