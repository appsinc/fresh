//! Vector path and keyframe motion command helpers (Wave 2, D-104).
//!
//! Every document mutation returns or executes through [`Command`] so vector
//! edits, stroke outlines, Boolean operations, and motion clip changes
//! participate in presence-aware undo, CRDT sync, and MCP parity.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crdt::{NodeId, Op};
use motion::{FramePose, MotionClip, MotionExportTarget};
use vector::{BoolOp, StrokeStyle, VectorPath};

use crate::command::{Command, Place};
use crate::editor::{Editor, ROOT};
use crate::tree::{NAME, TAG};

/// Result of running a constructive 2D Boolean operation inside an [`Editor`].
#[derive(Debug, Clone, PartialEq)]
pub struct BooleanApplied {
    /// Target node holding the resulting path (`a` or a new sibling when `keep_inputs`).
    pub node: NodeId,
    /// Tessellated surface area of the resulting path.
    pub area: f32,
    /// SVG `d` representation of the resulting path.
    pub svg_d: String,
    /// All CRDT ops produced by the Boolean operation, ready to forward to sync.
    pub ops: Vec<Op>,
}

/// Read the attached [`VectorPath`] from `node`, returning `None` when absent,
/// cleared, or malformed.
#[must_use]
pub fn read_path(editor: &Editor, node: NodeId) -> Option<VectorPath> {
    let raw = editor.document().get(node, vector::PROP_KEY)?;
    let clean = doc::jsx::unquote(raw);
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return None;
    }
    VectorPath::decode(trimmed)
        .ok()
        .or_else(|| vector::parse_svg_d(trimmed).ok())
}

/// Build an undoable [`Command`] writing `path` onto `node`.
///
/// # Errors
/// Returns an error message when `node` is missing/root or `path` contains
/// non-finite coordinates or negative corner radii.
pub fn set_path(editor: &Editor, node: NodeId, path: &VectorPath) -> Result<Command, String> {
    ensure_live_node(editor, node)?;
    let encoded = path.encode();
    VectorPath::decode(&encoded).map_err(|e| e.to_string())?;
    Ok(Command::Set {
        node,
        key: vector::PROP_KEY.to_string(),
        value: encoded,
    })
}

/// Build an undoable [`Command`] clearing any vector path attached to `node`.
///
/// # Errors
/// Returns an error message when `node` is missing or is the document root.
pub fn clear_path(editor: &Editor, node: NodeId) -> Result<Command, String> {
    ensure_live_node(editor, node)?;
    Ok(Command::Set {
        node,
        key: vector::PROP_KEY.to_string(),
        value: String::new(),
    })
}

/// Read the [`StrokeStyle`] attached to `node`, returning [`StrokeStyle::default`]
/// when absent, cleared, or malformed.
#[must_use]
pub fn read_stroke_style(editor: &Editor, node: NodeId) -> StrokeStyle {
    let Some(raw) = editor.document().get(node, vector::STROKE_PROP_KEY) else {
        return StrokeStyle::default();
    };
    let clean = doc::jsx::unquote(raw);
    if clean.trim().is_empty() {
        return StrokeStyle::default();
    }
    StrokeStyle::decode(&clean).unwrap_or_default()
}

/// Build an undoable [`Command`] writing `style` onto `node`.
///
/// # Errors
/// Returns an error message when `node` is missing/root or `style` contains
/// invalid negative or non-finite parameters.
pub fn set_stroke_style(
    editor: &Editor,
    node: NodeId,
    style: &StrokeStyle,
) -> Result<Command, String> {
    ensure_live_node(editor, node)?;
    let encoded = style.encode();
    StrokeStyle::decode(&encoded).map_err(|e| e.to_string())?;
    Ok(Command::Set {
        node,
        key: vector::STROKE_PROP_KEY.to_string(),
        value: encoded,
    })
}

/// Build a named built-in vector shape sized to `w x h`.
///
/// Supported kinds: `"rect"`, `"ellipse"`, `"polygon"`, `"star"`, `"wave"`,
/// and `"heart"`. Returns `None` for unknown kinds or invalid dimensions.
#[must_use]
pub fn build_shape(kind: &str, w: f32, h: f32, sides: Option<usize>) -> Option<VectorPath> {
    if !w.is_finite() || !h.is_finite() || w < 0.0 || h < 0.0 {
        return None;
    }
    match kind.trim().to_ascii_lowercase().as_str() {
        "rect" => Some(VectorPath::rect(w, h, 0.0)),
        "ellipse" => Some(VectorPath::ellipse(w, h)),
        "polygon" => Some(VectorPath::polygon(sides.unwrap_or(6).max(3), w, h)),
        "star" => Some(VectorPath::star(sides.unwrap_or(5).max(2), w, h, 0.4)),
        "wave" => Some(VectorPath::wave(w, h)),
        "heart" => Some(VectorPath::heart(w, h)),
        _ => None,
    }
}

/// Compute a constructive Boolean operation between nodes `a` and `b` and apply
/// the result through [`Editor::run`].
///
/// When `keep_inputs` is `true`, inserts a new sibling after `a` and leaves
/// both inputs intact. Otherwise replaces `a`'s path and removes `b`.
///
/// # Errors
/// Returns an error message when either node is missing/root, both ids are
/// identical, either node lacks a valid vector path, or any command is refused.
pub fn apply_boolean(
    editor: &mut Editor,
    a: NodeId,
    b: NodeId,
    op: BoolOp,
    keep_inputs: bool,
) -> Result<BooleanApplied, String> {
    ensure_live_node(editor, a)?;
    ensure_live_node(editor, b)?;
    if a == b {
        return Err("boolean operands must be distinct nodes".to_string());
    }

    let path_a = read_path(editor, a).ok_or_else(|| format!("node {a} has no vector path"))?;
    let path_b = read_path(editor, b).ok_or_else(|| format!("node {b} has no vector path"))?;

    let result = vector::boolean_op(&path_a, &path_b, op, vector::DEFAULT_TOLERANCE);
    let area = vector::tessellate_fill(&result, vector::DEFAULT_TOLERANCE).area();
    let svg_d = vector::to_svg_d(&result);
    let encoded = result.encode();

    if keep_inputs {
        let parent = editor.document().placement(a).map_or(ROOT, |(p, _)| p);
        let tag = editor.document().get(a, TAG).unwrap_or("div").to_string();
        let base_name = editor
            .document()
            .get(a, NAME)
            .map(doc::jsx::unquote)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Vector".to_string());
        let mut props = vec![
            (TAG.to_string(), tag),
            (NAME.to_string(), format!("{base_name} Boolean")),
            (vector::PROP_KEY.to_string(), encoded),
        ];
        if let Some(class) = editor.document().get(a, crate::layout::CLASS) {
            props.push((crate::layout::CLASS.to_string(), class.to_string()));
        }
        if let Some(stroke) = editor.document().get(a, vector::STROKE_PROP_KEY)
            && !stroke.trim().is_empty()
        {
            props.push((vector::STROKE_PROP_KEY.to_string(), stroke.to_string()));
        }

        let applied = editor
            .run(Command::Insert {
                parent,
                place: Place::After(a),
                props,
            })
            .map_err(|e| e.to_string())?;
        let created = applied
            .ops
            .iter()
            .find_map(|op| match op {
                Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .ok_or_else(|| "insert command produced no node id".to_string())?;
        return Ok(BooleanApplied {
            node: created,
            area,
            svg_d,
            ops: applied.ops,
        });
    }

    let set_applied = editor
        .run(Command::Set {
            node: a,
            key: vector::PROP_KEY.to_string(),
            value: encoded,
        })
        .map_err(|e| e.to_string())?;
    let rem_applied = editor
        .run(Command::Remove { nodes: vec![b] })
        .map_err(|e| e.to_string())?;

    let mut ops = set_applied.ops;
    ops.extend(rem_applied.ops);
    Ok(BooleanApplied {
        node: a,
        area,
        svg_d,
        ops,
    })
}

/// Convert `node`'s vector path and [`StrokeStyle`] into a closed, fillable
/// outline path via [`vector::outline_stroke`].
///
/// # Errors
/// Returns an error message when `node` is missing/root, has no vector path,
/// or produces empty geometry (for example, zero stroke width).
pub fn outline_stroke(editor: &Editor, node: NodeId) -> Result<Command, String> {
    ensure_live_node(editor, node)?;
    let path = read_path(editor, node).ok_or_else(|| format!("node {node} has no vector path"))?;
    let style = read_stroke_style(editor, node);
    let outlined = vector::outline_stroke(&path, &style, vector::DEFAULT_TOLERANCE);
    if outlined.is_empty() {
        return Err("stroke outline produced empty geometry".to_string());
    }
    let encoded = outlined.encode();
    let has_stroke_prop = editor
        .document()
        .get(node, vector::STROKE_PROP_KEY)
        .is_some_and(|raw| !doc::jsx::unquote(raw).trim().is_empty());

    if has_stroke_prop {
        Ok(Command::SetMany {
            sets: vec![
                (node, vector::PROP_KEY.to_string(), encoded),
                (node, vector::STROKE_PROP_KEY.to_string(), String::new()),
            ],
        })
    } else {
        Ok(Command::Set {
            node,
            key: vector::PROP_KEY.to_string(),
            value: encoded,
        })
    }
}

/// Read the attached [`MotionClip`] from `node`, returning `None` when absent,
/// cleared, or malformed.
#[must_use]
pub fn read_motion(editor: &Editor, node: NodeId) -> Option<MotionClip> {
    let raw = editor.document().get(node, motion::PROP_KEY)?;
    let clean = doc::jsx::unquote(raw);
    if clean.trim().is_empty() {
        return None;
    }
    MotionClip::decode(&clean).ok()
}

/// Build an undoable [`Command`] writing `clip` onto `node`.
///
/// # Errors
/// Returns an error message when `node` is missing or is the document root.
pub fn set_motion(editor: &Editor, node: NodeId, clip: &MotionClip) -> Result<Command, String> {
    ensure_live_node(editor, node)?;
    Ok(Command::Set {
        node,
        key: motion::PROP_KEY.to_string(),
        value: clip.encode(),
    })
}

/// Build an undoable [`Command`] clearing any motion clip attached to `node`.
///
/// # Errors
/// Returns an error message when `node` is missing or is the document root.
pub fn clear_motion(editor: &Editor, node: NodeId) -> Result<Command, String> {
    ensure_live_node(editor, node)?;
    Ok(Command::Set {
        node,
        key: motion::PROP_KEY.to_string(),
        value: String::new(),
    })
}

/// Build an undoable [`Command`] applying a named built-in motion preset onto
/// `node`.
///
/// # Errors
/// Returns an error message when `node` is missing/root or `preset_id` does
/// not match any built-in preset.
pub fn apply_motion_preset(
    editor: &Editor,
    node: NodeId,
    preset_id: &str,
) -> Result<Command, String> {
    ensure_live_node(editor, node)?;
    let preset = motion::find_preset(preset_id)
        .ok_or_else(|| format!("unknown motion preset: '{preset_id}'"))?;
    let clip = (preset.build)();
    set_motion(editor, node, &clip)
}

/// Evaluate `node`'s attached [`MotionClip`] at `time_ms`, returning `None`
/// when the node has no motion clip.
#[must_use]
pub fn evaluate_motion(editor: &Editor, node: NodeId, time_ms: f32) -> Option<FramePose> {
    let clip = read_motion(editor, node)?;
    Some(motion::evaluate(&clip, time_ms))
}

/// Export `node`'s attached [`MotionClip`] as code for `target`, returning
/// `None` when the node has no motion clip.
#[must_use]
pub fn export_motion(editor: &Editor, node: NodeId, target: MotionExportTarget) -> Option<String> {
    let clip = read_motion(editor, node)?;
    let name = editor
        .document()
        .get(node, NAME)
        .map(doc::jsx::unquote)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| clip.name.clone());
    Some(motion::export_animation(&clip, &name, target))
}

fn ensure_live_node(editor: &Editor, node: NodeId) -> Result<(), String> {
    if node == ROOT || !editor.is_live(node) {
        return Err(format!("node {node} does not exist"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use motion::{Easing, Keyframe, TrackProp};
    use vector::{Arrowhead, LineCap, LineJoin};

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn seed_node(editor: &mut Editor, name: &str) -> NodeId {
        let applied = editor
            .run(Command::Insert {
                parent: ROOT,
                place: Place::Last,
                props: vec![
                    (TAG.to_string(), "div".to_string()),
                    (NAME.to_string(), name.to_string()),
                    (
                        crate::layout::CLASS.to_string(),
                        "w-[100px] h-[100px] bg-[#3B82F6]".to_string(),
                    ),
                ],
            })
            .expect("insert node");
        applied
            .ops
            .iter()
            .find_map(|op| match op {
                Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .expect("node id")
    }

    #[test]
    fn build_shape_covers_all_six_kinds_and_rejects_invalid() {
        for kind in ["rect", "ellipse", "polygon", "star", "wave", "heart"] {
            let p = build_shape(kind, 120.0, 80.0, None).expect("shape");
            assert!(!p.is_empty(), "shape {kind} must not be empty");
            let b = p.bounds().expect("bounds");
            assert!(b[2] > 0.0 && b[3] > 0.0, "shape {kind} bounds: {b:?}");
        }
        let oct = build_shape("polygon", 100.0, 100.0, Some(8)).expect("octagon");
        assert_eq!(oct.subpaths[0].anchors.len(), 8);
        let six_star = build_shape("star", 100.0, 100.0, Some(6)).expect("6-star");
        assert_eq!(six_star.subpaths[0].anchors.len(), 12);

        assert!(build_shape("triangle_unknown", 50.0, 50.0, None).is_none());
        assert!(build_shape("rect", -10.0, 50.0, None).is_none());
        assert!(build_shape("rect", f32::NAN, 50.0, None).is_none());
    }

    #[test]
    fn vector_path_edit_undo_redo_and_clear() {
        let mut editor = Editor::new(1);
        let node = seed_node(&mut editor, "Badge");
        assert_eq!(read_path(&editor, node), None);

        let mut path = build_shape("rect", 100.0, 60.0, None).expect("rect");
        let cmd = set_path(&editor, node, &path).expect("set_path");
        editor.run(cmd).expect("apply set_path");
        assert_eq!(read_path(&editor, node), Some(path.clone()));

        editor.clear_history();

        // Move an anchor and write back; undo restores previous geometry.
        assert!(path.move_anchor(0, 1, [140.0, 0.0]));
        let edit_cmd = set_path(&editor, node, &path).expect("edit path");
        editor.run(edit_cmd).expect("apply edit");
        assert_eq!(
            read_path(&editor, node).unwrap().subpaths[0].anchors[1].pos,
            [140.0, 0.0]
        );

        editor.undo().expect("undo edit");
        assert_eq!(
            read_path(&editor, node).unwrap().subpaths[0].anchors[1].pos,
            [100.0, 0.0]
        );
        editor.redo().expect("redo edit");
        assert_eq!(
            read_path(&editor, node).unwrap().subpaths[0].anchors[1].pos,
            [140.0, 0.0]
        );

        editor.clear_history();
        let clear_cmd = clear_path(&editor, node).expect("clear_path");
        editor.run(clear_cmd).expect("apply clear");
        assert_eq!(read_path(&editor, node), None);
        editor.undo().expect("undo clear");
        assert!(read_path(&editor, node).is_some());

        assert!(set_path(&editor, ROOT, &path).is_err());
        assert!(clear_path(&editor, 999_999).is_err());
    }

    #[test]
    fn boolean_op_and_stroke_outline_work_and_undo() {
        let mut editor = Editor::new(1);
        let a = seed_node(&mut editor, "Square A");
        let b = seed_node(&mut editor, "Square B");

        let rect_a = VectorPath::rect(100.0, 100.0, 0.0);
        let mut rect_b = VectorPath::rect(100.0, 100.0, 0.0);
        rect_b.translate(50.0, 50.0);

        let cmd_a = set_path(&editor, a, &rect_a).expect("set a");
        editor.run(cmd_a).expect("apply a");
        let cmd_b = set_path(&editor, b, &rect_b).expect("set b");
        editor.run(cmd_b).expect("apply b");

        // Non-destructive keep_inputs=true creates a sibling and preserves a & b.
        let kept = apply_boolean(&mut editor, a, b, BoolOp::Intersect, true).expect("intersect");
        assert_ne!(kept.node, a);
        assert_ne!(kept.node, b);
        assert!((kept.area - 2500.0).abs() < 5.0, "area = {}", kept.area);
        assert!(!kept.svg_d.is_empty());
        assert!(editor.is_live(b));

        // Destructive keep_inputs=false writes onto a and removes b.
        let sub = apply_boolean(&mut editor, a, b, BoolOp::Subtract, false).expect("subtract");
        assert_eq!(sub.node, a);
        assert!((sub.area - 7500.0).abs() < 5.0, "area = {}", sub.area);
        assert!(!editor.is_live(b));

        // Stroke style round-trip and outline_stroke converts an open line into a filled rect.
        let line_node = seed_node(&mut editor, "Divider");
        let line = vector::parse_svg_d("M0 0 L100 0").expect("line");
        let set_line = set_path(&editor, line_node, &line).expect("set line");
        editor.run(set_line).expect("apply line");

        let style = StrokeStyle {
            width: 10.0,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 4.0,
            dash: Vec::new(),
            dash_offset: 0.0,
            start_arrow: Arrowhead::None,
            end_arrow: Arrowhead::None,
        };
        let set_style = set_stroke_style(&editor, line_node, &style).expect("set style");
        editor.run(set_style).expect("apply style");
        assert_eq!(read_stroke_style(&editor, line_node), style);

        editor.clear_history();
        let outline_cmd = outline_stroke(&editor, line_node).expect("outline_stroke");
        editor.run(outline_cmd).expect("apply outline");
        let outlined = read_path(&editor, line_node).expect("outlined path");
        assert!(outlined.subpaths[0].closed);
        let outlined_area = vector::tessellate_fill(&outlined, 0.25).area();
        assert!(
            (outlined_area - 1000.0).abs() < 5.0,
            "outlined area = {outlined_area}"
        );
        // Explicit stroke style was cleared on outline, and undo restores both.
        editor.undo().expect("undo outline");
        assert_eq!(read_stroke_style(&editor, line_node), style);
        assert!(!read_path(&editor, line_node).unwrap().subpaths[0].closed);
    }

    #[test]
    fn motion_preset_keyframes_evaluation_and_all_exports() {
        let mut editor = Editor::new(1);
        let node = seed_node(&mut editor, "Hero Card");
        assert_eq!(read_motion(&editor, node), None);
        assert_eq!(evaluate_motion(&editor, node, 0.0), None);
        assert_eq!(
            export_motion(&editor, node, MotionExportTarget::CssKeyframes),
            None
        );

        let preset_cmd = apply_motion_preset(&editor, node, "fade_up").expect("fade_up");
        editor.run(preset_cmd).expect("apply fade_up");

        let mut clip = read_motion(&editor, node).expect("clip");
        assert_eq!(clip.name, "Fade Up");
        assert_eq!(clip.duration_ms, 600);

        let pose_start = evaluate_motion(&editor, node, 0.0).expect("pose 0");
        assert!((pose_start.dy - 24.0).abs() < 1e-4);
        assert_eq!(pose_start.opacity, Some(0.0));

        let pose_end = evaluate_motion(&editor, node, 600.0).expect("pose 600");
        assert!(pose_end.dy.abs() < 1e-4);
        assert_eq!(pose_end.opacity, Some(1.0));

        // Upsert a custom rotation keyframe track and verify undo.
        editor.clear_history();
        clip.upsert_keyframe(TrackProp::Rotation, Keyframe::new(0, 0.0, Easing::Linear));
        clip.upsert_keyframe(
            TrackProp::Rotation,
            Keyframe::new(600, 90.0, Easing::Linear),
        );
        let update_cmd = set_motion(&editor, node, &clip).expect("set_motion");
        editor.run(update_cmd).expect("apply update");

        let pose_mid = evaluate_motion(&editor, node, 300.0).expect("pose 300");
        assert!((pose_mid.rotation_deg - 45.0).abs() < 1e-3);

        // Export to all 3 targets.
        let css = export_motion(&editor, node, MotionExportTarget::CssKeyframes).expect("css");
        assert!(css.contains("@keyframes hero-card"));
        let framer =
            export_motion(&editor, node, MotionExportTarget::FramerMotion).expect("framer");
        assert!(framer.contains("<motion.div"));
        let swift = export_motion(&editor, node, MotionExportTarget::SwiftUI).expect("swift");
        assert!(swift.contains("HeroCard()"));

        // Undo reverts the rotation track, clear removes motion completely.
        editor.undo().expect("undo update");
        assert_eq!(
            evaluate_motion(&editor, node, 300.0).unwrap().rotation_deg,
            0.0
        );

        editor.clear_history();
        let clr = clear_motion(&editor, node).expect("clear_motion");
        editor.run(clr).expect("apply clear");
        assert_eq!(read_motion(&editor, node), None);

        assert!(apply_motion_preset(&editor, node, "unknown_preset").is_err());
        assert!(set_motion(&editor, ROOT, &clip).is_err());
    }
}
