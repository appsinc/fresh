//! `convert_to_auto_layout`: the assist, over MCP (0047, D-102, D-020).
//!
//! The client plans from solved rectangles; an agent has no solver on this
//! side of the wire, so the geometry is read back out of the classes the
//! absolute children already carry (`left-`, `top-`, `w-`, `h-`), which is
//! exactly what an import lands. The inference itself is `doc::autolayout`,
//! the same engine the desktop preview runs, so the two surfaces cannot
//! disagree about what a frame converts to (D-020).
//!
//! `apply: false` returns the plan summary and fidelity without touching the
//! document, which is cheaper than `dryRun`'s full diff when the agent only
//! wants to know whether the conversion is safe.

use crdt::{FracIndex, NodeId, Op};
use doc::autolayout::{Item, Member, POSITION_FAMILIES, Plan};
use doc::layout::{Axis, Layout, Sizing};
use doc::theme::Theme;
use serde_json::{Value, json};

use super::document::{finish, live, next_node_id, node_arg, stamp};
use crate::diff::{Change, Diff};
use crate::{Host, ToolError, ToolResult};

pub(super) fn convert_to_auto_layout<H: Host>(
    host: &mut H,
    args: &Value,
) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    live(host.document(), node)?;
    let theme = super::theme::document_theme(host.document()).unwrap_or_default();

    let root = item_of(host.document(), &theme, node, 0.0, 0.0, true)?;
    let plan = doc::autolayout::plan(&root, &theme).map_err(|refusal| ToolError::BadParameter {
        parameter: "node",
        expected: "an absolutely positioned frame a row, column or banded grid explains",
        got: refusal.to_string(),
    })?;

    let summary = summary(node, &plan);
    if !args.get("apply").and_then(Value::as_bool).unwrap_or(true) {
        return Ok(ToolResult::read(summary));
    }

    let (ops, diff) = lower(host, &theme, &plan);
    finish(host, ops, diff, args, summary)
}

/// What the agent reads back: identifiers and the fidelity number, never the
/// tree again (the surface is a token budget).
fn summary(node: NodeId, plan: &Plan) -> Value {
    json!({
        "node": node,
        "frames": plan.frames.iter().map(|f| f.frame).collect::<Vec<_>>(),
        "wrappers": plan.bands.len(),
        "drift": plan.drift,
        "skipped": plan.skipped,
    })
}

/// Read the engine's input tree out of the document's own classes.
///
/// `root` is the frame being converted and must have a definite size; a
/// child must also carry definite insets. A deeper descendant that cannot be
/// read leaves its parent a leaf: the nested conversion is skipped rather
/// than the whole call refused.
fn item_of(
    doc: &crdt::Document,
    theme: &Theme,
    node: NodeId,
    x: f32,
    y: f32,
    strict: bool,
) -> Result<Item, ToolError> {
    let class = doc.get(node, "class").unwrap_or_default();
    let (classes, _) = doc::class::parse(class, theme);
    let layout = Layout::read(&classes, Axis::Row, theme);
    let (Sizing::Fixed(w), Sizing::Fixed(h)) = (layout.width, layout.height) else {
        return Err(ToolError::BadParameter {
            parameter: "node",
            expected: "a frame and children with definite widths and heights",
            got: alloc_id(node),
        });
    };
    let mut children = Vec::new();
    for child in doc.children(node) {
        let child_class = doc.get(child, "class").unwrap_or_default();
        let (child_classes, _) = doc::class::parse(child_class, theme);
        let child_layout = Layout::read(&child_classes, Axis::Row, theme);
        if !child_layout.absolute {
            // The engine refuses a mixed frame itself; a zero box is never
            // read because the check comes first.
            children.push(Item {
                id: child,
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
                absolute: false,
                children: Vec::new(),
            });
            continue;
        }
        let (Some(top), Some(left)) = (child_layout.inset[0], child_layout.inset[3]) else {
            return Err(ToolError::BadParameter {
                parameter: "node",
                expected: "absolute children placed by left and top",
                got: alloc_id(child),
            });
        };
        match item_of(doc, theme, child, x + left, y + top, false) {
            Ok(item) => children.push(item),
            Err(error) if strict => return Err(error),
            // A grandchild the classes cannot size: this child stays a
            // leaf and its own conversion is skipped, not the call.
            Err(_) => {
                let (w, h) = match (child_layout.width, child_layout.height) {
                    (Sizing::Fixed(w), Sizing::Fixed(h)) => (w, h),
                    _ => {
                        return Err(ToolError::BadParameter {
                            parameter: "node",
                            expected: "a frame and children with definite widths and heights",
                            got: alloc_id(child),
                        });
                    }
                };
                children.push(Item {
                    id: child,
                    x: x + left,
                    y: y + top,
                    w,
                    h,
                    absolute: true,
                    children: Vec::new(),
                });
            }
        }
    }
    Ok(Item {
        id: node,
        x,
        y,
        w,
        h,
        absolute: layout.absolute,
        children,
    })
}

fn alloc_id(node: NodeId) -> String {
    node.to_string()
}

/// The plan as ops: wrapper inserts, the moves that set the order, one class
/// write per node. The same shape `client`'s `Restructure` lowers to, built
/// here because a tool stages ops against a host rather than a command
/// against an editor (see `group_nodes`).
fn lower<H: Host>(host: &mut H, theme: &Theme, plan: &Plan) -> (Vec<Op>, Diff) {
    let mut ops = Vec::new();
    let mut diff = Diff::new();
    let mut next = next_node_id(host.document());
    // Appends per parent: the document cannot answer for nodes the ops have
    // not applied yet, so the tails are tracked here, exactly like the
    // client's shadow.
    let mut tails: Vec<(NodeId, FracIndex)> = Vec::new();
    let mut append = |doc: &crdt::Document, parent: NodeId| -> FracIndex {
        let tail = tails
            .iter()
            .find(|(p, _)| *p == parent)
            .map(|(_, index)| index.clone())
            .or_else(|| {
                doc.children(parent)
                    .last()
                    .and_then(|last| doc.placement(*last))
                    .map(|(_, index)| index)
            });
        let index = FracIndex::between(tail.as_ref(), None);
        tails.retain(|(p, _)| *p != parent);
        tails.push((parent, index.clone()));
        index
    };

    for frame in &plan.frames {
        for member in &frame.order {
            match member {
                Member::Node(id) => {
                    let index = append(host.document(), frame.frame);
                    diff.push(Change::MoveNode {
                        node: *id,
                        from_parent: frame.frame,
                        to_parent: frame.frame,
                    });
                    ops.push(Op::MoveNode {
                        node: *id,
                        parent: frame.frame,
                        index,
                        stamp: stamp(host),
                    });
                }
                Member::Band(band) => {
                    let spec = &plan.bands[*band];
                    let wrapper = next;
                    next += 1;
                    let index = append(host.document(), frame.frame);
                    diff.push(Change::CreateNode {
                        node: wrapper,
                        parent: frame.frame,
                    });
                    ops.push(Op::InsertNode {
                        node: wrapper,
                        parent: frame.frame,
                        index,
                        stamp: stamp(host),
                    });
                    for (key, value) in [
                        ("prop:name", spec.name.to_owned()),
                        ("tag", "div".to_owned()),
                        ("class", spec.class.clone()),
                    ] {
                        diff.push(Change::SetProperty {
                            node: wrapper,
                            key: key.to_owned(),
                            from: None,
                            to: value.clone(),
                        });
                        ops.push(Op::SetProperty {
                            node: wrapper,
                            key: key.to_owned(),
                            value,
                            stamp: stamp(host),
                        });
                    }
                    for id in &spec.members {
                        let index = append(host.document(), wrapper);
                        diff.push(Change::MoveNode {
                            node: *id,
                            from_parent: frame.frame,
                            to_parent: wrapper,
                        });
                        ops.push(Op::MoveNode {
                            node: *id,
                            parent: wrapper,
                            index,
                            stamp: stamp(host),
                        });
                    }
                }
            }
        }
    }

    // One class write per node, after the structure: a node can be both
    // stripped of its position and given the flex utilities.
    let mut touched: Vec<NodeId> = Vec::new();
    for frame in &plan.frames {
        for node in frame.strip.iter().chain(core::iter::once(&frame.frame)) {
            if !touched.contains(node) {
                touched.push(*node);
            }
        }
    }
    for node in touched {
        let current = host.document().get(node, "class").unwrap_or_default();
        let (mut classes, _) = doc::class::parse(current, theme);
        if plan.frames.iter().any(|f| f.strip.contains(&node)) {
            classes = doc::layout::strip(&classes, &POSITION_FAMILIES);
        }
        if let Some(frame) = plan.frames.iter().find(|f| f.frame == node) {
            let utilities: Vec<&str> = frame.utilities.iter().map(String::as_str).collect();
            classes = doc::layout::apply(&classes, &utilities, theme);
        }
        let text = classes.text();
        if text != current {
            diff.push(Change::SetProperty {
                node,
                key: "class".to_owned(),
                from: Some(current.to_owned()),
                to: text.clone(),
            });
            ops.push(Op::SetProperty {
                node,
                key: "class".to_owned(),
                value: text,
                stamp: stamp(host),
            });
        }
    }

    (ops, diff)
}
