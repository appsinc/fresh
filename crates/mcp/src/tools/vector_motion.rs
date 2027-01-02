//! Vector path and constructive Boolean MCP tools (Wave 2, D-104).
//!
//! Registers all 5 Wave 2 document-scoped tools:
//! - `create_vector_path` (write, supports `dryRun`)
//! - `edit_vector_path` (write, supports `dryRun`)
//! - `boolean_op` (write, supports `dryRun`)
//! - `set_keyframes` (write, supports `dryRun`, delegated to `motion_tools`)
//! - `preview_motion_frame` (read, delegated to `motion_tools`)

use crdt::Op;
use serde_json::{Value, json};
use vector::BoolOp;

use super::document::{append_index, finish, live, next_node_id, node_arg, stamp, subtree};
use super::motion_tools;
use super::vector_parse::{
    anchor_count, apply_stroke_object, build_shape, default_shape_name, optional_bool,
    optional_parent, optional_str, parse_flat_stroke_args, parse_move_anchor, parse_non_neg_f32,
    parse_subpath_index, read_existing_path, read_existing_stroke, stage_set_prop,
};
use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::{Scope, Tool, ToolError, ToolResult};

/// Tool descriptors for the 5 Wave 2 vector and motion tools.
#[must_use]
pub(crate) fn tools() -> Vec<Tool> {
    let mut out = vec![
        Tool {
            name: "create_vector_path",
            mutates: true,
            scope: Scope::Document,
            description: "Create a vector path node from a built-in shape (rect, ellipse, \
                          polygon, star, wave, heart) or raw SVG d syntax, with optional \
                          fill class and stroke styling. Supports dryRun previews.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "parent": { "type": "integer", "description": "Parent node id (defaults to 0)." },
                    "name": { "type": "string", "description": "Optional layer name." },
                    "shape": {
                        "type": "string",
                        "enum": ["rect", "ellipse", "polygon", "star", "wave", "heart"],
                    },
                    "svg_d": { "type": "string", "description": "Raw SVG path d attribute." },
                    "width": { "type": "number", "minimum": 0.0 },
                    "height": { "type": "number", "minimum": 0.0 },
                    "sides": { "type": "integer", "minimum": 3 },
                    "fill_class": { "type": "string", "description": "Optional Tailwind fill class." },
                    "stroke_width": { "type": "number", "minimum": 0.0 },
                    "cap": { "type": "string", "enum": ["butt", "round", "square"] },
                    "join": { "type": "string", "enum": ["miter", "round", "bevel"] },
                    "dash": { "type": "array", "items": { "type": "number", "minimum": 0.0 } },
                    "start_arrow": { "type": "string", "enum": ["none", "triangle", "open", "circle", "diamond"] },
                    "end_arrow": { "type": "string", "enum": ["none", "triangle", "open", "circle", "diamond"] },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "edit_vector_path",
            mutates: true,
            scope: Scope::Document,
            description: "Modify a node's vector path or stroke style: replace via SVG d, \
                          move an anchor, toggle smooth handles, convert stroke to filled \
                          outline, update stroke style, or clear the path. Supports dryRun.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer", "description": "Target node id." },
                    "svg_d": { "type": "string" },
                    "move_anchor": {
                        "type": "object",
                        "properties": {
                            "subpath": { "type": "integer", "minimum": 0 },
                            "index": { "type": "integer", "minimum": 0 },
                            "x": { "type": "number" },
                            "y": { "type": "number" },
                        },
                        "required": ["subpath", "index", "x", "y"],
                        "additionalProperties": false,
                    },
                    "toggle_smooth": {
                        "type": "object",
                        "properties": {
                            "subpath": { "type": "integer", "minimum": 0 },
                            "index": { "type": "integer", "minimum": 0 },
                        },
                        "required": ["subpath", "index"],
                        "additionalProperties": false,
                    },
                    "outline_stroke": { "type": "boolean" },
                    "stroke_style": {
                        "type": "object",
                        "properties": {
                            "width": { "type": "number", "minimum": 0.0 },
                            "cap": { "type": "string", "enum": ["butt", "round", "square"] },
                            "join": { "type": "string", "enum": ["miter", "round", "bevel"] },
                            "dash": { "type": "array", "items": { "type": "number", "minimum": 0.0 } },
                            "start_arrow": { "type": "string", "enum": ["none", "triangle", "open", "circle", "diamond"] },
                            "end_arrow": { "type": "string", "enum": ["none", "triangle", "open", "circle", "diamond"] },
                        },
                        "additionalProperties": false,
                    },
                    "clear": { "type": "boolean", "default": false },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["node"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "boolean_op",
            mutates: true,
            scope: Scope::Document,
            description: "Apply a constructive 2D Boolean operation (union, subtract, \
                          intersect, exclude) between two vector path nodes. Replaces a \
                          and removes b unless keep_inputs is true. Supports dryRun.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "a": { "type": "integer", "description": "Primary vector node id." },
                    "b": { "type": "integer", "description": "Secondary vector node id." },
                    "op": { "type": "string", "enum": ["union", "subtract", "intersect", "exclude"] },
                    "keep_inputs": { "type": "boolean", "default": false },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["a", "b", "op"],
                "additionalProperties": false,
            }),
        },
    ];
    out.extend(motion_tools::tools());
    out
}

/// Dispatch one of the 5 Wave 2 tools, returning `None` for any other name.
pub(crate) fn call<H: Host>(
    host: &mut H,
    name: &str,
    args: &Value,
) -> Option<Result<ToolResult, ToolError>> {
    match name {
        "create_vector_path" => Some(create_vector_path(host, args)),
        "edit_vector_path" => Some(edit_vector_path(host, args)),
        "boolean_op" => Some(boolean_op(host, args)),
        "set_keyframes" => Some(motion_tools::set_keyframes(host, args)),
        "preview_motion_frame" => Some(motion_tools::preview_motion_frame(host, args)),
        _ => None,
    }
}

fn create_vector_path<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let parent = optional_parent(host, args, "parent")?;
    let shape_arg = optional_str(args, "shape")?;
    let svg_d_arg = optional_str(args, "svg_d")?;
    if shape_arg.is_some() && svg_d_arg.is_some() {
        return Err(ToolError::BadParameter {
            parameter: "shape",
            expected: "either shape or svg_d, not both",
            got: shape_arg.unwrap_or_default().to_owned(),
        });
    }

    let width = match args.get("width") {
        None => 120.0_f32,
        Some(v) => parse_non_neg_f32(v, "width")?,
    };
    let height = match args.get("height") {
        None => 120.0_f32,
        Some(v) => parse_non_neg_f32(v, "height")?,
    };
    let sides = match args.get("sides") {
        None => None,
        Some(v) => {
            let n = v
                .as_u64()
                .filter(|&n| (3..=256).contains(&n))
                .ok_or_else(|| ToolError::BadParameter {
                    parameter: "sides",
                    expected: "an integer between 3 and 256",
                    got: v.to_string(),
                })?;
            Some(n as usize)
        }
    };

    let (path, default_name) = if let Some(d) = svg_d_arg {
        let p = vector::parse_svg_d(d).map_err(|e| ToolError::BadParameter {
            parameter: "svg_d",
            expected: "valid SVG path d string",
            got: e.to_string(),
        })?;
        (p, "Vector Path")
    } else {
        let kind = shape_arg.unwrap_or("rect");
        let p = build_shape(kind, width, height, sides).ok_or_else(|| ToolError::BadParameter {
            parameter: "shape",
            expected: "one of rect, ellipse, polygon, star, wave, heart",
            got: kind.to_owned(),
        })?;
        (p, default_shape_name(kind))
    };

    let name = optional_str(args, "name")?
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(default_name)
        .to_owned();
    let fill_class = optional_str(args, "fill_class")?.map(str::trim);
    let stroke_style = parse_flat_stroke_args(args)?;

    let bounds = path.bounds();
    let (bw, bh) = bounds.map_or((width, height), |b| (b[2], b[3]));
    let mut class = format!(
        "w-[{}px] h-[{}px]",
        bw.max(1.0).round() as i64,
        bh.max(1.0).round() as i64
    );
    if let Some(fill) = fill_class
        && !fill.is_empty()
    {
        class.push(' ');
        class.push_str(fill);
    }

    let node = next_node_id(host.document());
    let index = append_index(host.document(), parent);
    let ins_stamp = stamp(host);
    let mut last_version = ins_stamp.lamport;
    let mut diff = Diff::new();
    diff.push(Change::CreateNode { node, parent });
    let mut ops = vec![Op::InsertNode {
        node,
        parent,
        index,
        stamp: ins_stamp,
    }];

    let mut props: Vec<(&str, String)> = vec![
        ("tag", "div".to_owned()),
        ("prop:name", name.clone()),
        ("class", class),
        (vector::PROP_KEY, path.encode()),
    ];
    if let Some(style) = stroke_style {
        props.push((vector::STROKE_PROP_KEY, style.encode()));
    }
    for (key, value) in props {
        stage_set_prop(
            host,
            node,
            key,
            value,
            &mut ops,
            &mut diff,
            &mut last_version,
        );
    }

    let svg_d = vector::to_svg_d(&path);
    let anchors = anchor_count(&path);
    finish(
        host,
        ops,
        diff,
        args,
        json!({
            "node": node,
            "name": name,
            "svg_d": svg_d,
            "bounds": bounds,
            "anchor_count": anchors,
            "version": last_version,
        }),
    )
}

fn edit_vector_path<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    live(host.document(), node)?;

    let clear = optional_bool(args, "clear")?.unwrap_or(false);
    if clear {
        let mut ops = Vec::new();
        let mut diff = Diff::new();
        let mut last_version = 0_u64;
        stage_set_prop(
            host,
            node,
            vector::PROP_KEY,
            String::new(),
            &mut ops,
            &mut diff,
            &mut last_version,
        );
        return finish(
            host,
            ops,
            diff,
            args,
            json!({
                "node": node,
                "svg_d": "",
                "anchor_count": 0,
                "cleared": true,
                "version": last_version,
            }),
        );
    }

    let svg_d_arg = optional_str(args, "svg_d")?;
    let move_anchor = args.get("move_anchor");
    let toggle_smooth = args.get("toggle_smooth");
    let outline_req = optional_bool(args, "outline_stroke")?.unwrap_or(false);
    let stroke_obj = args.get("stroke_style");

    if svg_d_arg.is_none()
        && move_anchor.is_none()
        && toggle_smooth.is_none()
        && !outline_req
        && stroke_obj.is_none()
    {
        return Err(ToolError::BadParameter {
            parameter: "node",
            expected: "at least one edit: svg_d, move_anchor, toggle_smooth, outline_stroke, stroke_style, or clear",
            got: "no edits supplied".to_owned(),
        });
    }

    let mut style = read_existing_stroke(host.document(), node);
    let mut stroke_changed = false;
    if let Some(val) = stroke_obj {
        let map = val.as_object().ok_or_else(|| ToolError::BadParameter {
            parameter: "stroke_style",
            expected: "an object with stroke style fields",
            got: val.to_string(),
        })?;
        apply_stroke_object(map, &mut style)?;
        stroke_changed = true;
    }

    let mut path_changed = false;
    let mut path = if let Some(d) = svg_d_arg {
        path_changed = true;
        Some(vector::parse_svg_d(d).map_err(|e| ToolError::BadParameter {
            parameter: "svg_d",
            expected: "valid SVG path d string",
            got: e.to_string(),
        })?)
    } else {
        read_existing_path(host.document(), node)
    };

    if let Some(val) = move_anchor {
        let target = path.as_mut().ok_or_else(|| ToolError::BadParameter {
            parameter: "move_anchor",
            expected: "a node with an existing vector path",
            got: format!("node {node} has no vector path"),
        })?;
        let (sp, idx, x, y) = parse_move_anchor(val)?;
        if !target.move_anchor(sp, idx, [x, y]) {
            return Err(ToolError::BadParameter {
                parameter: "move_anchor",
                expected: "in-range subpath and anchor index",
                got: format!("subpath={sp}, index={idx}"),
            });
        }
        path_changed = true;
    }

    if let Some(val) = toggle_smooth {
        let target = path.as_mut().ok_or_else(|| ToolError::BadParameter {
            parameter: "toggle_smooth",
            expected: "a node with an existing vector path",
            got: format!("node {node} has no vector path"),
        })?;
        let (sp, idx) = parse_subpath_index(val, "toggle_smooth")?;
        if !target.toggle_smooth(sp, idx) {
            return Err(ToolError::BadParameter {
                parameter: "toggle_smooth",
                expected: "in-range subpath and anchor index",
                got: format!("subpath={sp}, index={idx}"),
            });
        }
        path_changed = true;
    }

    let mut clear_stroke_prop = false;
    if outline_req {
        let src = path.as_ref().ok_or_else(|| ToolError::BadParameter {
            parameter: "outline_stroke",
            expected: "a node with an existing vector path",
            got: format!("node {node} has no vector path"),
        })?;
        let outlined = vector::outline_stroke(src, &style, vector::DEFAULT_TOLERANCE);
        if outlined.is_empty() {
            return Err(ToolError::BadParameter {
                parameter: "outline_stroke",
                expected: "a non-empty path with positive stroke width",
                got: format!("stroke width {}", style.width),
            });
        }
        path = Some(outlined);
        path_changed = true;
        stroke_changed = false;
        clear_stroke_prop = host
            .document()
            .get(node, vector::STROKE_PROP_KEY)
            .is_some_and(|raw| !doc::jsx::unquote(raw).trim().is_empty());
    }

    let mut ops = Vec::new();
    let mut diff = Diff::new();
    let mut last_version = 0_u64;
    if path_changed && let Some(ref p) = path {
        stage_set_prop(
            host,
            node,
            vector::PROP_KEY,
            p.encode(),
            &mut ops,
            &mut diff,
            &mut last_version,
        );
    }
    if stroke_changed {
        stage_set_prop(
            host,
            node,
            vector::STROKE_PROP_KEY,
            style.encode(),
            &mut ops,
            &mut diff,
            &mut last_version,
        );
    } else if clear_stroke_prop {
        stage_set_prop(
            host,
            node,
            vector::STROKE_PROP_KEY,
            String::new(),
            &mut ops,
            &mut diff,
            &mut last_version,
        );
    }

    let svg_d = path.as_ref().map_or_else(String::new, vector::to_svg_d);
    let anchors = path.as_ref().map_or(0, anchor_count);
    finish(
        host,
        ops,
        diff,
        args,
        json!({
            "node": node,
            "svg_d": svg_d,
            "anchor_count": anchors,
            "cleared": false,
            "version": last_version,
        }),
    )
}

fn boolean_op<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let a = node_arg(args, "a")?;
    let b = node_arg(args, "b")?;
    live(host.document(), a)?;
    live(host.document(), b)?;
    if a == b {
        return Err(ToolError::BadParameter {
            parameter: "b",
            expected: "a distinct vector node id from a",
            got: b.to_string(),
        });
    }

    let op_str = args
        .get("op")
        .and_then(Value::as_str)
        .ok_or(ToolError::MissingParameter { parameter: "op" })?;
    let bool_op = match op_str {
        "union" => BoolOp::Union,
        "subtract" => BoolOp::Subtract,
        "intersect" => BoolOp::Intersect,
        "exclude" => BoolOp::Exclude,
        _ => {
            return Err(ToolError::BadParameter {
                parameter: "op",
                expected: "one of union, subtract, intersect, exclude",
                got: op_str.to_owned(),
            });
        }
    };
    let keep_inputs = optional_bool(args, "keep_inputs")?.unwrap_or(false);

    let path_a = read_existing_path(host.document(), a).ok_or_else(|| ToolError::BadParameter {
        parameter: "a",
        expected: "a node with a valid vector path",
        got: format!("node {a} has no vector path"),
    })?;
    let path_b = read_existing_path(host.document(), b).ok_or_else(|| ToolError::BadParameter {
        parameter: "b",
        expected: "a node with a valid vector path",
        got: format!("node {b} has no vector path"),
    })?;

    let result = vector::boolean_op(&path_a, &path_b, bool_op, vector::DEFAULT_TOLERANCE);
    let area = vector::tessellate_fill(&result, vector::DEFAULT_TOLERANCE).area();
    let svg_d = vector::to_svg_d(&result);
    let encoded = result.encode();

    let mut ops = Vec::new();
    let mut diff = Diff::new();
    let mut last_version = 0_u64;

    let (target_node, deleted_b) = if keep_inputs {
        let parent = host.document().placement(a).map_or(0, |(p, _)| p);
        let new_node = next_node_id(host.document());
        let index = append_index(host.document(), parent);
        let ins_stamp = stamp(host);
        last_version = ins_stamp.lamport;
        diff.push(Change::CreateNode {
            node: new_node,
            parent,
        });
        ops.push(Op::InsertNode {
            node: new_node,
            parent,
            index,
            stamp: ins_stamp,
        });

        let tag = host.document().get(a, "tag").unwrap_or("div").to_owned();
        let name = host
            .document()
            .get(a, "prop:name")
            .map(doc::jsx::unquote)
            .filter(|s| !s.trim().is_empty())
            .map_or_else(
                || format!("Boolean {op_str}"),
                |n| format!("{n} ({op_str})"),
            );
        stage_set_prop(
            host,
            new_node,
            "tag",
            tag,
            &mut ops,
            &mut diff,
            &mut last_version,
        );
        stage_set_prop(
            host,
            new_node,
            "prop:name",
            name,
            &mut ops,
            &mut diff,
            &mut last_version,
        );
        if let Some(class) = host.document().get(a, "class") {
            stage_set_prop(
                host,
                new_node,
                "class",
                class.to_owned(),
                &mut ops,
                &mut diff,
                &mut last_version,
            );
        }
        stage_set_prop(
            host,
            new_node,
            vector::PROP_KEY,
            encoded,
            &mut ops,
            &mut diff,
            &mut last_version,
        );
        (new_node, false)
    } else {
        stage_set_prop(
            host,
            a,
            vector::PROP_KEY,
            encoded,
            &mut ops,
            &mut diff,
            &mut last_version,
        );
        let descendants = subtree(host.document(), b).len();
        let rem_stamp = stamp(host);
        last_version = rem_stamp.lamport;
        diff.push(Change::RemoveNode {
            node: b,
            descendants,
        });
        ops.push(Op::RemoveNode {
            node: b,
            stamp: rem_stamp,
        });
        (a, true)
    };

    finish(
        host,
        ops,
        diff,
        args,
        json!({
            "node": target_node,
            "op": op_str,
            "svg_d": svg_d,
            "area": area,
            "deleted_b": deleted_b,
            "version": last_version,
        }),
    )
}
