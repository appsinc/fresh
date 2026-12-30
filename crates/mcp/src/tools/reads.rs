//! The document's read tools: whole-tree, one node, and search.
//!
//! Split from `document.rs` at the 800-line cap. The seam is the one the
//! naming contract already draws: everything here is a `get_`/`search_` tool
//! a transport may serve to a viewer, and nothing here stages an op.

use crate::Host;
use crate::tool::{ToolError, ToolResult};
use crdt::NodeId;
use serde_json::{Map, Value, json};

pub(super) fn get_document<H: Host>(host: &H) -> Result<ToolResult, ToolError> {
    let doc = host.document();
    let nodes: Vec<Value> = doc
        .nodes()
        .into_iter()
        .filter(|n| !doc.is_removed(*n))
        .map(|n| node_json(doc, n))
        .collect();
    Ok(ToolResult::read(json!({ "nodes": nodes })))
}

pub(super) fn get_node<H: Host>(host: &H, args: &Value) -> Result<ToolResult, ToolError> {
    let node = super::document::node_arg(args, "node")?;
    let doc = host.document();
    super::document::live(doc, node)?;
    Ok(ToolResult::read(node_json(doc, node)))
}

/// The node's subtree as JSX source, bare (D-37).
///
/// What the client's "Copy as JSX" copies, through the same printer: an
/// agent reading a subtree as source and a person copying it get the same
/// bytes (D-020). Source text, not a tree — the agent that wants structure
/// has `get_node`; this one exists for the agent about to write code.
pub(super) fn get_jsx<H: Host>(host: &H, args: &Value) -> Result<ToolResult, ToolError> {
    let node = super::document::node_arg(args, "node")?;
    let doc = host.document();
    super::document::live(doc, node)?;
    let jsx = doc::jsx::print_element(&super::components::printed(doc, node));
    Ok(ToolResult::read(json!({ "node": node, "jsx": jsx })))
}

/// Find nodes by name or text, the same matching the shell's D-28 runs:
/// case-insensitive substring over `prop:name` and a text node's content.
///
/// **Ids and names, not subtrees** — a tool result is spent from the agent's
/// context, and a list of matches with full styles is a list the agent
/// cannot afford to have asked for.
pub(super) fn search_nodes<H: Host>(host: &H, args: &Value) -> Result<ToolResult, ToolError> {
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .map(str::to_lowercase)
        .filter(|q| !q.trim().is_empty())
        .ok_or(ToolError::BadParameter {
            parameter: "query",
            expected: "a non-empty search term",
            got: "nothing".to_owned(),
        })?;
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(50)
        .min(50) as usize;

    let doc = host.document();
    let mut matches = Vec::new();
    let mut total = 0usize;
    for node in doc.nodes() {
        if doc.is_removed(node) {
            continue;
        }
        let name = doc.get(node, "prop:name").unwrap_or_default();
        let text = doc.get(node, "text").unwrap_or_default();
        let hit = name.to_lowercase().contains(&query) || text.to_lowercase().contains(&query);
        if !hit {
            continue;
        }
        total += 1;
        if matches.len() < limit {
            matches.push(json!({
                "node": node,
                "name": name,
                "tag": doc.get(node, "tag").unwrap_or_default(),
            }));
        }
    }
    Ok(ToolResult::read(json!({
        "matches": matches,
        "count": matches.len(),
        // `total` beside `count`: the Paper trap table's lesson, a truncated
        // result that looks complete is worse than an error.
        "total": total,
    })))
}

fn node_json(doc: &crdt::Document, node: NodeId) -> Value {
    let properties: Map<String, Value> = doc
        .properties(node)
        .into_iter()
        .map(|(k, v)| (k, Value::String(v)))
        .collect();
    json!({
        "id": node,
        "parent": doc.placement(node).map(|(parent, _)| parent),
        "properties": properties,
        "children": doc.children(node),
    })
}
