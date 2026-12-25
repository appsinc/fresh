//! What an editor and a Durable Object say to each other.
//!
//! The ops themselves are `crates/crdt`'s (D-035) and this crate never invents
//! one — it is the encoding, and only the encoding. Keeping it separate from
//! both the CRDT and the Worker is what lets the same wire format be used by
//! `apps/desktop` over a local socket and by `apps/api` over a WebSocket,
//! which is the same reasoning that makes the MCP surface identical in both
//! places (D-020).
//!
//! JSON rather than something compact, for now and on purpose: the first thing
//! that goes wrong in a sync protocol is a disagreement nobody can read. A
//! binary encoding is a measurement away, not a guess away, and
//! `0008-collaboration.md` has the budget to decide it against.
//!
//! **Every op carries its actor from the connection, never from the message.**
//! A client that could name its own actor could forge another editor's writes
//! and win a last-writer-wins tie-break on purpose.

#![forbid(unsafe_code)]

use crdt::{FracIndex, NodeId, Op, Stamp};
use serde::{Deserialize, Serialize};

/// A message from an editor to the room.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ClientMessage {
    /// Apply these ops. The actor is **ignored if present** and replaced with
    /// the connection's own.
    Ops { ops: Vec<WireOp> },
    /// Everything the room has, for a client that just joined.
    Sync,
    /// A JSON-RPC frame for the MCP server, carried verbatim.
    ///
    /// Opaque on purpose: the wire format must not learn the tool surface, or
    /// adding a tool would mean changing the protocol both transports speak.
    #[serde(rename_all = "camelCase")]
    Mcp { request: String },
}

/// A message from the room to an editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ServerMessage {
    /// Ops accepted and broadcast, with the actor the server assigned.
    Ops { ops: Vec<WireOp> },
    /// The full state, in response to `Sync`.
    Snapshot { ops: Vec<WireOp> },
    /// The message could not be read. Carries why, because a sync bug that
    /// says only "error" costs a day.
    Error { reason: String },
    /// The MCP server's reply, carried verbatim.
    #[serde(rename_all = "camelCase")]
    Mcp { response: String },
}

/// One op on the wire.
///
/// A flat shape rather than `crdt::Op`'s enum, so a malformed message fails
/// at a field rather than at a variant tag — the error names what was wrong.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireOp {
    pub kind: WireKind,
    pub node: NodeId,
    pub lamport: u64,
    /// Filled by the server. A value sent by a client is discarded.
    #[serde(default)]
    pub actor: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<NodeId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WireKind {
    SetProperty,
    InsertNode,
    RemoveNode,
    MoveNode,
}

/// Why a wire op could not become a `crdt::Op`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireError {
    pub field: &'static str,
    pub kind: WireKind,
}

impl core::fmt::Display for WireError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{:?} needs `{}`", self.kind, self.field)
    }
}

impl std::error::Error for WireError {}

impl WireOp {
    /// Turn this into a real op, with `actor` forced to the connection's.
    ///
    /// # Errors
    /// [`WireError`] naming the missing field.
    pub fn into_op(self, actor: u32) -> Result<Op, WireError> {
        let stamp = Stamp::new(self.lamport, actor);
        let missing = |field| WireError {
            field,
            kind: self.kind,
        };

        Ok(match self.kind {
            WireKind::SetProperty => Op::SetProperty {
                node: self.node,
                key: self.key.ok_or_else(|| missing("key"))?,
                value: self.value.ok_or_else(|| missing("value"))?,
                stamp,
            },
            WireKind::InsertNode => Op::InsertNode {
                node: self.node,
                parent: self.parent.ok_or_else(|| missing("parent"))?,
                index: parse_index(self.index.as_deref()).ok_or_else(|| missing("index"))?,
                stamp,
            },
            WireKind::RemoveNode => Op::RemoveNode {
                node: self.node,
                stamp,
            },
            WireKind::MoveNode => Op::MoveNode {
                node: self.node,
                parent: self.parent.ok_or_else(|| missing("parent"))?,
                index: parse_index(self.index.as_deref()).ok_or_else(|| missing("index"))?,
                stamp,
            },
        })
    }

    /// The wire form of an op the server is broadcasting.
    #[must_use]
    pub fn of(op: &Op) -> Self {
        let stamp = op.stamp();
        let base = |kind| Self {
            kind,
            node: 0,
            lamport: stamp.lamport,
            actor: stamp.actor,
            key: None,
            value: None,
            parent: None,
            index: None,
        };
        match op {
            Op::SetProperty {
                node, key, value, ..
            } => Self {
                node: *node,
                key: Some(key.clone()),
                value: Some(value.clone()),
                ..base(WireKind::SetProperty)
            },
            Op::InsertNode {
                node,
                parent,
                index,
                ..
            } => Self {
                node: *node,
                parent: Some(*parent),
                index: Some(index.as_str().to_owned()),
                ..base(WireKind::InsertNode)
            },
            Op::RemoveNode { node, .. } => Self {
                node: *node,
                ..base(WireKind::RemoveNode)
            },
            Op::MoveNode {
                node,
                parent,
                index,
                ..
            } => Self {
                node: *node,
                parent: Some(*parent),
                index: Some(index.as_str().to_owned()),
                ..base(WireKind::MoveNode)
            },
        }
    }
}

/// An absent, empty or malformed index is a malformed op rather than a
/// default. A default would silently put a node somewhere nobody asked for,
/// and `FracIndex::from_wire` refuses anything it could not have produced.
fn parse_index(raw: Option<&str>) -> Option<FracIndex> {
    let text = raw?;
    if text.is_empty() {
        return None;
    }
    FracIndex::from_wire(text)
}

#[cfg(test)]
mod tests {
    use super::{ClientMessage, ServerMessage, WireKind, WireOp};
    use crdt::{Document, FracIndex, Op, Stamp};

    fn set(node: u64, key: &str, value: &str, lamport: u64) -> WireOp {
        WireOp {
            kind: WireKind::SetProperty,
            node,
            lamport,
            actor: 999,
            key: Some(key.to_owned()),
            value: Some(value.to_owned()),
            parent: None,
            index: None,
        }
    }

    #[test]
    fn the_server_assigns_the_actor_and_the_client_cannot() {
        // A client naming its own actor could forge another editor's writes
        // and win a tie-break on purpose.
        let op = set(1, "fill", "#f00", 5).into_op(7).expect("valid");
        assert_eq!(
            op.stamp(),
            Stamp::new(5, 7),
            "the 999 the client sent is discarded"
        );
    }

    #[test]
    fn a_missing_field_names_itself() {
        let mut op = set(1, "fill", "#f00", 1);
        op.value = None;
        let err = op.into_op(1).expect_err("value is required");
        assert_eq!(err.field, "value");
        // The message has to be readable at 3am during a sync bug.
        assert!(err.to_string().contains("value"));
    }

    #[test]
    fn an_insert_without_a_parent_is_refused_rather_than_rooted() {
        let op = WireOp {
            kind: WireKind::InsertNode,
            node: 2,
            lamport: 1,
            actor: 0,
            key: None,
            value: None,
            parent: None,
            index: Some("m".to_owned()),
        };
        assert_eq!(op.into_op(1).expect_err("parent required").field, "parent");
    }

    #[test]
    fn an_empty_index_is_malformed_not_a_default() {
        let op = WireOp {
            kind: WireKind::InsertNode,
            node: 2,
            lamport: 1,
            actor: 0,
            key: None,
            value: None,
            parent: Some(0),
            index: Some(String::new()),
        };
        // Defaulting would put the node somewhere nobody asked for.
        assert_eq!(op.into_op(1).expect_err("index required").field, "index");
    }

    #[test]
    fn ops_round_trip_through_the_wire() {
        let ops = vec![
            Op::SetProperty {
                node: 1,
                key: "fill".to_owned(),
                value: "#f00".to_owned(),
                stamp: Stamp::new(3, 2),
            },
            Op::InsertNode {
                node: 2,
                parent: 1,
                index: FracIndex::middle(),
                stamp: Stamp::new(4, 2),
            },
            Op::RemoveNode {
                node: 3,
                stamp: Stamp::new(5, 2),
            },
            Op::MoveNode {
                node: 2,
                parent: 0,
                index: FracIndex::middle(),
                stamp: Stamp::new(6, 2),
            },
        ];
        for op in &ops {
            let back = WireOp::of(op).into_op(2).expect("round trips");
            assert_eq!(&back, op, "the wire form must not lose anything");
        }
    }

    #[test]
    fn messages_round_trip_through_json() {
        let message = ClientMessage::Ops {
            ops: vec![set(1, "k", "v", 1)],
        };
        let text = serde_json::to_string(&message).expect("serialises");
        assert_eq!(
            serde_json::from_str::<ClientMessage>(&text).expect("parses"),
            message
        );

        let sync = serde_json::to_string(&ClientMessage::Sync).expect("serialises");
        assert_eq!(
            serde_json::from_str::<ClientMessage>(&sync).expect("parses"),
            ClientMessage::Sync
        );

        let err = ServerMessage::Error {
            reason: "nope".to_owned(),
        };
        let text = serde_json::to_string(&err).expect("serialises");
        assert_eq!(
            serde_json::from_str::<ServerMessage>(&text).expect("parses"),
            err
        );
    }

    #[test]
    fn a_wire_op_applied_to_a_document_does_what_it_says() {
        let mut doc = Document::new();
        let op = set(1, "fill", "#0f0", 1).into_op(1).expect("valid");
        doc.apply(&op);
        assert_eq!(doc.get(1, "fill"), Some("#0f0"));
    }

    #[test]
    fn two_actors_resolve_a_tie_the_same_way_on_both_sides() {
        // The property D-035 exists for, exercised through the wire rather
        // than through the crate's own API.
        let mut a = Document::new();
        let mut b = Document::new();
        let lo = set(1, "fill", "#aaa", 9).into_op(1).expect("valid");
        let hi = set(1, "fill", "#bbb", 9).into_op(2).expect("valid");

        a.apply(&lo);
        a.apply(&hi);
        b.apply(&hi);
        b.apply(&lo);

        assert_eq!(a.get(1, "fill"), b.get(1, "fill"));
        assert_eq!(
            a.get(1, "fill"),
            Some("#bbb"),
            "higher actor wins an equal lamport"
        );
    }
}
