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

use std::collections::BTreeMap;

use crdt::{Document, NodeId, Op};
use docwire::{ClientMessage, ServerMessage, WireOp};
use mcp::{Host as McpHost, LogHost, Server as McpServer};
use worker::*;

/// One top-level frame in a shared document, with its trusted CRDT node-id map.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ShareFrame {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) source: String,
    pub(crate) ids: BTreeMap<String, u64>,
}

/// The share payload the Durable Object builds for `apps/site`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct SharePayload {
    pub(crate) source: String,
    pub(crate) frames: Vec<ShareFrame>,
}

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
        // replay the MCP path does, through the file's own printer - so a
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

        // Full share payload: legacy `source` plus per-frame JSX and trusted
        // structural-path -> NodeId maps for multi-frame Play mode (0048).
        if req.path().ends_with("/share") {
            let log = self.load_log().await?;
            let ops: Vec<Op> = log
                .iter()
                .filter_map(|w| w.clone().into_op(w.actor).ok())
                .collect();
            let host = LogHost::replay(&ops, actor);
            let payload = share_payload(McpHost::document(&host));
            return Response::from_json(&payload);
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

/// Build the public share payload: legacy `source` plus every top-level frame
/// with its trusted structural-path -> `NodeId` map.
pub(crate) fn share_payload(doc: &Document) -> SharePayload {
    let source = mcp::file_source(doc);
    let frames = share_frame_roots(doc)
        .into_iter()
        .map(|frame_id| build_share_frame(doc, frame_id))
        .collect();
    SharePayload { source, frames }
}

fn share_frame_roots(doc: &Document) -> Vec<NodeId> {
    let is_skipped = |id: NodeId| {
        matches!(
            doc.get(id, "tag"),
            Some("#theme" | "#component" | "#text" | "#page")
        )
    };
    let root_children: Vec<NodeId> = doc
        .children(0)
        .into_iter()
        .filter(|id| !doc.is_removed(*id))
        .collect();
    let pages: Vec<NodeId> = root_children
        .iter()
        .copied()
        .filter(|id| doc.get(*id, "tag") == Some("#page"))
        .collect();
    if pages.is_empty() {
        return root_children
            .into_iter()
            .filter(|id| !is_skipped(*id))
            .collect();
    }
    let mut frames = Vec::new();
    for page in pages {
        for child in doc.children(page) {
            if !doc.is_removed(child) && !is_skipped(child) {
                frames.push(child);
            }
        }
    }
    frames
}

fn build_share_frame(doc: &Document, frame_id: NodeId) -> ShareFrame {
    let name = doc
        .get(frame_id, "prop:name")
        .map(doc::jsx::unquote)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Frame".to_owned());

    let mut ids = BTreeMap::new();
    let mut trail = Vec::new();
    let mut root = print_node_with_ids(doc, frame_id, &mut trail, &mut ids);
    if root.tag() == "#page" {
        root.set("tag", "div");
    }

    let source = doc::jsx::print_frame(&doc::jsx::Tree {
        name: "Frame".to_owned(),
        props: doc::jsx::Props::default(),
        cva: BTreeMap::new(),
        root,
    });

    ShareFrame {
        id: frame_id,
        name,
        source,
        ids,
    }
}

fn print_node_with_ids(
    doc: &Document,
    node_id: NodeId,
    trail: &mut Vec<usize>,
    ids: &mut BTreeMap<String, u64>,
) -> doc::jsx::Node {
    let path = if trail.is_empty() {
        String::from("root")
    } else {
        trail
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(".")
    };
    ids.insert(path, node_id);

    let mut out = doc::jsx::Node::element("div");
    for (key, value) in doc.properties(node_id) {
        if key == "prop:name" {
            continue;
        }
        if key.starts_with("prop:") && value.is_empty() {
            continue;
        }
        out.set(&key, &value);
    }

    if doc.get(node_id, "svg").is_some() {
        return out;
    }

    // Match `doc::jsx::print_frame` + `doc::jsx::parse_frame` child order so
    // structural paths stay aligned after parsing on `apps/site`:
    // named slot children print as sorted JSX attributes and parse ahead of
    // body children; empty unbound `#text` nodes collapse out during parsing.
    let mut slots: Vec<(String, NodeId)> = Vec::new();
    let mut body: Vec<NodeId> = Vec::new();
    for child in doc.children(node_id) {
        if doc.is_removed(child) {
            continue;
        }
        let props = doc.properties(child);
        if let Some(slot_name) = props
            .iter()
            .find_map(|(k, _)| k.strip_prefix("slot:").map(ToOwned::to_owned))
        {
            slots.push((slot_name, child));
        } else {
            let is_empty_unbound_text = doc.get(child, "tag") == Some("#text")
                && !props.iter().any(|(k, _)| k.starts_with("bind:"))
                && doc.get(child, "text").is_none_or(|t| t.trim().is_empty());
            if !is_empty_unbound_text {
                body.push(child);
            }
        }
    }
    slots.sort_by(|a, b| a.0.cmp(&b.0));

    let mut idx = 0usize;
    for (_, child) in slots {
        trail.push(idx);
        out.push(print_node_with_ids(doc, child, trail, ids));
        trail.pop();
        idx += 1;
    }
    for child in body {
        trail.push(idx);
        out.push(print_node_with_ids(doc, child, trail, ids));
        trail.pop();
        idx += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crdt::{FracIndex, Stamp};

    fn insert(doc: &mut Document, node: NodeId, parent: NodeId, order: u8, lamport: u64) {
        let index = FracIndex::from_wire(&format!("{order:02x}")).expect("valid frac index");
        doc.apply(&Op::InsertNode {
            node,
            parent,
            index,
            stamp: Stamp::new(lamport, 1),
        });
    }

    fn prop(doc: &mut Document, node: NodeId, key: &str, value: &str, lamport: u64) {
        doc.apply(&Op::SetProperty {
            node,
            key: key.to_owned(),
            value: value.to_owned(),
            stamp: Stamp::new(lamport, 1),
        });
    }

    #[test]
    fn share_payload_exports_multi_frame_sources_and_trusted_ids() {
        let mut doc = Document::new();
        insert(&mut doc, 1, 0, 1, 1);
        prop(&mut doc, 1, "tag", "#page", 2);

        // Frame A (id = 2) with button (id = 3) navigating to Frame B (id = 5).
        insert(&mut doc, 2, 1, 1, 3);
        prop(&mut doc, 2, "tag", "section", 4);
        prop(&mut doc, 2, "prop:name", "Home", 5);
        insert(&mut doc, 3, 2, 1, 6);
        prop(&mut doc, 3, "tag", "button", 7);
        prop(
            &mut doc,
            3,
            "prop:interactions",
            "\"trigger:click action:navigate:5\"",
            8,
        );
        insert(&mut doc, 4, 3, 1, 9);
        prop(&mut doc, 4, "tag", "#text", 10);
        prop(&mut doc, 4, "text", "Next", 11);

        // Frame B (id = 5) with heading (id = 6).
        insert(&mut doc, 5, 1, 2, 12);
        prop(&mut doc, 5, "tag", "section", 13);
        prop(&mut doc, 5, "prop:name", "Details", 14);
        insert(&mut doc, 6, 5, 1, 15);
        prop(&mut doc, 6, "tag", "h1", 16);
        insert(&mut doc, 7, 6, 1, 17);
        prop(&mut doc, 7, "tag", "#text", 18);
        prop(&mut doc, 7, "text", "Screen B", 19);

        let payload = share_payload(&doc);
        assert!(payload.source.contains("export default function Frame"));
        assert_eq!(payload.frames.len(), 2);

        let a = &payload.frames[0];
        assert_eq!(a.id, 2);
        assert_eq!(a.name, "Home");
        assert_eq!(a.ids.get("root"), Some(&2));
        assert_eq!(a.ids.get("0"), Some(&3));
        assert_eq!(a.ids.get("0.0"), Some(&4));
        assert!(
            a.source
                .contains("data-interactions=\"trigger:click action:navigate:5\""),
            "{}",
            a.source
        );
        let parsed_a = doc::jsx::parse_frame(&a.source, "Frame").expect("frame A parses");
        assert_eq!(parsed_a.root.children().len(), 1);
        assert_eq!(parsed_a.root.children()[0].tag(), "button");

        let b = &payload.frames[1];
        assert_eq!(b.id, 5);
        assert_eq!(b.name, "Details");
        assert_eq!(b.ids.get("root"), Some(&5));
        assert_eq!(b.ids.get("0"), Some(&6));
        assert_eq!(b.ids.get("0.0"), Some(&7));
        let parsed_b = doc::jsx::parse_frame(&b.source, "Frame").expect("frame B parses");
        assert_eq!(parsed_b.root.children().len(), 1);
        assert_eq!(parsed_b.root.children()[0].tag(), "h1");
    }

    #[test]
    fn cleared_empty_props_do_not_break_printed_frame_jsx() {
        let mut doc = Document::new();
        insert(&mut doc, 2, 0, 1, 1);
        prop(&mut doc, 2, "tag", "div", 2);
        prop(&mut doc, 2, "prop:interactions", "", 3);
        prop(&mut doc, 2, "prop:fixed", "", 4);

        let payload = share_payload(&doc);
        assert_eq!(payload.frames.len(), 1);
        doc::jsx::parse_frame(&payload.frames[0].source, "Frame").expect("parses cleanly");
    }
}
