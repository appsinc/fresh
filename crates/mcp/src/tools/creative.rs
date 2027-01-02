//! Creative editor MCP tools (Wave 1, D-020 / D-104).
//!
//! Seven document-scoped tools covering live GPU shaders, non-destructive photo
//! grading, multi-target code export, and HTML/CSS/Tailwind snippet import:
//! - `list_shader_presets` (read)
//! - `set_shader` (write, supports `dryRun`)
//! - `list_photo_presets` (read)
//! - `set_photo_grade` (write, supports `dryRun`)
//! - `reset_photo_grade` (write, supports `dryRun`)
//! - `export_code` (read, delegated to `creative_code`)
//! - `import_html_snippet` (write, supports `dryRun`, delegated to `creative_code`)

use crdt::{NodeId, Op};
use photo::{CropRect, PhotoGrade};
use serde_json::{Value, json};
use shaders::ShaderSpec;

use super::creative_code;
use super::document::{finish, live, node_arg, stamp};
use crate::Host;
use crate::diff::{Change, Diff};
use crate::tool::{Scope, Tool, ToolError, ToolResult};

/// Tool descriptors for the 7 creative Wave 1 tools.
#[must_use]
pub(crate) fn tools() -> Vec<Tool> {
    let mut out = vec![
        Tool {
            name: "list_shader_presets",
            mutates: false,
            scope: Scope::Document,
            description: "List all built-in live GPU shader presets with their ids, GPU ids, \
                          categories, animation defaults, and default uniform parameter schemas.",
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "set_shader",
            mutates: true,
            scope: Scope::Document,
            description: "Attach, update, or clear a live GPU shader on a node using either a \
                          built-in preset id or custom WGSL source with @param pragmas. \
                          Supports partial parameter overrides and dryRun previews.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer", "description": "Target node id." },
                    "preset": { "type": "string", "description": "Built-in shader preset id." },
                    "custom_wgsl": { "type": "string", "description": "Custom WGSL fragment shader source." },
                    "animated": { "type": "boolean", "description": "Whether shader time advances." },
                    "speed": { "type": "number", "description": "Playback speed multiplier." },
                    "params": {
                        "type": "object",
                        "description": "Map of parameter name to [f32;4], [f32;2], number, or boolean value.",
                    },
                    "clear": { "type": "boolean", "default": false, "description": "Remove the node's shader." },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["node"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "list_photo_presets",
            mutates: false,
            scope: Scope::Document,
            description: "List all built-in non-destructive film, monochrome, editorial, and \
                          cinema photo grading presets with their ids and descriptions.",
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "set_photo_grade",
            mutates: true,
            scope: Scope::Document,
            description: "Apply a built-in photo preset and/or partial non-destructive grading \
                          adjustments (light, color, effects, before/after split, crop) onto a \
                          node. Merges over the existing grade unless preset is specified.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer", "description": "Target node id." },
                    "preset": { "type": "string", "description": "Built-in photo preset id." },
                    "exposure": { "type": "number", "minimum": -5.0, "maximum": 5.0 },
                    "contrast": { "type": "number", "minimum": -100.0, "maximum": 100.0 },
                    "highlights": { "type": "number", "minimum": -100.0, "maximum": 100.0 },
                    "shadows": { "type": "number", "minimum": -100.0, "maximum": 100.0 },
                    "whites": { "type": "number", "minimum": -100.0, "maximum": 100.0 },
                    "blacks": { "type": "number", "minimum": -100.0, "maximum": 100.0 },
                    "temperature": { "type": "number", "minimum": -100.0, "maximum": 100.0 },
                    "tint": { "type": "number", "minimum": -100.0, "maximum": 100.0 },
                    "vibrance": { "type": "number", "minimum": -100.0, "maximum": 100.0 },
                    "saturation": { "type": "number", "minimum": -100.0, "maximum": 100.0 },
                    "hue": { "type": "number", "minimum": -180.0, "maximum": 180.0 },
                    "clarity": { "type": "number", "minimum": -100.0, "maximum": 100.0 },
                    "sharpen": { "type": "number", "minimum": 0.0, "maximum": 100.0 },
                    "vignette": { "type": "number", "minimum": -100.0, "maximum": 100.0 },
                    "grain": { "type": "number", "minimum": 0.0, "maximum": 100.0 },
                    "fade": { "type": "number", "minimum": 0.0, "maximum": 100.0 },
                    "before_after": { "type": ["number", "null"], "minimum": 0.0, "maximum": 1.0 },
                    "crop": { "type": ["object", "null"] },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["node"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "reset_photo_grade",
            mutates: true,
            scope: Scope::Document,
            description: "Clear the non-destructive photo grade property on a node, restoring \
                          its original ungraded image.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node": { "type": "integer", "description": "Target node id." },
                    "dryRun": { "type": "boolean", "default": false },
                },
                "required": ["node"],
                "additionalProperties": false,
            }),
        },
    ];
    out.extend(creative_code::tools());
    out
}

/// Dispatch one of the 7 creative tools, returning `None` for any other name.
pub(crate) fn call<H: Host>(
    host: &mut H,
    name: &str,
    args: &Value,
) -> Option<Result<ToolResult, ToolError>> {
    match name {
        "list_shader_presets" => Some(list_shader_presets()),
        "set_shader" => Some(set_shader(host, args)),
        "list_photo_presets" => Some(list_photo_presets()),
        "set_photo_grade" => Some(set_photo_grade(host, args)),
        "reset_photo_grade" => Some(reset_photo_grade(host, args)),
        "export_code" => Some(creative_code::export_code(host, args)),
        "import_html_snippet" => Some(creative_code::import_html_snippet(host, args)),
        _ => super::vector_motion::call(host, name, args),
    }
}

fn list_shader_presets() -> Result<ToolResult, ToolError> {
    let presets: Vec<Value> = shaders::all_presets()
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "gpu_id": p.gpu_id,
                "name": p.name,
                "category": p.category,
                "description": p.description,
                "animated": p.animated,
                "params": (p.params)(),
            })
        })
        .collect();
    let count = presets.len();
    Ok(ToolResult::read(json!({
        "count": count,
        "total": count,
        "presets": presets,
    })))
}

fn set_shader<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    live(host.document(), node)?;

    let clear = match args.get("clear") {
        None => false,
        Some(v) => v.as_bool().ok_or_else(|| ToolError::BadParameter {
            parameter: "clear",
            expected: "a boolean",
            got: v.to_string(),
        })?,
    };

    if clear {
        return write_single_prop(
            host,
            node,
            shaders::PROP_KEY,
            String::new(),
            args,
            |version| {
                json!({
                    "node": node,
                    "preset": Value::Null,
                    "cleared": true,
                    "version": version,
                })
            },
        );
    }

    let preset_arg = match args.get("preset") {
        None => None,
        Some(v) => Some(v.as_str().ok_or_else(|| ToolError::BadParameter {
            parameter: "preset",
            expected: "a built-in shader preset id string",
            got: v.to_string(),
        })?),
    };
    let wgsl_arg = match args.get("custom_wgsl") {
        None => None,
        Some(v) => Some(v.as_str().ok_or_else(|| ToolError::BadParameter {
            parameter: "custom_wgsl",
            expected: "a WGSL shader source string",
            got: v.to_string(),
        })?),
    };

    if let (Some(p), Some(_)) = (preset_arg, wgsl_arg)
        && p != "custom"
    {
        return Err(ToolError::BadParameter {
            parameter: "preset",
            expected: "either a built-in preset or custom_wgsl, not both",
            got: p.to_owned(),
        });
    }

    let mut spec = if let Some(wgsl) = wgsl_arg {
        ShaderSpec::from_custom_wgsl(wgsl).map_err(|err| ToolError::BadParameter {
            parameter: "custom_wgsl",
            expected: "valid WGSL fragment shader source",
            got: err.to_string(),
        })?
    } else if let Some(preset_id) = preset_arg {
        ShaderSpec::from_preset(preset_id).ok_or_else(|| ToolError::BadParameter {
            parameter: "preset",
            expected: "a built-in shader preset id (see list_shader_presets)",
            got: preset_id.to_owned(),
        })?
    } else {
        read_existing_shader(host.document(), node).ok_or(ToolError::MissingParameter {
            parameter: "preset",
        })?
    };

    if let Some(v) = args.get("animated") {
        spec.animated = v.as_bool().ok_or_else(|| ToolError::BadParameter {
            parameter: "animated",
            expected: "a boolean",
            got: v.to_string(),
        })?;
    }
    if let Some(v) = args.get("speed") {
        spec.speed = parse_finite_f32(v, "speed")?;
    }
    if let Some(v) = args.get("params") {
        let map = v.as_object().ok_or_else(|| ToolError::BadParameter {
            parameter: "params",
            expected: "an object mapping parameter names to values",
            got: v.to_string(),
        })?;
        let mut entries: Vec<(&String, &Value)> = map.iter().collect();
        entries.sort_by_key(|(k, _)| k.as_str());
        for (param_name, raw_val) in entries {
            let parsed = parse_shader_param_value(raw_val)?;
            if !spec.set_param(param_name, parsed) {
                return Err(ToolError::BadParameter {
                    parameter: "params",
                    expected: "known parameter names for the active shader",
                    got: param_name.clone(),
                });
            }
        }
    }

    let preset_name = spec.preset.clone();
    write_single_prop(host, node, shaders::PROP_KEY, spec.encode(), args, |ver| {
        json!({
            "node": node,
            "preset": preset_name,
            "cleared": false,
            "version": ver,
        })
    })
}

fn list_photo_presets() -> Result<ToolResult, ToolError> {
    let presets: Vec<Value> = photo::all_presets()
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "name": p.name,
                "category": p.category,
                "description": p.description,
            })
        })
        .collect();
    let count = presets.len();
    Ok(ToolResult::read(json!({
        "count": count,
        "total": count,
        "presets": presets,
    })))
}

fn set_photo_grade<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    live(host.document(), node)?;

    let mut touched = false;
    let mut grade = match args.get("preset") {
        Some(v) => {
            touched = true;
            let id = v.as_str().ok_or_else(|| ToolError::BadParameter {
                parameter: "preset",
                expected: "a photo preset id string",
                got: v.to_string(),
            })?;
            let preset = photo::find_preset(id).ok_or_else(|| ToolError::BadParameter {
                parameter: "preset",
                expected: "a built-in photo preset id (see list_photo_presets)",
                got: id.to_owned(),
            })?;
            (preset.grade)()
        }
        None => read_existing_photo_grade(host.document(), node),
    };

    apply_f32_override(args, "exposure", &mut grade.exposure, &mut touched)?;
    apply_f32_override(args, "contrast", &mut grade.contrast, &mut touched)?;
    apply_f32_override(args, "highlights", &mut grade.highlights, &mut touched)?;
    apply_f32_override(args, "shadows", &mut grade.shadows, &mut touched)?;
    apply_f32_override(args, "whites", &mut grade.whites, &mut touched)?;
    apply_f32_override(args, "blacks", &mut grade.blacks, &mut touched)?;
    apply_f32_override(args, "temperature", &mut grade.temperature, &mut touched)?;
    apply_f32_override(args, "tint", &mut grade.tint, &mut touched)?;
    apply_f32_override(args, "vibrance", &mut grade.vibrance, &mut touched)?;
    apply_f32_override(args, "saturation", &mut grade.saturation, &mut touched)?;
    apply_f32_override(args, "hue", &mut grade.hue, &mut touched)?;
    apply_f32_override(args, "clarity", &mut grade.clarity, &mut touched)?;
    apply_f32_override(args, "sharpen", &mut grade.sharpen, &mut touched)?;
    apply_f32_override(args, "vignette", &mut grade.vignette, &mut touched)?;
    apply_f32_override(args, "grain", &mut grade.grain, &mut touched)?;
    apply_f32_override(args, "fade", &mut grade.fade, &mut touched)?;

    if let Some(v) = args.get("before_after") {
        touched = true;
        grade.before_after = if v.is_null() {
            None
        } else {
            Some(parse_finite_f32(v, "before_after")?)
        };
    }

    if let Some(v) = args.get("crop") {
        touched = true;
        grade.crop = if v.is_null() {
            None
        } else {
            let parsed: CropRect =
                serde_json::from_value(v.clone()).map_err(|e| ToolError::BadParameter {
                    parameter: "crop",
                    expected: "a crop rectangle object { x, y, w, h, angle_deg, aspect }",
                    got: e.to_string(),
                })?;
            Some(parsed.clamped())
        };
    }

    if !touched {
        return Err(ToolError::BadParameter {
            parameter: "preset",
            expected: "a preset or at least one photo grade adjustment field",
            got: "none".to_owned(),
        });
    }

    let grade = grade.clamped();
    let encoded = grade.encode();
    let preset = grade.preset.clone();
    let is_identity = grade.is_identity();
    write_single_prop(host, node, photo::PROP_KEY, encoded, args, |version| {
        json!({
            "node": node,
            "preset": preset,
            "is_identity": is_identity,
            "version": version,
        })
    })
}

fn reset_photo_grade<H: Host>(host: &mut H, args: &Value) -> Result<ToolResult, ToolError> {
    let node = node_arg(args, "node")?;
    live(host.document(), node)?;
    write_single_prop(
        host,
        node,
        photo::PROP_KEY,
        String::new(),
        args,
        |version| {
            json!({
                "node": node,
                "cleared": true,
                "version": version,
            })
        },
    )
}

fn write_single_prop<H: Host>(
    host: &mut H,
    node: NodeId,
    key: &str,
    value: String,
    args: &Value,
    payload: impl FnOnce(u64) -> Value,
) -> Result<ToolResult, ToolError> {
    let from = host.document().get(node, key).map(ToOwned::to_owned);
    let op_stamp = stamp(host);
    let mut diff = Diff::new();
    diff.push(Change::SetProperty {
        node,
        key: key.to_owned(),
        from,
        to: value.clone(),
    });
    let ops = vec![Op::SetProperty {
        node,
        key: key.to_owned(),
        value,
        stamp: op_stamp,
    }];
    finish(host, ops, diff, args, payload(op_stamp.lamport))
}

fn read_existing_shader(doc: &crdt::Document, node: NodeId) -> Option<ShaderSpec> {
    let raw = doc.get(node, shaders::PROP_KEY)?;
    let clean = doc::jsx::unquote(raw);
    if clean.trim().is_empty() {
        return None;
    }
    ShaderSpec::decode(&clean).ok()
}

fn read_existing_photo_grade(doc: &crdt::Document, node: NodeId) -> PhotoGrade {
    let Some(raw) = doc.get(node, photo::PROP_KEY) else {
        return PhotoGrade::default();
    };
    let clean = doc::jsx::unquote(raw);
    if clean.trim().is_empty() {
        return PhotoGrade::default();
    }
    PhotoGrade::decode(&clean).unwrap_or_default()
}

fn apply_f32_override(
    args: &Value,
    name: &'static str,
    target: &mut f32,
    touched: &mut bool,
) -> Result<(), ToolError> {
    if let Some(v) = args.get(name) {
        *touched = true;
        *target = parse_finite_f32(v, name)?;
    }
    Ok(())
}

fn parse_finite_f32(val: &Value, parameter: &'static str) -> Result<f32, ToolError> {
    let num = val.as_f64().ok_or_else(|| ToolError::BadParameter {
        parameter,
        expected: "a finite number",
        got: val.to_string(),
    })?;
    if !num.is_finite() {
        return Err(ToolError::BadParameter {
            parameter,
            expected: "a finite number",
            got: val.to_string(),
        });
    }
    Ok(num as f32)
}

fn parse_shader_param_value(val: &Value) -> Result<[f32; 4], ToolError> {
    if let Some(b) = val.as_bool() {
        return Ok([if b { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0]);
    }
    if let Some(n) = val.as_f64() {
        if !n.is_finite() {
            return Err(ToolError::BadParameter {
                parameter: "params",
                expected: "a finite number, boolean, or array of 1 to 4 finite numbers",
                got: val.to_string(),
            });
        }
        return Ok([n as f32, 0.0, 0.0, 0.0]);
    }
    if let Some(arr) = val.as_array() {
        if arr.is_empty() || arr.len() > 4 {
            return Err(ToolError::BadParameter {
                parameter: "params",
                expected: "an array of 1 to 4 finite numbers",
                got: val.to_string(),
            });
        }
        let mut nums = [0.0_f32; 4];
        if arr.len() == 3 {
            nums[3] = 1.0;
        }
        for (slot, item) in nums.iter_mut().zip(arr.iter()) {
            let n = item.as_f64().ok_or_else(|| ToolError::BadParameter {
                parameter: "params",
                expected: "finite numbers inside parameter array",
                got: val.to_string(),
            })?;
            if !n.is_finite() {
                return Err(ToolError::BadParameter {
                    parameter: "params",
                    expected: "finite numbers inside parameter array",
                    got: val.to_string(),
                });
            }
            *slot = n as f32;
        }
        return Ok(nums);
    }
    Err(ToolError::BadParameter {
        parameter: "params",
        expected: "a finite number, boolean, or array of 1 to 4 finite numbers",
        got: val.to_string(),
    })
}
