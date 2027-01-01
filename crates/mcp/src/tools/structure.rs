//! Copying and grouping: the tools that rearrange the tree.
//!
//! Split from `document.rs` at the 800-line cap. What these share is that
//! neither is a property change: both emit a batch of inserts and moves whose
//! ids are minted here rather than read back, because the ops are not applied
//! until the end and asking the document for the next id would return the same
//! one every time.

use serde_json::{Value, json};

use super::document::{append_index, finish, live, next_node_id, node_arg, stamp};
use crate::diff::{Change, Diff};
use crate::{Host, ToolError, ToolResult};
use crdt::{NodeId, Op};

/// Copy a node and its subtree, next to the original.
///
/// **Deep, because a shallow copy is not a duplicate.** Copying one node and
/// leaving its children behind produces an empty box where the person expected
/// the thing they were looking at.
pub(super) fn duplicate_node<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    live(host.document(), node)?;
    let parent = parent_of(host.document(), node).ok_or(ToolError::BadParameter {
        parameter: "node",
        expected: "a node with a parent",
        got: node.to_string(),
    })?;

    let mut diff = Diff::new();
    let mut ops = Vec::new();
    let mut next = next_node_id(host.document());
    let copy = next;
    copy_subtree(host, node, parent, &mut next, &mut diff, &mut ops);

    finish(
        host,
        ops,
        diff,
        args,
        json!({ "node": copy, "nodes": next - copy }),
    )
}

/// Emit the ops that recreate `node` and everything under it beneath `parent`.
///
/// **Ids are minted here rather than read back**, because the ops are not
/// applied until `finish`: asking the document for the next id after each
/// insert would return the same id every time.
fn copy_subtree<H: Host>(
    host: &mut H,
    node: NodeId,
    parent: NodeId,
    next: &mut NodeId,
    diff: &mut Diff,
    ops: &mut Vec<Op>,
) {
    let copy = *next;
    *next += 1;
    diff.push(Change::CreateNode { node: copy, parent });
    ops.push(Op::InsertNode {
        node: copy,
        parent,
        index: append_index(host.document(), parent),
        stamp: stamp(host),
    });
    for (key, value) in host.document().properties(node) {
        diff.push(Change::SetProperty {
            node: copy,
            key: key.clone(),
            from: None,
            to: value.clone(),
        });
        ops.push(Op::SetProperty {
            node: copy,
            key,
            value,
            stamp: stamp(host),
        });
    }
    for child in host.document().children(node) {
        copy_subtree(host, child, copy, next, diff, ops);
    }
}

/// Wrap sibling nodes in a new frame.
pub(super) fn group_nodes<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let listed = args
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or(ToolError::BadParameter {
            parameter: "nodes",
            expected: "an array of node ids",
            got: "nothing".to_owned(),
        })?;
    let mut nodes: Vec<NodeId> = Vec::with_capacity(listed.len());
    for value in listed {
        let node = value.as_u64().ok_or(ToolError::BadParameter {
            parameter: "nodes",
            expected: "node ids",
            got: value.to_string(),
        })?;
        live(host.document(), node)?;
        nodes.push(node);
    }
    if nodes.len() < 2 {
        return Err(ToolError::BadParameter {
            parameter: "nodes",
            expected: "at least two nodes",
            got: nodes.len().to_string(),
        });
    }

    let parent = parent_of(host.document(), nodes[0]).ok_or(ToolError::BadParameter {
        parameter: "nodes",
        expected: "nodes with a parent",
        got: nodes[0].to_string(),
    })?;
    if nodes
        .iter()
        .any(|n| parent_of(host.document(), *n) != Some(parent))
    {
        return Err(ToolError::BadParameter {
            parameter: "nodes",
            expected: "siblings, which share one parent",
            got: "nodes from different parents".to_owned(),
        });
    }

    // Document order, not the order they were listed in: the group has to
    // preserve how the children were arranged.
    let order = host.document().children(parent);
    nodes.sort_by_key(|n| order.iter().position(|c| c == n).unwrap_or(usize::MAX));

    let group = next_node_id(host.document());
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Group")
        .to_owned();
    let mut diff = Diff::new();
    let mut ops = Vec::new();
    diff.push(Change::CreateNode {
        node: group,
        parent,
    });
    ops.push(Op::InsertNode {
        node: group,
        parent,
        // **Appended, then the members move into it.** Placing it exactly
        // where the first member was needs a fractional index between two
        // siblings, and the group is about to take both of them anyway, so
        // the position it ends up at is the one its children had.
        index: append_index(host.document(), parent),
        stamp: stamp(host),
    });
    for (key, value) in [
        ("prop:name", name),
        ("tag", "div".to_owned()),
        ("class", "flex flex-col".to_owned()),
    ] {
        diff.push(Change::SetProperty {
            node: group,
            key: key.to_owned(),
            from: None,
            to: value.clone(),
        });
        ops.push(Op::SetProperty {
            node: group,
            key: key.to_owned(),
            value,
            stamp: stamp(host),
        });
    }
    for node in &nodes {
        diff.push(Change::MoveNode {
            node: *node,
            from_parent: parent,
            to_parent: group,
        });
        ops.push(Op::MoveNode {
            node: *node,
            parent: group,
            index: append_index(host.document(), group),
            stamp: stamp(host),
        });
    }

    finish(
        host,
        ops,
        diff,
        args,
        json!({ "node": group, "nodes": nodes.len() }),
    )
}

/// The node whose child this is.
fn parent_of(doc: &crdt::Document, node: NodeId) -> Option<NodeId> {
    doc.nodes()
        .into_iter()
        .chain(core::iter::once(0))
        .find(|candidate| doc.children(*candidate).contains(&node))
}
