//! Keyframe motion MCP tools (Wave 2, D-104).
//!
//! Split from `vector_motion.rs` to keep every module well below the 800-line cap:
//! - `set_keyframes` (write, supports `dryRun`)
//! - `preview_motion_frame` (read)

use crdt::NodeId;
use motion::{Easing, FramePose, Keyframe, MotionClip, MotionExportTarget, TrackProp};
use serde_json::{Value, json};

use super::document::{finish, live, node_arg};
use super::vector_parse::{optional_bool, optional_str, parse_finite_f32, stage_set_prop};
use crate::Host;
use crate::diff::Diff;
use crate::tool::{Scope, Tool, ToolError, ToolResult};

#[must_use]
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "set_keyframes",
            mutates: true,
            scope: Scope::Document,
            description: "Attach, update, or clear a keyframe motion clip on a node using \
                          a built-in preset, clip settings, custom keyframes, or keyframe \
                          removal. Supports dryRun previews.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer", "description": "Target node id." },
                    "preset": { "type": "string", "description": "Built-in motion preset id." },
                    "name": { "type": "string" },
                    "duration_ms": { "type": "integer", "minimum": 50, "maximum": 600000 },
                    "fps": { "type": "integer", "minimum": 1, "maximum": 240 },
                    "looping": { "type": "boolean" },
                    "autoplay": { "type": "boolean" },
                    "keyframes": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "prop": { "type": "string" },
                                "time_ms": { "type": "integer", "minimum": 0 },
                                "value": { "type": "number" },
                                "easing": {},
                            },
                            "required": ["prop", "time_ms", "value"],
                            "additionalProperties": false,
                        },
                    },
                    "remove_keyframe": {
                        "type": "object",
                        "properties": {
                            "prop": { "type": "string" },
                            "time_ms": { "type": "integer", "minimum": 0 },
                        },
                        "required": ["prop", "time_ms"],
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
            name: "preview_motion_frame",
            mutates: false,
            scope: Scope::Document,
            description: "Evaluate a node's keyframe motion clip at time_ms to inspect its \
                          resolved FramePose, and optionally export animation code for \
                          css, framer, or swiftui.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer", "description": "Target node id." },
                    "time_ms": { "type": "number", "description": "Evaluation timestamp in ms." },
                    "export_target": { "type": "string", "enum": ["css", "framer", "swiftui"] },
                },
                "required": ["node", "time_ms"],
                "additionalProperties": false,
            }),
        },
    ]
}

pub(super) fn set_keyframes<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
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
            motion::PROP_KEY,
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
                "name": Value::Null,
                "duration_ms": 0,
                "track_count": 0,
                "keyframe_count": 0,
                "cleared": true,
                "version": last_version,
            }),
        );
    }

    let mut touched = false;
    let mut clip = match optional_str(args, "preset")? {
        Some(id) => {
            touched = true;
            let preset = motion::find_preset(id).ok_or_else(|| ToolError::BadParameter {
                parameter: "preset",
                expected: "a built-in motion preset id (fade_up, spring_pop, float_loop, pulse_glow, slide_reveal, card_tilt)",
                got: id.to_owned(),
            })?;
            (preset.build)()
        }
        None => read_existing_motion(host.document(), node).unwrap_or_default(),
    };

    if let Some(name) = optional_str(args, "name")? {
        touched = true;
        clip.name = name.to_owned();
    }
    if let Some(v) = args.get("duration_ms") {
        touched = true;
        let ms = v.as_u64().ok_or_else(|| ToolError::BadParameter {
            parameter: "duration_ms",
            expected: "an integer duration in milliseconds",
            got: v.to_string(),
        })?;
        clip.duration_ms = ms.min(u64::from(u32::MAX)) as u32;
    }
    if let Some(v) = args.get("fps") {
        touched = true;
        let fps = v.as_u64().ok_or_else(|| ToolError::BadParameter {
            parameter: "fps",
            expected: "an integer frame rate",
            got: v.to_string(),
        })?;
        clip.fps = fps.min(u64::from(u32::MAX)) as u32;
    }
    if let Some(looping) = optional_bool(args, "looping")? {
        touched = true;
        clip.looping = looping;
    }
    if let Some(autoplay) = optional_bool(args, "autoplay")? {
        touched = true;
        clip.autoplay = autoplay;
    }

    if let Some(v) = args.get("keyframes") {
        touched = true;
        let arr = v.as_array().ok_or_else(|| ToolError::BadParameter {
            parameter: "keyframes",
            expected: "an array of { prop, time_ms, value, easing? } objects",
            got: v.to_string(),
        })?;
        for item in arr {
            let (prop, kf) = parse_keyframe(item)?;
            clip.upsert_keyframe(prop, kf);
        }
    }

    if let Some(v) = args.get("remove_keyframe") {
        touched = true;
        let obj = v.as_object().ok_or_else(|| ToolError::BadParameter {
            parameter: "remove_keyframe",
            expected: "an object { prop, time_ms }",
            got: v.to_string(),
        })?;
        let prop_raw =
            obj.get("prop")
                .and_then(Value::as_str)
                .ok_or_else(|| ToolError::BadParameter {
                    parameter: "remove_keyframe",
                    expected: "a string prop name",
                    got: v.to_string(),
                })?;
        let prop = parse_track_prop(prop_raw, "remove_keyframe")?;
        let time_ms =
            obj.get("time_ms")
                .and_then(Value::as_u64)
                .ok_or_else(|| ToolError::BadParameter {
                    parameter: "remove_keyframe",
                    expected: "a non-negative integer time_ms",
                    got: v.to_string(),
                })?;
        clip.remove_keyframe(prop, time_ms.min(u64::from(u32::MAX)) as u32);
    }

    if !touched {
        return Err(ToolError::BadParameter {
            parameter: "preset",
            expected: "a preset, keyframes, clip settings, remove_keyframe, or clear",
            got: "none".to_owned(),
        });
    }

    let clip = clip.clamped();
    let track_count = clip.tracks.len();
    let keyframe_count: usize = clip.tracks.iter().map(|t| t.keyframes.len()).sum();

    let mut ops = Vec::new();
    let mut diff = Diff::new();
    let mut last_version = 0_u64;
    stage_set_prop(
        host,
        node,
        motion::PROP_KEY,
        clip.encode(),
        &mut ops,
        &mut diff,
        &mut last_version,
    );

    finish(
        host,
        ops,
        diff,
        args,
        json!({
            "node": node,
            "name": clip.name,
            "duration_ms": clip.duration_ms,
            "track_count": track_count,
            "keyframe_count": keyframe_count,
            "cleared": false,
            "version": last_version,
        }),
    )
}

pub(super) fn preview_motion_frame<H: Host>(
    host: &H,
    args: &Value,
) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    live(host.document(), node)?;

    let time_val = args.get("time_ms").ok_or(ToolError::MissingParameter {
        parameter: "time_ms",
    })?;
    let time_ms = parse_finite_f32(time_val, "time_ms")?;

    let target = match optional_str(args, "export_target")? {
        None => None,
        Some("css") => Some(MotionExportTarget::CssKeyframes),
        Some("framer") => Some(MotionExportTarget::FramerMotion),
        Some("swiftui") => Some(MotionExportTarget::SwiftUI),
        Some(other) => {
            return Err(ToolError::BadParameter {
                parameter: "export_target",
                expected: "one of css, framer, swiftui",
                got: other.to_owned(),
            });
        }
    };

    let clip = read_existing_motion(host.document(), node);
    let (has_motion, pose, code) = if let Some(ref c) = clip {
        let pose = motion::evaluate(c, time_ms);
        let code = target.map(|t| {
            let elem = host
                .document()
                .get(node, "prop:name")
                .map(doc::jsx::unquote)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| c.name.clone());
            motion::export_animation(c, &elem, t)
        });
        (true, pose, code)
    } else {
        (false, FramePose::identity(), None)
    };

    let mut payload = json!({
        "node": node,
        "time_ms": time_ms,
        "has_motion": has_motion,
        "pose": pose_json(pose),
    });
    if let Some(code_str) = code {
        payload["code"] = json!(code_str);
    }
    Ok(ToolResult::read(payload))
}

fn pose_json(pose: FramePose) -> Value {
    json!({
        "dx": pose.dx,
        "dy": pose.dy,
        "width": pose.width,
        "height": pose.height,
        "rotation_deg": pose.rotation_deg,
        "scale": pose.scale,
        "opacity": pose.opacity,
        "radius": pose.radius,
        "blur": pose.blur,
        "shader_speed": pose.shader_speed,
        "shader_param0": pose.shader_param0,
    })
}

fn read_existing_motion(doc: &crdt::Document, node: NodeId) -> Option<MotionClip> {
    let raw = doc.get(node, motion::PROP_KEY)?;
    let clean = doc::jsx::unquote(raw);
    if clean.trim().is_empty() {
        return None;
    }
    MotionClip::decode(&clean).ok()
}

fn parse_keyframe(val: &Value) -> Result<(TrackProp, Keyframe), ToolError> {
    let obj = val.as_object().ok_or_else(|| ToolError::BadParameter {
        parameter: "keyframes",
        expected: "a keyframe object { prop, time_ms, value, easing? }",
        got: val.to_string(),
    })?;
    let prop_raw =
        obj.get("prop")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::BadParameter {
                parameter: "keyframes",
                expected: "a string prop name",
                got: val.to_string(),
            })?;
    let prop = parse_track_prop(prop_raw, "keyframes")?;
    let time_ms = obj
        .get("time_ms")
        .and_then(Value::as_u64)
        .ok_or_else(|| ToolError::BadParameter {
            parameter: "keyframes",
            expected: "a non-negative integer time_ms",
            got: val.to_string(),
        })?
        .min(u64::from(u32::MAX)) as u32;
    let value = obj
        .get("value")
        .ok_or_else(|| ToolError::BadParameter {
            parameter: "keyframes",
            expected: "a finite numeric value",
            got: val.to_string(),
        })
        .and_then(|v| parse_finite_f32(v, "keyframes"))?;
    let easing = match obj.get("easing") {
        None => Easing::EaseOut,
        Some(ev) => parse_easing(ev)?,
    };
    Ok((prop, Keyframe::new(time_ms, value, easing)))
}

fn parse_track_prop(raw: &str, parameter: &'static str) -> Result<TrackProp, ToolError> {
    let norm: String = raw
        .chars()
        .filter(|c| !matches!(c, '_' | '-' | ' '))
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match norm.as_str() {
        "x" => Ok(TrackProp::X),
        "y" => Ok(TrackProp::Y),
        "width" | "w" => Ok(TrackProp::Width),
        "height" | "h" => Ok(TrackProp::Height),
        "rotation" | "rotate" => Ok(TrackProp::Rotation),
        "scale" => Ok(TrackProp::Scale),
        "opacity" => Ok(TrackProp::Opacity),
        "radius" | "borderradius" => Ok(TrackProp::Radius),
        "blur" => Ok(TrackProp::Blur),
        "shaderspeed" => Ok(TrackProp::ShaderSpeed),
        "shaderparam0" => Ok(TrackProp::ShaderParam0),
        _ => Err(ToolError::BadParameter {
            parameter,
            expected: "one of x, y, width, height, rotation, scale, opacity, radius, blur, shader_speed, shader_param0",
            got: raw.to_owned(),
        }),
    }
}

fn parse_easing(val: &Value) -> Result<Easing, ToolError> {
    if let Some(s) = val.as_str() {
        let norm: String = s
            .trim()
            .chars()
            .map(|c| {
                if c == '-' || c == ' ' {
                    '_'
                } else {
                    c.to_ascii_lowercase()
                }
            })
            .collect();
        return match norm.as_str() {
            "linear" => Ok(Easing::Linear),
            "ease_in" | "easein" => Ok(Easing::EaseIn),
            "ease_out" | "easeout" => Ok(Easing::EaseOut),
            "ease_in_out" | "easeinout" => Ok(Easing::EaseInOut),
            "apple_ease" | "ease" => Ok(Easing::apple_ease()),
            "snappy_spring" | "spring" => Ok(Easing::snappy_spring()),
            "bouncy_spring" => Ok(Easing::bouncy_spring()),
            "gentle_spring" => Ok(Easing::gentle_spring()),
            "step_end" | "step" => Ok(Easing::StepEnd),
            _ => Err(ToolError::BadParameter {
                parameter: "keyframes",
                expected: "an easing name or Easing object",
                got: s.to_owned(),
            }),
        };
    }
    if let Ok(parsed) = serde_json::from_value::<Easing>(val.clone()) {
        return Ok(parsed);
    }
    if let Some(obj) = val.as_object() {
        if let Some(arr) = obj.get("cubic_bezier").and_then(Value::as_array)
            && arr.len() == 4
        {
            let x1 = parse_finite_f32(&arr[0], "keyframes")?;
            let y1 = parse_finite_f32(&arr[1], "keyframes")?;
            let x2 = parse_finite_f32(&arr[2], "keyframes")?;
            let y2 = parse_finite_f32(&arr[3], "keyframes")?;
            return Ok(Easing::CubicBezier(x1, y1, x2, y2));
        }
        if let Some(sp) = obj.get("spring").and_then(Value::as_object) {
            let stiffness = sp
                .get("stiffness")
                .map_or(Ok(380.0), |v| parse_finite_f32(v, "keyframes"))?;
            let damping = sp
                .get("damping")
                .map_or(Ok(28.0), |v| parse_finite_f32(v, "keyframes"))?;
            let mass = sp
                .get("mass")
                .map_or(Ok(1.0), |v| parse_finite_f32(v, "keyframes"))?;
            return Ok(Easing::Spring {
                stiffness,
                damping,
                mass,
            });
        }
    }
    Err(ToolError::BadParameter {
        parameter: "keyframes",
        expected: "an easing preset string, cubic_bezier, or spring object",
        got: val.to_string(),
    })
}
