//! The document's read tools: whole-tree, one node, and search.
//!
//! Split from `document.rs` at the 800-line cap. The seam is the one the
//! naming contract already draws: everything here is a `get_`/`search_` tool
//! a transport may serve to a viewer, and nothing here stages an op.

use crate::Host;
use crate::tool::{Scope, Tool, ToolError, ToolResult};
use crdt::NodeId;
use serde_json::{Map, Value, json};

/// The read tools this module contributes to the registry beyond the fixed
/// list in `document::all` (which outgrew the 800-line cap).
pub(super) fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "select_same",
        mutates: false,
        scope: Scope::Document,
        description: "Every node on the exemplar's page sharing one trait with it: \
                      fill, stroke, font, component or name. The MCP half of the \
                      context menu's Select same: same definition, answered as ids \
                      for the agent to act on. Compares each node's own classes. \
                      Capped at 200 — `total` beside `count` says when the cap bit.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "node": {
                    "type": "integer",
                    "description": "The exemplar whose trait the scan matches.",
                },
                "criterion": {
                    "type": "string",
                    "enum": ["fill", "stroke", "font", "component", "name"],
                },
                "limit": {
                    "type": "integer",
                    "default": 200,
                    "maximum": 200,
                    "description": "At most this many ids, hard-capped at 200.",
                },
            },
            "required": ["node", "criterion"],
            "additionalProperties": false,
        }),
    }]
}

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

/// Every node on the exemplar's page sharing one trait with it: the MCP
/// half of the context menu's Select same (0046, D-020). The comparison is
/// `doc::select_same`, the same definition the menu resolves through.
///
/// **Ids and names, not subtrees**, like `search_nodes`, and the same
/// documented cap: `total` beside `count` says when the list was truncated.
/// An agent has no selection, so the answer is the ids; what to do with
/// them is the agent's call.
pub(super) fn select_same<H: Host>(host: &H, args: &Value) -> Result<ToolResult, ToolError> {
    use doc::select_same::{Criterion, Facts, signature};

    let exemplar = super::document::node_arg(args, "node")?;
    let doc = host.document();
    super::document::live(doc, exemplar)?;
    let criterion = args
        .get("criterion")
        .and_then(Value::as_str)
        .ok_or(ToolError::MissingParameter {
            parameter: "criterion",
        })
        .and_then(|id| {
            Criterion::from_id(id).ok_or(ToolError::BadParameter {
                parameter: "criterion",
                expected: "fill, stroke, font, component or name",
                got: id.to_owned(),
            })
        })?;
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(200)
        .min(200) as usize;
    let theme = super::theme::document_theme(doc).unwrap_or_default();

    // The node's facts, resolved from its own class string. The editor
    // resolves an instance's classes through the component library before
    // comparing; this tool compares what the node itself carries, which is
    // also what `get_node` shows the agent.
    let facts_signature = |node: NodeId| -> Option<String> {
        let class = doc.get(node, "class").unwrap_or_default();
        let (classes, _) = doc::class::parse(class, &theme);
        let utilities: Vec<String> = classes
            .accepted()
            .iter()
            .map(|c| c.utility.clone())
            .collect();
        let tag = doc.get(node, "tag");
        signature(
            criterion,
            &Facts {
                tag,
                name: doc.get(node, "prop:name"),
                utilities: &utilities,
                is_instance: tag.is_some_and(|tag| super::components::is_component(doc, tag)),
                is_text: tag == Some(doc::jsx::TEXT_TAG),
            },
        )
    };
    let Some(wanted) = facts_signature(exemplar) else {
        return Err(ToolError::BadParameter {
            parameter: "criterion",
            expected: "a criterion the exemplar can answer",
            got: alloc_criterion_refusal(criterion),
        });
    };

    // The exemplar's page: its ancestor directly under the root, so the
    // scan means what the menu means. The exemplar may be that ancestor.
    let mut page = exemplar;
    while let Some((parent, _)) = doc.placement(page) {
        if parent == 0 {
            break;
        }
        page = parent;
    }

    let mut nodes: Vec<NodeId> = Vec::new();
    let mut total = 0usize;
    let mut stack: Vec<NodeId> = doc.children(page);
    stack.reverse();
    while let Some(node) = stack.pop() {
        for child in doc.children(node).into_iter().rev() {
            stack.push(child);
        }
        if facts_signature(node).as_ref() == Some(&wanted) {
            total += 1;
            if nodes.len() < limit {
                nodes.push(node);
            }
        }
    }
    Ok(ToolResult::read(json!({
        "nodes": nodes,
        "count": nodes.len(),
        // `total` beside `count`: a truncated result that looks complete is
        // worse than an error.
        "total": total,
    })))
}

/// Why an exemplar could not answer, spelled for the refusal.
fn alloc_criterion_refusal(criterion: doc::select_same::Criterion) -> String {
    use doc::select_same::Criterion;
    match criterion {
        Criterion::Font => "a node that is not text has no font".to_owned(),
        Criterion::Component => "a node that is not an instance has no component".to_owned(),
        _ => "a node this criterion does not apply to".to_owned(),
    }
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
