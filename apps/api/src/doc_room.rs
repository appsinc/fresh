//! One Durable Object per document. Holds the live CRDT and serves editors.
//!
//! The merge is `crates/crdt`'s (D-035) — this object owns persistence,
//! fan-out and actor assignment, and no merge logic of its own. That split is
//! what makes the convergence property suite in `crates/crdt` mean something
//! here: if the DO had its own merge, the suite would be testing a different
//! implementation from the one running.
//!
//! **State is the op log, not the materialised document.** Replaying is cheap
//! at design-file sizes and the log is what a late-joining editor needs
//! anyway; keeping only the materialised form would mean a new client could
//! never be told how the document got there, and a tombstone that is permanent
//! (D-035) has to survive a restart to stay permanent.
//!
//! Each connection gets an actor id, assigned here and never taken from the
//! message. A client that could name its own actor could forge another
//! editor's writes and win a last-writer-wins tie-break on purpose.

use crdt::{Document, Op};
use docwire::{ClientMessage, ServerMessage, WireOp};
use mcp::{Host as McpHost, LogHost, Server as McpServer};
use worker::*;

/// Where the op log lives in DO storage.
const LOG_KEY: &str = "ops";

/// What rides on each socket across hibernation: the actor the room
/// assigned, and the presence the peer last announced — kept here rather
/// than in memory because memory does not survive hibernation, and rather
/// than in storage because presence must never be persisted (D-071).
#[derive(serde::Serialize, serde::Deserialize)]
struct Attachment {
    actor: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    peer: Option<docwire::Peer>,
}
/// The next actor id to hand out.
const ACTOR_KEY: &str = "next-actor";

// worker's State and Env are opaque handles with no Debug, so the workspace
// lint cannot be satisfied here.
#[allow(missing_debug_implementations)]
#[durable_object]
pub struct DocRoom {
    state: State,
    _env: Env,
}

impl DurableObject for DocRoom {
    fn new(state: State, env: Env) -> Self {
        Self { state, _env: env }
    }

    async fn fetch(&self, mut req: Request) -> Result<Response> {
        // The caller is already authorized by `apps/api` before the request
        // reaches here (0033-api.md). The DO trusts the Worker because nothing
        // else can address it — a Durable Object has no public route of its
        // own.
        let actor = self.assign_actor().await?;

        // One MCP call over HTTP, for an agent harness that is not holding a
        // socket open. The same server and the same host as the socket path;
        // only the framing differs.
        if req.path().ends_with("/mcp") {
            let body = req.text().await?;
            let reply = self.mcp_once(actor, &body).await?;
            return Response::from_bytes(reply.into_bytes());
        }

        // The document as JSX source, for the share page (D-51). The same
        // replay the MCP path does, through the file's own printer — so a
        // public page shows byte-for-byte what a commit would write.
        if req.path().ends_with("/source") {
            let log = self.load_log().await?;
            let ops: Vec<Op> = log
                .iter()
                .filter_map(|w| w.clone().into_op(w.actor).ok())
                .collect();
            let host = LogHost::replay(&ops, actor);
            let source = mcp::file_source(McpHost::document(&host));
            return Response::from_bytes(source.into_bytes());
        }

        let pair = WebSocketPair::new()?;
        let server = pair.server;

        // Hibernation: the DO sleeps while the socket stays open, so an idle
        // file costs nothing but resumes instantly (0007-cloudflare.md). The
        // actor is attached to the socket rather than held in memory, because
        // memory does not survive hibernation and the actor must.
        self.state.accept_web_socket(&server);
        server.serialize_attachment(Attachment { actor, peer: None })?;

        let _ = req;
        Response::from_websocket(pair.client)
    }

    async fn websocket_message(
        &self,
        ws: WebSocket,
        message: WebSocketIncomingMessage,
    ) -> Result<()> {
        let WebSocketIncomingMessage::String(text) = message else {
            // Binary frames are not part of the protocol yet. Saying so beats
            // ignoring them, which reads as a dropped message.
            return send(
                &ws,
                &ServerMessage::Error {
                    reason: "expected a text frame".to_owned(),
                },
            );
        };

        // Sockets opened before this deploy carry a bare actor id; reading
        // them as the old shape instead of dropping them to actor 0 is what
        // lets a deploy land under an open editor without corrupting its
        // writes' attribution.
        let attachment: Attachment = ws
            .deserialize_attachment::<Attachment>()
            .ok()
            .flatten()
            .or_else(|| {
                ws.deserialize_attachment::<u32>()
                    .ok()
                    .flatten()
                    .map(|actor| Attachment { actor, peer: None })
            })
            .unwrap_or(Attachment {
                actor: 0,
                peer: None,
            });
        let actor = attachment.actor;

        let incoming: ClientMessage = match serde_json::from_str(&text) {
            Ok(message) => message,
            Err(e) => {
                return send(
                    &ws,
                    &ServerMessage::Error {
                        reason: e.to_string(),
                    },
                );
            }
        };

        match incoming {
            ClientMessage::Mcp { request } => self.mcp(&ws, actor, &request).await,
            ClientMessage::Sync => {
                let log = self.load_log().await?;
                send(&ws, &ServerMessage::Snapshot { ops: log })?;
                // The document, then who is already in it — the same order
                // `sync::Room` answers in. A newcomer that learned about
                // peers only when they next moved would open to an empty
                // room that filled in as people happened to twitch.
                for other in self.state.get_websockets() {
                    let Ok(Some(theirs)) = other.deserialize_attachment::<Attachment>() else {
                        continue;
                    };
                    if theirs.actor == actor {
                        continue;
                    }
                    if let Some(peer) = theirs.peer {
                        send(&ws, &ServerMessage::Presence { peer })?;
                    }
                }
                Ok(())
            }
            ClientMessage::Ops { ops } => self.apply(&ws, actor, ops).await,
            // **Presence is not implemented here yet, deliberately.**
            //
            // `crates/docwire` gained presence and `sync::Room` implements it
            // (D-071), so live cursors work against the development room and
            // not against this one. This arm exists because `ClientMessage` is
            // matched exhaustively — which is how the three call sites that
            // *did* need handling were found — and `apps/api` belongs to
            // another track, so the feature is theirs to write, not path C's
            // to take.
            //
            // **Nothing reaches `LOG_KEY` from here, and nothing ever
            // should** (D-071): presence is ephemeral and lossy, so it lives
            // on the socket's attachment — which survives hibernation the way
            // the actor does — and goes to everyone except the sender, who is
            // already drawing their own pointer.
            ClientMessage::Presence {
                name,
                cursor,
                following,
            } => {
                let peer = docwire::Peer {
                    // The connection's actor, never the message's: an editor
                    // that could name its own actor could put another
                    // editor's name and colour on its cursor.
                    actor,
                    name,
                    cursor,
                    following,
                };
                ws.serialize_attachment(Attachment {
                    actor,
                    peer: Some(peer.clone()),
                })?;
                self.tell_others(actor, &ServerMessage::Presence { peer })
            }
        }
    }

    async fn websocket_close(
        &self,
        ws: WebSocket,
        _code: usize,
        _reason: String,
        _clean: bool,
    ) -> Result<()> {
        // The cursor goes at once rather than waiting out the client-side
        // expiry, which is the difference between a tool that feels alive
        // and one that feels laggy. A peer who never announced was never
        // drawn, and telling the room about them would be noise.
        let Ok(Some(attachment)) = ws.deserialize_attachment::<Attachment>() else {
            return Ok(());
        };
        if attachment.peer.is_some() {
            self.tell_others(
                attachment.actor,
                &ServerMessage::PresenceLeft {
                    actor: attachment.actor,
                },
            )?;
        }
        Ok(())
    }
}

impl DocRoom {
    /// Serve one MCP request against this document.
    ///
    /// **The same `mcp::Server` the desktop app runs**, over the same
    /// `LogHost` its suite is tested against. The transport's whole job is to
    /// replay the log, hand the server a host, and persist what it staged —
    /// which is what makes "byte-identical across both transports" (D-020)
    /// structural rather than aspirational.
    async fn mcp(&self, ws: &WebSocket, actor: u32, request: &str) -> Result<()> {
        let reply = self.mcp_once(actor, request).await?;
        if reply.is_empty() {
            return Ok(());
        }
        ws.send_with_str(
            &serde_json::to_string(&ServerMessage::Mcp { response: reply })
                .map_err(|e| Error::RustError(e.to_string()))?,
        )
    }

    /// Run one request and persist whatever it staged.
    ///
    /// Empty string for a notification, which takes no reply.
    async fn mcp_once(&self, actor: u32, request: &str) -> Result<String> {
        let log = self.load_log().await?;
        let ops: Vec<Op> = log
            .iter()
            .filter_map(|w| w.clone().into_op(w.actor).ok())
            .collect();

        let mut server = McpServer::new(LogHost::replay(&ops, actor));
        let Some(reply) = server.handle_text(request) else {
            // A notification. Nothing to answer, and answering would be a
            // protocol error some clients drop the connection over.
            return Ok(String::new());
        };

        // Whatever the tool staged, and nothing if it was a read or a preview.
        let staged = server.host_mut().take_pending();
        if !staged.is_empty() {
            let mut log = self.load_log().await?;
            log.extend(staged.iter().map(WireOp::of));
            self.state.storage().put(LOG_KEY, &log).await?;

            // Other editors learn about an agent's edit exactly as they learn
            // about a person's. MCP is not a privileged path around the CRDT,
            // and it is not a silent one either.
            let broadcast = serde_json::to_string(&ServerMessage::Ops {
                ops: staged.iter().map(WireOp::of).collect(),
            })
            .map_err(|e| Error::RustError(e.to_string()))?;
            for peer in self.state.get_websockets() {
                let _ = peer.send_with_str(&broadcast);
            }
        }

        Ok(reply)
    }

    /// Validate, apply, persist, broadcast — in that order.
    ///
    /// Persisting before broadcasting matters: an editor told its op was
    /// accepted, by a room that then forgets it, has a document nobody else
    /// will ever agree with.
    async fn apply(&self, ws: &WebSocket, actor: u32, wire: Vec<WireOp>) -> Result<()> {
        let mut accepted: Vec<WireOp> = Vec::with_capacity(wire.len());
        let mut ops: Vec<Op> = Vec::with_capacity(wire.len());

        for op in wire {
            // The actor comes from the connection, never from the message.
            match op.into_op(actor) {
                Ok(op) => {
                    accepted.push(WireOp::of(&op));
                    ops.push(op);
                }
                Err(e) => {
                    // One bad op rejects the batch rather than applying half
                    // of it: a partially applied batch is a document state no
                    // client asked for and none can reproduce.
                    return send(
                        &ws.clone(),
                        &ServerMessage::Error {
                            reason: e.to_string(),
                        },
                    );
                }
            }
        }

        if accepted.is_empty() {
            return Ok(());
        }

        let mut log = self.load_log().await?;
        log.extend(accepted.iter().cloned());
        self.state.storage().put(LOG_KEY, &log).await?;

        // Everyone, including the sender: the sender's own op comes back with
        // the actor the server assigned, which is the only way it learns what
        // its stamps actually are.
        let payload = serde_json::to_string(&ServerMessage::Ops { ops: accepted })
            .map_err(|e| Error::RustError(e.to_string()))?;
        for peer in self.state.get_websockets() {
            let _ = peer.send_with_str(&payload);
        }
        Ok(())
    }

    /// Send one message to every socket except `actor`'s own.
    ///
    /// Presence is never echoed: an editor draws every cursor it is told
    /// about, so its own would be a second cursor chasing the real one.
    fn tell_others(&self, actor: u32, message: &ServerMessage) -> Result<()> {
        let payload =
            serde_json::to_string(message).map_err(|e| Error::RustError(e.to_string()))?;
        for peer in self.state.get_websockets() {
            let theirs = peer
                .deserialize_attachment::<Attachment>()
                .ok()
                .flatten()
                .map_or(0, |a| a.actor);
            if theirs != actor {
                let _ = peer.send_with_str(&payload);
            }
        }
        Ok(())
    }

    /// The op log, oldest first.
    async fn load_log(&self) -> Result<Vec<WireOp>> {
        Ok(self
            .state
            .storage()
            .get(LOG_KEY)
            .await
            .ok()
            .flatten()
            .unwrap_or_default())
    }

    /// A fresh actor id for a connection, persisted so two live connections
    /// never share one across a hibernation.
    async fn assign_actor(&self) -> Result<u32> {
        let next: u32 = self
            .state
            .storage()
            .get(ACTOR_KEY)
            .await
            .ok()
            .flatten()
            .unwrap_or(1);
        self.state
            .storage()
            .put(ACTOR_KEY, next.saturating_add(1))
            .await?;
        Ok(next)
    }

    /// The document as the room currently sees it, by replaying the log.
    ///
    /// Used by the tests and by anything that needs materialised state; the
    /// socket protocol ships ops rather than documents.
    #[allow(dead_code)]
    async fn document(&self) -> Result<Document> {
        let mut doc = Document::new();
        for wire in self.load_log().await? {
            // Already validated on the way in, so a failure here is a storage
            // corruption rather than a client error, and skipping is the only
            // sane response.
            if let Ok(op) = wire.clone().into_op(wire.actor) {
                doc.apply(&op);
            }
        }
        Ok(doc)
    }
}

fn send(ws: &WebSocket, message: &ServerMessage) -> Result<()> {
    let text = serde_json::to_string(message).map_err(|e| Error::RustError(e.to_string()))?;
    ws.send_with_str(text)
}
