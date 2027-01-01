//! Prototyping interaction tools over MCP (0048, D-020).
//!
//! Three tools covering the Prototype tab's actions:
//! - `set_interaction`: add, replace, remove, or clear interactions on a node,
//!   and/or toggle `prop:fixed` (strict validation, `dryRun` supported).
//! - `list_flows`: token-budgeted summary of prototype flows in the document.
//! - `interaction_report`: outgoing, incoming, dead targets, and fixed nodes
//!   for a single frame.

use std::collections::BTreeSet;

use crdt::{Document, NodeId, Op};
use doc::proto::{
    Action, FIXED_PROP, INTERACTIONS_PROP, Interaction, OverlayPos, Transition, Trigger,
};
use serde_json::{Value, json};

use super::document::{finish, live, node_arg, stamp, subtree};
use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::{Scope, Tool, ToolError, ToolResult};

const INTERACTIONS_KEY: &str = "prop:interactions";
const FIXED_KEY: &str = "prop:fixed";
const FLOW_LIMIT: usize = 50;

pub(crate) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "set_interaction",
            mutates: true,
            scope: Scope::Document,
            description: "Add, replace, remove, or clear prototyping interactions on a node, \
                          and/or toggle fixed-position presentation pinning. Strictly validates \
                          trigger, action, live target node id for navigate/overlay, safe URL \
                          scheme, transition, duration, and overlay fields. Pass dryRun: true \
                          to preview the diff.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer", "description": "Source node id." },
                    "mode": {
                        "type": "string",
                        "enum": ["add", "replace", "remove", "clear"],
                        "description": "Interaction edit mode. Defaults to add when trigger/action are supplied.",
                    },
                    "index": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Interaction index for replace or remove.",
                    },
                    "trigger": {
                        "type": "string",
                        "description": "click, hover, press, or key:<key>.",
                    },
                    "action": {
                        "type": "string",
                        "description": "navigate:<id>, overlay:<id>, close, back, or url:<safe-url>.",
                    },
                    "transition": {
                        "type": "string",
                        "enum": ["none", "dissolve", "slide"],
                    },
                    "durationMs": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 2000,
                    },
                    "pos": {
                        "type": "string",
                        "enum": ["center", "top", "bottom", "left", "right"],
                    },
                    "scrim": { "type": "boolean" },
                    "closeOutside": { "type": "boolean" },
                    "fixed": {
                        "type": "boolean",
                        "description": "When set, pins or unpins the node during presentation scrolling.",
                    },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["node"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "list_flows",
            mutates: false,
            scope: Scope::Document,
            description: "Summary of prototype flows in the document: starting frame id, \
                          name, edge count, target frame ids, and dead targets. Capped at 50; \
                          `total` beside `count` reports truncation.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "integer",
                        "default": 50,
                        "maximum": 50,
                        "description": "At most this many flows, hard-capped at 50.",
                    },
                },
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "interaction_report",
            mutates: false,
            scope: Scope::Document,
            description: "Wiring report for one frame: outgoing interactions in its subtree, \
                          incoming interactions targeting the frame or its descendants, dead \
                          targets, and nodes marked fixed.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer", "description": "Frame node id." },
                },
                "required": ["node"],
                "additionalProperties": false,
            }),
        },
    ]
}

pub(super) fn set_interaction<H: Host>(
    host: &mut H,
    args: &Value,
) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    live(host.document(), node)?;

    let mode = args.get("mode").and_then(Value::as_str);
    let has_interaction_args =
        mode.is_some() || args.get("trigger").is_some() || args.get("action").is_some();
    let fixed_arg = match args.get("fixed") {
        Some(v) => Some(v.as_bool().ok_or_else(|| ToolError::BadParameter {
            parameter: "fixed",
            expected: "a boolean",
            got: v.to_string(),
        })?),
        None => None,
    };

    if !has_interaction_args && fixed_arg.is_none() {
        return Err(ToolError::BadParameter {
            parameter: "mode",
            expected: "an interaction edit (mode or trigger/action) or fixed boolean",
            got: "neither".to_owned(),
        });
    }

    let mut diff = Diff::new();
    let mut ops = Vec::new();
    let mut interactions = read_interactions(host.document(), node);

    if has_interaction_args {
        let effective_mode = mode.unwrap_or("add");
        match effective_mode {
            "add" => {
                let interaction = parse_authored_interaction(host.document(), args)?;
                interactions.push(interaction);
            }
            "replace" => {
                let idx = index_arg(args, interactions.len())?;
                let interaction = parse_authored_interaction(host.document(), args)?;
                interactions[idx] = interaction;
            }
            "remove" => {
                let idx = index_arg(args, interactions.len())?;
                interactions.remove(idx);
            }
            "clear" => {
                interactions.clear();
            }
            other => {
                return Err(ToolError::BadParameter {
                    parameter: "mode",
                    expected: "add, replace, remove, or clear",
                    got: other.to_owned(),
                });
            }
        }
        let encoded = if interactions.is_empty() {
            String::new()
        } else {
            doc::jsx::quote(&doc::proto::print(&interactions))
        };
        let from = host
            .document()
            .get(node, INTERACTIONS_KEY)
            .map(ToOwned::to_owned);
        diff.push(Change::SetProperty {
            node,
            key: INTERACTIONS_KEY.to_owned(),
            from,
            to: encoded.clone(),
        });
        ops.push(Op::SetProperty {
            node,
            key: format!("prop:{INTERACTIONS_PROP}"),
            value: encoded,
            stamp: stamp(host),
        });
    }

    let fixed_after = if let Some(fixed) = fixed_arg {
        let encoded = if fixed {
            doc::jsx::quote("true")
        } else {
            String::new()
        };
        let from = host.document().get(node, FIXED_KEY).map(ToOwned::to_owned);
        diff.push(Change::SetProperty {
            node,
            key: FIXED_KEY.to_owned(),
            from,
            to: encoded.clone(),
        });
        ops.push(Op::SetProperty {
            node,
            key: format!("prop:{FIXED_PROP}"),
            value: encoded,
            stamp: stamp(host),
        });
        fixed
    } else {
        is_fixed(host.document(), node)
    };

    finish(
        host,
        ops,
        diff,
        args,
        json!({
            "node": node,
            "count": interactions.len(),
            "fixed": fixed_after,
        }),
    )
}

pub(super) fn list_flows<H: Host>(host: &H, args: &Value) -> Result<ToolResult, ToolError> {
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(FLOW_LIMIT as u64)
        .min(FLOW_LIMIT as u64) as usize;

    let doc = host.document();
    let roots = frame_roots(doc);
    let mut flows = Vec::new();
    let mut total = 0usize;

    for frame in roots {
        let mut nodes = vec![frame];
        nodes.extend(subtree(doc, frame));
        let mut edge_count = 0usize;
        let mut targets = BTreeSet::new();
        let mut dead_targets = Vec::new();

        for node in nodes {
            for interaction in read_interactions(doc, node) {
                edge_count += 1;
                if let Some(target) = interaction.target() {
                    if is_live_id(doc, target) {
                        targets.insert(target);
                    } else {
                        dead_targets.push(json!({ "source": node, "target": target }));
                    }
                }
            }
        }

        if edge_count == 0 {
            continue;
        }
        total += 1;
        if flows.len() < limit {
            flows.push(json!({
                "node": frame,
                "name": doc.get(frame, "prop:name").unwrap_or("Frame"),
                "edges": edge_count,
                "targets": targets.into_iter().collect::<Vec<_>>(),
                "deadTargets": dead_targets,
            }));
        }
    }

    Ok(ToolResult::read(json!({
        "flows": flows,
        "count": flows.len(),
        "total": total,
    })))
}

pub(super) fn interaction_report<H: Host>(host: &H, args: &Value) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    let doc = host.document();
    live(doc, node)?;

    let mut frame_nodes = vec![node];
    frame_nodes.extend(subtree(doc, node));
    let frame_set: BTreeSet<NodeId> = frame_nodes.iter().copied().collect();

    let mut outgoing = Vec::new();
    let mut dead_targets = Vec::new();
    let mut fixed = Vec::new();

    for &n in &frame_nodes {
        if is_fixed(doc, n) {
            fixed.push(n);
        }
        for interaction in read_interactions(doc, n) {
            let target = interaction.target();
            let target_live = target.is_none_or(|t| is_live_id(doc, t));
            if let Some(t) = target
                && !target_live
            {
                dead_targets.push(json!({ "source": n, "target": t }));
            }
            let mut entry = json!({
                "source": n,
                "trigger": format_trigger(&interaction.trigger),
                "action": format_action(&interaction.action),
                "transition": format_transition(interaction.transition),
                "durationMs": interaction.duration_ms,
                "live": target_live,
            });
            if let Some(t) = target {
                entry["target"] = json!(t);
            }
            if matches!(interaction.action, Action::Overlay(_)) {
                entry["pos"] = json!(format_pos(interaction.pos));
                entry["scrim"] = json!(interaction.scrim);
                entry["closeOutside"] = json!(interaction.close_outside);
            }
            outgoing.push(entry);
        }
    }

    let mut incoming = Vec::new();
    for candidate in doc.nodes() {
        if doc.is_removed(candidate) {
            continue;
        }
        for interaction in read_interactions(doc, candidate) {
            if let Some(target) = interaction.target()
                && frame_set.contains(&target)
            {
                incoming.push(json!({
                    "source": candidate,
                    "trigger": format_trigger(&interaction.trigger),
                    "action": format_action(&interaction.action),
                    "target": target,
                }));
            }
        }
    }

    Ok(ToolResult::read(json!({
        "node": node,
        "name": doc.get(node, "prop:name").unwrap_or("Frame"),
        "outgoing": outgoing,
        "incoming": incoming,
        "deadTargets": dead_targets,
        "fixed": fixed,
    })))
}

fn read_interactions(doc: &Document, node: NodeId) -> Vec<Interaction> {
    doc.get(node, INTERACTIONS_KEY)
        .map(|raw| doc::proto::parse(&doc::jsx::unquote(raw)))
        .unwrap_or_default()
}

fn is_fixed(doc: &Document, node: NodeId) -> bool {
    doc.get(node, FIXED_KEY)
        .is_some_and(|raw| doc::jsx::unquote(raw) == "true")
}

fn is_live_id(doc: &Document, node: NodeId) -> bool {
    node != 0 && !doc.is_removed(node) && doc.nodes().contains(&node)
}

fn frame_roots(doc: &Document) -> Vec<NodeId> {
    let is_reserved = |id: NodeId| matches!(doc.get(id, "tag"), Some("#theme" | "#component"));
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
            .filter(|id| !is_reserved(*id))
            .collect();
    }
    let mut frames = Vec::new();
    for page in pages {
        for child in doc.children(page) {
            if !doc.is_removed(child) && !is_reserved(child) {
                frames.push(child);
            }
        }
    }
    frames
}

fn index_arg(args: &Value, len: usize) -> Result<usize, ToolError> {
    let raw = args
        .get("index")
        .ok_or(ToolError::MissingParameter { parameter: "index" })?;
    let idx = raw.as_u64().ok_or_else(|| ToolError::BadParameter {
        parameter: "index",
        expected: "a non-negative integer index",
        got: raw.to_string(),
    })? as usize;
    if idx >= len {
        return Err(ToolError::BadParameter {
            parameter: "index",
            expected: "an index within the node's interaction list",
            got: format!("{idx} (len {len})"),
        });
    }
    Ok(idx)
}

fn parse_authored_interaction(doc: &Document, args: &Value) -> Result<Interaction, ToolError> {
    let trigger_raw =
        args.get("trigger")
            .and_then(Value::as_str)
            .ok_or(ToolError::MissingParameter {
                parameter: "trigger",
            })?;
    let trigger = match trigger_raw {
        "click" => Trigger::Click,
        "hover" => Trigger::Hover,
        "press" => Trigger::Press,
        other => match other.strip_prefix("key:") {
            Some(key) if !key.is_empty() && !key.chars().any(|c| c.is_whitespace() || c == ';') => {
                Trigger::Key(key.to_owned())
            }
            _ => {
                return Err(ToolError::BadParameter {
                    parameter: "trigger",
                    expected: "click, hover, press, or key:<non-empty-key>",
                    got: trigger_raw.to_owned(),
                });
            }
        },
    };

    let action_raw =
        args.get("action")
            .and_then(Value::as_str)
            .ok_or(ToolError::MissingParameter {
                parameter: "action",
            })?;
    let action = match action_raw {
        "close" => Action::Close,
        "back" => Action::Back,
        other => {
            if let Some(id_str) = other.strip_prefix("navigate:") {
                let target = parse_target(doc, id_str, action_raw)?;
                Action::Navigate(target)
            } else if let Some(id_str) = other.strip_prefix("overlay:") {
                let target = parse_target(doc, id_str, action_raw)?;
                Action::Overlay(target)
            } else if let Some(url) = other.strip_prefix("url:") {
                if !doc::proto::is_safe_url(url) {
                    return Err(ToolError::BadParameter {
                        parameter: "action",
                        expected: "url: using https://, mailto:, /, #, or .",
                        got: action_raw.to_owned(),
                    });
                }
                Action::Url(url.trim().to_owned())
            } else {
                return Err(ToolError::BadParameter {
                    parameter: "action",
                    expected: "navigate:<id>, overlay:<id>, close, back, or url:<safe-url>",
                    got: action_raw.to_owned(),
                });
            }
        }
    };

    let transition = match args.get("transition").and_then(Value::as_str) {
        None | Some("none") => Transition::None,
        Some("dissolve") => Transition::Dissolve,
        Some("slide") => Transition::Slide,
        Some(other) => {
            return Err(ToolError::BadParameter {
                parameter: "transition",
                expected: "none, dissolve, or slide",
                got: other.to_owned(),
            });
        }
    };

    let duration_ms = match args.get("durationMs") {
        None => match transition {
            Transition::None => 0,
            Transition::Dissolve | Transition::Slide => doc::proto::DEFAULT_DURATION_MS,
        },
        Some(v) => {
            let raw = v.as_u64().ok_or_else(|| ToolError::BadParameter {
                parameter: "durationMs",
                expected: "an integer between 0 and 2000",
                got: v.to_string(),
            })?;
            if raw > u64::from(doc::proto::MAX_DURATION_MS) {
                return Err(ToolError::BadParameter {
                    parameter: "durationMs",
                    expected: "an integer between 0 and 2000",
                    got: raw.to_string(),
                });
            }
            raw as u16
        }
    };

    let pos = match args.get("pos").and_then(Value::as_str) {
        None | Some("center") => OverlayPos::Center,
        Some("top") => OverlayPos::Top,
        Some("bottom") => OverlayPos::Bottom,
        Some("left") => OverlayPos::Left,
        Some("right") => OverlayPos::Right,
        Some(other) => {
            return Err(ToolError::BadParameter {
                parameter: "pos",
                expected: "center, top, bottom, left, or right",
                got: other.to_owned(),
            });
        }
    };

    let scrim = args.get("scrim").and_then(Value::as_bool).unwrap_or(true);
    let close_outside = args
        .get("closeOutside")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let interaction = Interaction {
        trigger,
        action,
        transition,
        duration_ms,
        pos,
        scrim,
        close_outside,
    };
    doc::proto::validate(&interaction).map_err(|err| ToolError::BadParameter {
        parameter: "action",
        expected: "a valid interaction",
        got: err.to_string(),
    })?;
    Ok(interaction)
}

fn parse_target(doc: &Document, id_str: &str, full: &str) -> Result<NodeId, ToolError> {
    let target = id_str
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| ToolError::BadParameter {
            parameter: "action",
            expected: "a live target node id greater than 0",
            got: full.to_owned(),
        })?;
    if !is_live_id(doc, target) {
        return Err(ToolError::BadParameter {
            parameter: "action",
            expected: "a live target node id in this document",
            got: full.to_owned(),
        });
    }
    Ok(target)
}

fn format_trigger(trigger: &Trigger) -> String {
    match trigger {
        Trigger::Click => "click".to_owned(),
        Trigger::Hover => "hover".to_owned(),
        Trigger::Press => "press".to_owned(),
        Trigger::Key(k) => format!("key:{k}"),
    }
}

fn format_action(action: &Action) -> String {
    match action {
        Action::Navigate(id) => format!("navigate:{id}"),
        Action::Overlay(id) => format!("overlay:{id}"),
        Action::Close => "close".to_owned(),
        Action::Back => "back".to_owned(),
        Action::Url(u) => format!("url:{u}"),
    }
}

const fn format_transition(transition: Transition) -> &'static str {
    match transition {
        Transition::None => "none",
        Transition::Dissolve => "dissolve",
        Transition::Slide => "slide",
    }
}

const fn format_pos(pos: OverlayPos) -> &'static str {
    match pos {
        OverlayPos::Center => "center",
        OverlayPos::Top => "top",
        OverlayPos::Bottom => "bottom",
        OverlayPos::Left => "left",
        OverlayPos::Right => "right",
    }
}
