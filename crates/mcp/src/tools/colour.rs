//! `replace_colour`: D-32's cross-selection replace, over MCP (D-020).
//!
//! The client lists a selection's colours and rebinds every use in one
//! step; an agent has no viewport, so its equivalent names the root nodes
//! explicitly and shares the exact rewrite (`doc::colour_use::rebind`).
//! One tool, one definition of "a use", both surfaces.

use crdt::{NodeId, Op};
use doc::colour_use::ColourRef;
use serde_json::{Value, json};

use super::document::{finish, live, stamp};
use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::{ToolError, ToolResult};

pub(super) fn replace_colour<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let roots = roots_arg(args)?;
    for root in &roots {
        live(host.document(), *root)?;
    }
    let to = args
        .get("to")
        .and_then(Value::as_str)
        .ok_or(ToolError::MissingParameter { parameter: "to" })?;
    let from = from_arg(args)?;
    let theme = super::theme::document_theme(host.document()).unwrap_or_default();

    // Depth-first over every root's subtree, document order, each node once
    // even when one root contains another.
    let mut seen: Vec<NodeId> = Vec::new();
    let mut stack: Vec<NodeId> = roots.clone();
    stack.reverse();
    let mut diff = Diff::new();
    let mut ops = Vec::new();
    while let Some(node) = stack.pop() {
        if seen.contains(&node) {
            continue;
        }
        seen.push(node);
        for child in host.document().children(node).into_iter().rev() {
            stack.push(child);
        }
        let Some(class) = host.document().get(node, "class") else {
            continue;
        };
        let moved = doc::colour_use::rebind(class, &from, to, &theme);
        if moved == class {
            continue;
        }
        diff.push(Change::SetProperty {
            node,
            key: "class".to_owned(),
            from: Some(class.to_owned()),
            to: moved.clone(),
        });
        ops.push(Op::SetProperty {
            node,
            key: "class".to_owned(),
            value: moved,
            stamp: stamp(host),
        });
    }

    let touched = ops.len();
    finish(host, ops, diff, args, json!({ "nodes": touched }))
}

/// `nodes`: one id or a list of root ids.
fn roots_arg(args: &Value) -> Result<Vec<NodeId>, ToolError> {
    let value = args
        .get("nodes")
        .ok_or(ToolError::MissingParameter { parameter: "nodes" })?;
    let ids: Option<Vec<NodeId>> = match value {
        Value::Number(_) => value.as_u64().map(|id| [id].to_vec()),
        Value::Array(items) => items.iter().map(Value::as_u64).collect(),
        _ => None,
    };
    let ids = ids.ok_or(ToolError::BadParameter {
        parameter: "nodes",
        expected: "a node id or a list of node ids",
        got: value.to_string(),
    })?;
    if ids.is_empty() {
        return Err(ToolError::BadParameter {
            parameter: "nodes",
            expected: "at least one node id",
            got: "[]".to_owned(),
        });
    }
    Ok(ids)
}

/// `from`: `{ "token": "accent" }` for a bound colour, or
/// `{ "value": "#17C964" }` for an arbitrary one, matching the two kinds a
/// class string can carry.
fn from_arg(args: &Value) -> Result<ColourRef, ToolError> {
    let from = args
        .get("from")
        .ok_or(ToolError::MissingParameter { parameter: "from" })?;
    if let Some(token) = from.get("token").and_then(Value::as_str) {
        return Ok(ColourRef {
            token: Some(token.to_string()),
            value: String::new(),
        });
    }
    if let Some(value) = from.get("value").and_then(Value::as_str) {
        return Ok(ColourRef {
            token: None,
            value: value.to_string(),
        });
    }
    Err(ToolError::BadParameter {
        parameter: "from",
        expected: "{\"token\": name} or {\"value\": \"#RRGGBB\"}",
        got: from.to_string(),
    })
}
