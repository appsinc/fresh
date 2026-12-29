//! The workspace's live channel: one Durable Object per workspace, holding
//! every open dashboard in it (D-098).
//!
//! # What was wrong
//!
//! The document has been real-time since D-071. The dashboard never was. It
//! fetched on sign-in, after opening a file, and when somebody pressed `⌘R`
//! — so a teammate's rename, a new project, an accepted invitation or a
//! subscription that just went active were all invisible until you thought to
//! refresh. On a tool whose whole premise is working together, the screen you
//! spend the most time on was the one that lied.
//!
//! # It broadcasts that something changed, not what
//!
//! A message here is `{"kind":"files"}` and nothing else. The client refetches
//! that slice.
//!
//! The alternative was a full event per mutation, applied to the client's copy
//! without a round trip. It is faster on paper and it is the wrong trade here.
//! Applying an event means re-implementing every mutation's semantics on the
//! client, and the two implementations drift: the bug is a list that is subtly
//! wrong and stays wrong until a refresh nobody knows to do, which is the
//! failure we are fixing. A refetch cannot drift, reuses the fold that already
//! handles "new snapshot plus my pending changes" (D-093), and costs one
//! request of about 100ms.
//!
//! At dashboard scale nobody can tell those apart. On a document — thousands
//! of ops a minute, each tiny — the arithmetic reverses, which is why that
//! half is a CRDT and this half is a doorbell.
//!
//! # Hibernation, and why the room holds nothing
//!
//! The room keeps no state at all: no roster, no history, no last-change. It
//! is a fan-out point, so it can sleep with sockets open and wake only to
//! forward. Anything it remembered would have to survive hibernation and
//! would be a second copy of what Postgres already knows.

// The glob, as `doc_room.rs` does: `#[durable_object]` expands to code that
// names `wasm_bindgen` and several worker types the macro does not import.
use worker::*;

// **The wire types live in `crates/docwire`**, with the document's, so the
// Worker and the desktop have one definition between them rather than two
// that drift. The test that pins the exact bytes is there too.
pub(crate) use docwire::{Slice as Kind, WorkspaceMessage as Change};

// `worker`'s macro generates code that trips this lint, as it does for
// `DocRoom`; the lint cannot be satisfied here.
#[allow(missing_debug_implementations)]
#[durable_object]
pub struct WorkspaceRoom {
    state: State,
    _env: Env,
}

impl DurableObject for WorkspaceRoom {
    fn new(state: State, env: Env) -> Self {
        Self { state, _env: env }
    }

    async fn fetch(&self, mut req: Request) -> Result<Response> {
        // Authorized by `apps/api` before it reaches here, exactly as
        // `DocRoom` is: a Durable Object has no public route of its own, so
        // the only caller is a Worker that already checked.
        if req.path().ends_with("/changed") {
            let change: Change = req.json().await?;
            self.broadcast(&change);
            return Response::empty();
        }

        let pair = WebSocketPair::new()?;
        // Hibernation: the room sleeps while the sockets stay open, which is
        // most of the time. A dashboard somebody left open overnight costs
        // nothing until a colleague touches something.
        self.state.accept_web_socket(&pair.server);
        Response::from_websocket(pair.client)
    }

    /// **The client is not expected to say anything.**
    ///
    /// Kept rather than left to the default so that a frame which does arrive
    /// is answered: a ping from a keep-alive gets a pong-shaped reply, and
    /// anything else is ignored quietly rather than closing a socket somebody
    /// is relying on for notifications.
    async fn websocket_message(
        &self,
        ws: WebSocket,
        message: WebSocketIncomingMessage,
    ) -> Result<()> {
        if let WebSocketIncomingMessage::String(text) = message
            && text == "ping"
        {
            let _ = ws.send_with_str("pong");
        }
        Ok(())
    }

    async fn websocket_close(
        &self,
        _ws: WebSocket,
        _code: usize,
        _reason: String,
        _clean: bool,
    ) -> Result<()> {
        Ok(())
    }
}

impl WorkspaceRoom {
    /// Tell every open dashboard in this workspace.
    ///
    /// **A dead socket is dropped, not reported.** A client that has gone
    /// away is the normal end of a session, and failing the whole broadcast
    /// because one laptop closed its lid would mean the colleague still
    /// looking at the screen never hears about the change.
    fn broadcast(&self, change: &Change) {
        let Ok(text) = serde_json::to_string(change) else {
            return;
        };
        for socket in self.state.get_websockets() {
            let _ = socket.send_with_str(&text);
        }
    }
}
