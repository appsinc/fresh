//! Components, over MCP.
//!
//! D-26's three writes: make a component out of a subtree, place an instance
//! of one, and detach an instance back into layers. The same semantics
//! `crates/client` gives the shell — the node a component is made from keeps
//! its id, an instance is a leaf, detaching rebuilds the layers from the
//! definition — reimplemented against the raw op log, because this crate's
//! host holds a [`crdt::Document`] and must not grow a dependency on the
//! client to borrow its command layer (D-027).

use super::document::{append_index, finish, next_node_id, stamp, subtree};
use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::{ToolError, ToolResult};
use crdt::{NodeId, Op};
use serde_json::{Value, json};

/// The reserved tag marking a component definition, `crates/client`'s
/// `component::TAG_VALUE`. Repeated for the reason `pages.rs` repeats
/// `#page`: one string is cheaper than a dependency.
const TAG_VALUE: &str = "#component";

/// The document root.
const ROOT_NODE: NodeId = 0;

/// Make a component out of `node`, leaving an instance in its place.
pub(super) fn create_component<H: Host>(
    host: &mut H,
    args: &Value,
) -> Result<ToolResult, ToolError> {
    let node = super::document::node_arg(args, "node")?;
    super::document::live(host.document(), node)?;
    let name = match args.get("name").and_then(Value::as_str) {
        Some(name) => name.to_owned(),
        None => host
            .document()
            .get(node, "prop:name")
            .unwrap_or("Component")
            .to_owned(),
    };
    // A lowercase name would serialise as a host element, not a component
    // reference; the JSX rule is the document's rule (D-019).
    if !name.chars().next().is_some_and(char::is_uppercase) {
        return Err(ToolError::BadParameter {
            parameter: "name",
            expected: "a capitalised component name",
            got: name,
        });
    }
    if declared(host.document()).contains(&name) {
        return Err(ToolError::BadParameter {
            parameter: "name",
            expected: "a name no component has",
            got: name,
        });
    }

    let source = doc::jsx::print_frame(&doc::jsx::Tree {
        name: name.clone(),
        props: doc::jsx::Props::default(),
        cva: std::collections::BTreeMap::new(),
        root: printed(host.document(), node),
    });

    let definition = next_node_id(host.document());
    let index = append_index(host.document(), ROOT_NODE);
    let children = host.document().children(node);
    let stamp = stamp(host);

    let mut diff = Diff::new();
    diff.push(Change::CreateNode {
        node: definition,
        parent: ROOT_NODE,
    });
    let mut ops = vec![
        Op::InsertNode {
            node: definition,
            parent: ROOT_NODE,
            index,
            stamp,
        },
        Op::SetProperty {
            node: definition,
            key: "tag".to_owned(),
            value: TAG_VALUE.to_owned(),
            stamp,
        },
        Op::SetProperty {
            node: definition,
            key: "prop:name".to_owned(),
            value: name.clone(),
            stamp,
        },
        Op::SetProperty {
            node: definition,
            key: "prop:source".to_owned(),
            value: source,
            stamp,
        },
        // The node itself becomes the instance: same id, same place, so
        // anything referring to it follows.
        Op::SetProperty {
            node,
            key: "tag".to_owned(),
            value: name.clone(),
            stamp,
        },
    ];
    // An instance is a leaf: the subtree is the component's now, and leaving
    // the originals would draw the thing twice.
    for child in children {
        diff.push(Change::RemoveNode {
            node: child,
            descendants: subtree(host.document(), child).len(),
        });
        ops.push(Op::RemoveNode { node: child, stamp });
    }
    finish(
        host,
        ops,
        diff,
        args,
        json!({ "component": definition, "instance": node, "name": name }),
    )
}

/// Place an instance of a component under a parent.
pub(super) fn place_instance<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let parent = super::document::node_arg(args, "parent")?;
    if parent != ROOT_NODE {
        super::document::live(host.document(), parent)?;
    }
    let name = args
        .get("component")
        .and_then(Value::as_str)
        .ok_or(ToolError::BadParameter {
            parameter: "component",
            expected: "a component's name",
            got: "nothing".to_owned(),
        })?;
    if !declared(host.document()).iter().any(|n| n == name) {
        return Err(ToolError::BadParameter {
            parameter: "component",
            expected: "a component the document declares",
            got: name.to_owned(),
        });
    }

    let node = next_node_id(host.document());
    let index = append_index(host.document(), parent);
    let stamp = stamp(host);
    let mut diff = Diff::new();
    diff.push(Change::CreateNode { node, parent });
    let ops = vec![
        Op::InsertNode {
            node,
            parent,
            index,
            stamp,
        },
        Op::SetProperty {
            node,
            key: "tag".to_owned(),
            value: name.to_owned(),
            stamp,
        },
        Op::SetProperty {
            node,
            key: "prop:name".to_owned(),
            value: name.to_owned(),
            stamp,
        },
    ];
    finish(host, ops, diff, args, json!({ "node": node, "name": name }))
}

/// Turn an instance back into the layers it draws.
pub(super) fn detach_node<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let node = super::document::node_arg(args, "node")?;
    super::document::live(host.document(), node)?;
    let tag = host.document().get(node, "tag").unwrap_or_default();
    let Some(tree) = definition_of(host.document(), tag) else {
        return Err(ToolError::BadParameter {
            parameter: "node",
            expected: "an instance of a component the document declares",
            got: tag.to_owned(),
        });
    };

    let mut diff = Diff::new();
    let mut ops = Vec::new();
    let stamp_root = stamp(host);
    // The instance's node becomes the component's root, keeping its id.
    for (key, value) in tree.root.props() {
        ops.push(Op::SetProperty {
            node,
            key: key.to_owned(),
            value: value.to_owned(),
            stamp: stamp_root,
        });
    }
    if !tree.root.props().any(|(key, _)| key == "tag") {
        ops.push(Op::SetProperty {
            node,
            key: "tag".to_owned(),
            value: "div".to_owned(),
            stamp: stamp_root,
        });
    }
    // The children are rebuilt from the definition, depth first so a child's
    // parent exists before its own insert. Ids are minted as we go; the
    // document is not consulted again because nothing applied yet — `finish`
    // applies the whole batch — so the counter walks forward by hand.
    let mut next = next_node_id(host.document());
    let mut made = 0usize;
    let mut stack: Vec<(NodeId, &doc::jsx::Node)> = tree
        .root
        .children()
        .iter()
        .rev()
        .map(|child| (node, child))
        .collect();
    while let Some((parent, source)) = stack.pop() {
        let child = next;
        next += 1;
        let stamp = stamp(host);
        diff.push(Change::CreateNode {
            node: child,
            parent,
        });
        ops.push(Op::InsertNode {
            node: child,
            parent,
            // Appended in source order: each child of one parent gets a later
            // index than the one before, because the stamp's lamport breaks
            // the tie and it advances per op.
            index: append_index(host.document(), parent),
            stamp,
        });
        for (key, value) in source.props() {
            ops.push(Op::SetProperty {
                node: child,
                key: key.to_owned(),
                value: value.to_owned(),
                stamp,
            });
        }
        made += 1;
        for grandchild in source.children().iter().rev() {
            stack.push((child, grandchild));
        }
    }
    finish(
        host,
        ops,
        diff,
        args,
        json!({ "node": node, "layers": made }),
    )
}

/// Every declared component's name.
fn declared(doc: &crdt::Document) -> Vec<String> {
    doc.children(ROOT_NODE)
        .into_iter()
        .filter(|node| doc.get(*node, "tag") == Some(TAG_VALUE))
        .filter_map(|node| doc.get(node, "prop:name").map(ToOwned::to_owned))
        .collect()
}

/// Whether the document declares a component by this name: what makes a
/// node carrying it as a tag an instance. `select_same` asks too.
pub(super) fn is_component(doc: &crdt::Document, name: &str) -> bool {
    doc.children(ROOT_NODE)
        .into_iter()
        .filter(|node| doc.get(*node, "tag") == Some(TAG_VALUE))
        .any(|node| doc.get(node, "prop:name") == Some(name))
}

/// The parsed definition an instance's tag names, if the document has one.
fn definition_of(doc: &crdt::Document, name: &str) -> Option<doc::jsx::Tree> {
    doc.children(ROOT_NODE)
        .into_iter()
        .filter(|node| doc.get(*node, "tag") == Some(TAG_VALUE))
        .find(|node| doc.get(*node, "prop:name") == Some(name))
        .and_then(|node| doc.get(node, "prop:source"))
        .and_then(|source| doc::jsx::parse_frame(source, name).ok())
}

/// A document subtree, as the printer's tree.
pub(crate) fn printed(doc: &crdt::Document, node: NodeId) -> doc::jsx::Node {
    // **`div` unless the node says otherwise.** `create_frame` writes no
    // `tag` property at all — the canvas treats the absence as a frame — and
    // a printer handed no tag prints `< className=...>`, which nothing can
    // parse back. The first run of this produced exactly that, stored it as
    // the component's source, and every later read of the component failed.
    let mut out = doc::jsx::Node::element("div");
    for (key, value) in doc.properties(node) {
        // The layer's display name is not the component's.
        if key == "prop:name" {
            continue;
        }
        out.set(&key, &value);
    }
    for child in doc.children(node) {
        out.push(printed(doc, child));
    }
    out
}
