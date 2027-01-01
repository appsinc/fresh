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
use doc::class::ClassList;
use doc::layout::{Axis, Layout, Sizing};
use doc::theme::Theme;
use serde_json::{Value, json};

use super::document::{finish, live, next_node_id, node_arg, stamp};
use crate::diff::{Change, Diff};
use crate::tool::{Scope, Tool};
use crate::{Host, ToolError, ToolResult};

pub(crate) fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "convert_to_auto_layout",
        mutates: true,
        scope: Scope::Document,
        description: "Convert a frame whose children are absolutely positioned into flex \
                      auto layout (row, column, or banded grid). Reads geometry from the \
                      children's inset and size classes and refuses if boxes overlap or \
                      predicted drift exceeds the threshold. Pass apply: false to inspect \
                      the plan and drift without touching the document, or dryRun: true to \
                      preview the full diff.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "node": { "type": "integer", "description": "Frame node id." },
                "apply": {
                    "type": "boolean",
                    "default": true,
                    "description": "When false, return the plan summary and drift without applying.",
                },
                "dryRun": { "type": "boolean", "default": false },
            },
            "required": ["node"],
            "additionalProperties": false,
        }),
    }]
}

pub(super) fn convert_to_auto_layout<H: Host>(
    host: &mut H,
    args: &Value,
) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    live(host.document(), node)?;
    let theme = super::theme::document_theme(host.document()).unwrap_or_default();

    let root = item_of(host.document(), &theme, node)?;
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
/// The root frame must have a definite width and height. Each absolute child
/// must determine its box unambiguously against its parent's padding box
/// (shifted and shrunk by border widths; CSS anchors `position: absolute`
/// inside the border and ignores padding when explicit insets are set). A
/// nested descendant whose classes cannot be resolved (such as a hugging text
/// label inside a card) leaves its parent a leaf so the nested conversion is
/// skipped rather than refusing the whole call.
fn item_of(doc: &crdt::Document, theme: &Theme, node: NodeId) -> Result<Item, ToolError> {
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
    let children = children_of(doc, theme, node, 0.0, 0.0, w, h, &classes)?;
    Ok(Item {
        id: node,
        x: 0.0,
        y: 0.0,
        w,
        h,
        absolute: layout.absolute,
        children,
    })
}

#[allow(clippy::too_many_arguments)]
fn children_of(
    doc: &crdt::Document,
    theme: &Theme,
    parent: NodeId,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    parent_classes: &ClassList,
) -> Result<Vec<Item>, ToolError> {
    let [bt, br, bb, bl] = border_widths(parent_classes);
    // CSS anchors `position: absolute` against the padding box: inside the
    // border, ignoring padding when explicit insets are given.
    let cb_x = x + bl;
    let cb_y = y + bt;
    let cb_w = (w - bl - br).max(0.0);
    let cb_h = (h - bt - bb).max(0.0);

    let mut children = Vec::new();
    for child in doc.children(parent) {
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
        let (Some((cx, cw)), Some((cy, ch))) = (
            resolve_axis(
                cb_x,
                cb_w,
                child_layout.inset[3],
                child_layout.inset[1],
                child_layout.width,
            ),
            resolve_axis(
                cb_y,
                cb_h,
                child_layout.inset[0],
                child_layout.inset[2],
                child_layout.height,
            ),
        ) else {
            return Err(ToolError::BadParameter {
                parameter: "node",
                expected: "absolute children with unambiguous insets and dimensions",
                got: alloc_id(child),
            });
        };
        // A grandchild whose classes cannot size it (such as a hugging text
        // label inside a card) leaves this child a leaf; its own nested
        // conversion is skipped rather than refusing the root call.
        let grandchildren =
            children_of(doc, theme, child, cx, cy, cw, ch, &child_classes).unwrap_or_default();
        children.push(Item {
            id: child,
            x: cx,
            y: cy,
            w: cw,
            h: ch,
            absolute: true,
            children: grandchildren,
        });
    }
    Ok(children)
}

/// Resolve one axis of an absolute child against its parent's padding box
/// `(origin, cb_size)`. Returns `(abs_start, size)` when the classes determine
/// both unambiguously, and `None` otherwise.
fn resolve_axis(
    origin: f32,
    cb_size: f32,
    lead: Option<f32>,
    tail: Option<f32>,
    sizing: Sizing,
) -> Option<(f32, f32)> {
    match (lead, tail, sizing) {
        (Some(l), _, Sizing::Fixed(size)) => Some((origin + l, size)),
        (Some(l), _, Sizing::Fill) => Some((origin + l, cb_size)),
        (Some(l), Some(r), Sizing::Hug) => Some((origin + l, (cb_size - l - r).max(0.0))),
        (None, Some(r), Sizing::Fixed(size)) => Some((origin + cb_size - r - size, size)),
        (None, Some(r), Sizing::Fill) => Some((origin - r, cb_size)),
        _ => None,
    }
}

/// Border widths in CSS order `[top, right, bottom, left]`, ignoring variants.
/// Base shorthand, axis shorthands, and side overrides are tracked separately
/// so class ordering cannot clobber a more specific side width.
fn border_widths(classes: &ClassList) -> [f32; 4] {
    let mut base = 0.0_f32;
    let mut axes: [Option<f32>; 2] = [None; 2];
    let mut sides: [Option<f32>; 4] = [None; 4];
    for class in classes.accepted() {
        if !class.variants.is_empty() {
            continue;
        }
        let u = class.utility.as_str();
        if u == "border" {
            base = 1.0;
        } else if let Some(v) = u.strip_prefix("border-x-")
            && let Some(px) = border_px(v)
        {
            axes[1] = Some(px);
        } else if let Some(v) = u.strip_prefix("border-y-")
            && let Some(px) = border_px(v)
        {
            axes[0] = Some(px);
        } else if let Some(v) = u.strip_prefix("border-t-")
            && let Some(px) = border_px(v)
        {
            sides[0] = Some(px);
        } else if let Some(v) = u.strip_prefix("border-r-")
            && let Some(px) = border_px(v)
        {
            sides[1] = Some(px);
        } else if let Some(v) = u.strip_prefix("border-b-")
            && let Some(px) = border_px(v)
        {
            sides[2] = Some(px);
        } else if let Some(v) = u.strip_prefix("border-l-")
            && let Some(px) = border_px(v)
        {
            sides[3] = Some(px);
        } else if let Some(v) = u.strip_prefix("border-")
            && let Some(px) = border_px(v)
        {
            base = px;
        }
    }
    [
        sides[0].or(axes[0]).unwrap_or(base),
        sides[1].or(axes[1]).unwrap_or(base),
        sides[2].or(axes[0]).unwrap_or(base),
        sides[3].or(axes[1]).unwrap_or(base),
    ]
}

fn border_px(value: &str) -> Option<f32> {
    if let Ok(px) = value.parse::<u32>() {
        return Some(px as f32);
    }
    value
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .and_then(|inner| {
            if inner.starts_with('#') || inner.starts_with("rgb") {
                None
            } else {
                doc::layout::px(inner)
            }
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
