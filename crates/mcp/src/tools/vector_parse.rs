//! Parsing and property-staging helpers shared by `vector_motion` and `motion_tools`.

use crdt::{NodeId, Op};
use serde_json::Value;
use vector::{Arrowhead, LineCap, LineJoin, StrokeStyle, VectorPath};

use super::document::{live, stamp};
use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::ToolError;

pub(super) fn stage_set_prop<H: Host>(
    host: &mut H,
    node: NodeId,
    key: &str,
    value: String,
    ops: &mut Vec<Op>,
    diff: &mut Diff,
    last_version: &mut u64,
) {
    let from = host.document().get(node, key).map(ToOwned::to_owned);
    let s = stamp(host);
    *last_version = s.lamport;
    diff.push(Change::SetProperty {
        node,
        key: key.to_owned(),
        from,
        to: value.clone(),
    });
    ops.push(Op::SetProperty {
        node,
        key: key.to_owned(),
        value,
        stamp: s,
    });
}

pub(super) fn read_existing_path(doc: &crdt::Document, node: NodeId) -> Option<VectorPath> {
    let raw = doc.get(node, vector::PROP_KEY)?;
    let clean = doc::jsx::unquote(raw);
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return None;
    }
    VectorPath::decode(trimmed)
        .ok()
        .or_else(|| vector::parse_svg_d(trimmed).ok())
}

pub(super) fn read_existing_stroke(doc: &crdt::Document, node: NodeId) -> StrokeStyle {
    let Some(raw) = doc.get(node, vector::STROKE_PROP_KEY) else {
        return StrokeStyle::default();
    };
    let clean = doc::jsx::unquote(raw);
    if clean.trim().is_empty() {
        return StrokeStyle::default();
    }
    StrokeStyle::decode(&clean).unwrap_or_default()
}

pub(super) fn build_shape(kind: &str, w: f32, h: f32, sides: Option<usize>) -> Option<VectorPath> {
    match kind {
        "rect" => Some(VectorPath::rect(w, h, 0.0)),
        "ellipse" => Some(VectorPath::ellipse(w, h)),
        "polygon" => Some(VectorPath::polygon(sides.unwrap_or(6), w, h)),
        "star" => Some(VectorPath::star(sides.unwrap_or(5), w, h, 0.4)),
        "wave" => Some(VectorPath::wave(w, h)),
        "heart" => Some(VectorPath::heart(w, h)),
        _ => None,
    }
}

pub(super) fn default_shape_name(kind: &str) -> &'static str {
    match kind {
        "rect" => "Rectangle",
        "ellipse" => "Ellipse",
        "polygon" => "Polygon",
        "star" => "Star",
        "wave" => "Wave",
        "heart" => "Heart",
        _ => "Vector Path",
    }
}

pub(super) fn anchor_count(path: &VectorPath) -> usize {
    path.subpaths.iter().map(|s| s.anchors.len()).sum()
}

pub(super) fn optional_parent<H: Host>(
    host: &H,
    args: &Value,
    parameter: &'static str,
) -> Result<NodeId, ToolError> {
    match args.get(parameter) {
        None => Ok(0),
        Some(v) => {
            let id = v.as_u64().ok_or_else(|| ToolError::BadParameter {
                parameter,
                expected: "an integer node id",
                got: v.to_string(),
            })?;
            if id != 0 {
                live(host.document(), id)?;
            }
            Ok(id)
        }
    }
}

pub(super) fn optional_str<'a>(
    args: &'a Value,
    parameter: &'static str,
) -> Result<Option<&'a str>, ToolError> {
    match args.get(parameter) {
        None => Ok(None),
        Some(v) => v.as_str().map(Some).ok_or_else(|| ToolError::BadParameter {
            parameter,
            expected: "a string",
            got: v.to_string(),
        }),
    }
}

pub(super) fn optional_bool(
    args: &Value,
    parameter: &'static str,
) -> Result<Option<bool>, ToolError> {
    match args.get(parameter) {
        None => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| ToolError::BadParameter {
                parameter,
                expected: "a boolean",
                got: v.to_string(),
            }),
    }
}

pub(super) fn parse_finite_f32(val: &Value, parameter: &'static str) -> Result<f32, ToolError> {
    let n = val.as_f64().ok_or_else(|| ToolError::BadParameter {
        parameter,
        expected: "a finite number",
        got: val.to_string(),
    })?;
    if !n.is_finite() {
        return Err(ToolError::BadParameter {
            parameter,
            expected: "a finite number",
            got: val.to_string(),
        });
    }
    Ok(n as f32)
}

pub(super) fn parse_non_neg_f32(val: &Value, parameter: &'static str) -> Result<f32, ToolError> {
    let n = parse_finite_f32(val, parameter)?;
    if n < 0.0 {
        return Err(ToolError::BadParameter {
            parameter,
            expected: "a non-negative finite number",
            got: val.to_string(),
        });
    }
    Ok(n)
}

pub(super) fn parse_flat_stroke_args(args: &Value) -> Result<Option<StrokeStyle>, ToolError> {
    let any = [
        "stroke_width",
        "cap",
        "join",
        "dash",
        "start_arrow",
        "end_arrow",
    ]
    .iter()
    .any(|k| args.get(*k).is_some());
    if !any {
        return Ok(None);
    }
    let mut style = StrokeStyle::default();
    if let Some(v) = args.get("stroke_width") {
        style.width = parse_non_neg_f32(v, "stroke_width")?;
    }
    if let Some(v) = args.get("cap") {
        style.cap = parse_line_cap(v, "cap")?;
    }
    if let Some(v) = args.get("join") {
        style.join = parse_line_join(v, "join")?;
    }
    if let Some(v) = args.get("dash") {
        style.dash = parse_dash(v, "dash")?;
    }
    if let Some(v) = args.get("start_arrow") {
        style.start_arrow = parse_arrowhead(v, "start_arrow")?;
    }
    if let Some(v) = args.get("end_arrow") {
        style.end_arrow = parse_arrowhead(v, "end_arrow")?;
    }
    Ok(Some(style))
}

pub(super) fn apply_stroke_object(
    map: &serde_json::Map<String, Value>,
    style: &mut StrokeStyle,
) -> Result<(), ToolError> {
    if let Some(v) = map.get("width") {
        style.width = parse_non_neg_f32(v, "stroke_style")?;
    }
    if let Some(v) = map.get("cap") {
        style.cap = parse_line_cap(v, "stroke_style")?;
    }
    if let Some(v) = map.get("join") {
        style.join = parse_line_join(v, "stroke_style")?;
    }
    if let Some(v) = map.get("dash") {
        style.dash = parse_dash(v, "stroke_style")?;
    }
    if let Some(v) = map.get("start_arrow") {
        style.start_arrow = parse_arrowhead(v, "stroke_style")?;
    }
    if let Some(v) = map.get("end_arrow") {
        style.end_arrow = parse_arrowhead(v, "stroke_style")?;
    }
    Ok(())
}

fn parse_line_cap(val: &Value, parameter: &'static str) -> Result<LineCap, ToolError> {
    match val.as_str() {
        Some("butt") => Ok(LineCap::Butt),
        Some("round") => Ok(LineCap::Round),
        Some("square") => Ok(LineCap::Square),
        _ => Err(ToolError::BadParameter {
            parameter,
            expected: "one of butt, round, square",
            got: val.to_string(),
        }),
    }
}

fn parse_line_join(val: &Value, parameter: &'static str) -> Result<LineJoin, ToolError> {
    match val.as_str() {
        Some("miter") => Ok(LineJoin::Miter),
        Some("round") => Ok(LineJoin::Round),
        Some("bevel") => Ok(LineJoin::Bevel),
        _ => Err(ToolError::BadParameter {
            parameter,
            expected: "one of miter, round, bevel",
            got: val.to_string(),
        }),
    }
}

fn parse_arrowhead(val: &Value, parameter: &'static str) -> Result<Arrowhead, ToolError> {
    match val.as_str() {
        Some("none") => Ok(Arrowhead::None),
        Some("triangle") => Ok(Arrowhead::Triangle),
        Some("open") => Ok(Arrowhead::Open),
        Some("circle") => Ok(Arrowhead::Circle),
        Some("diamond") => Ok(Arrowhead::Diamond),
        _ => Err(ToolError::BadParameter {
            parameter,
            expected: "one of none, triangle, open, circle, diamond",
            got: val.to_string(),
        }),
    }
}

fn parse_dash(val: &Value, parameter: &'static str) -> Result<Vec<f32>, ToolError> {
    let arr = val.as_array().ok_or_else(|| ToolError::BadParameter {
        parameter,
        expected: "an array of non-negative dash lengths",
        got: val.to_string(),
    })?;
    arr.iter()
        .map(|v| parse_non_neg_f32(v, parameter))
        .collect()
}

pub(super) fn parse_subpath_index(
    val: &Value,
    parameter: &'static str,
) -> Result<(usize, usize), ToolError> {
    let obj = val.as_object().ok_or_else(|| ToolError::BadParameter {
        parameter,
        expected: "an object with subpath and index integers",
        got: val.to_string(),
    })?;
    let sp = obj
        .get("subpath")
        .and_then(Value::as_u64)
        .ok_or_else(|| ToolError::BadParameter {
            parameter,
            expected: "a non-negative integer subpath",
            got: val.to_string(),
        })? as usize;
    let idx = obj
        .get("index")
        .and_then(Value::as_u64)
        .ok_or_else(|| ToolError::BadParameter {
            parameter,
            expected: "a non-negative integer index",
            got: val.to_string(),
        })? as usize;
    Ok((sp, idx))
}

pub(super) fn parse_move_anchor(val: &Value) -> Result<(usize, usize, f32, f32), ToolError> {
    let (sp, idx) = parse_subpath_index(val, "move_anchor")?;
    let obj = val.as_object().expect("validated object");
    let x = obj
        .get("x")
        .ok_or_else(|| ToolError::BadParameter {
            parameter: "move_anchor",
            expected: "finite number x",
            got: val.to_string(),
        })
        .and_then(|v| parse_finite_f32(v, "move_anchor"))?;
    let y = obj
        .get("y")
        .ok_or_else(|| ToolError::BadParameter {
            parameter: "move_anchor",
            expected: "finite number y",
            got: val.to_string(),
        })
        .and_then(|v| parse_finite_f32(v, "move_anchor"))?;
    Ok((sp, idx, x, y))
}
