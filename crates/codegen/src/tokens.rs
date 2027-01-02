//! W3C Design Tokens Community Group (DTCG) JSON emitter and WGSL shader emitter.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crdt::{Document, NodeId};
use doc::theme::{Namespace, Theme};
use serde_json::{Map, Value, json};

use crate::palette::{color_to_hex_alpha, color_to_rgba_f32, format_num};
use crate::style::{
    ParsedStyle, extract_theme, finalize_output, node_name, unquote_prop, visible_children,
};
use crate::{CodeOutput, CodeTarget, EmitOptions};

/// Emit W3C DTCG design tokens JSON from the document's `@theme` node, falling
/// back to palette extraction from the subtree when no `@theme` block exists.
pub(crate) fn emit_tokens_dtcg(doc: &Document, root: NodeId, opts: &EmitOptions) -> CodeOutput {
    let theme = extract_theme(doc);
    let mut warnings = Vec::new();
    let mut root_map: Map<String, Value> = Map::new();

    let tokens = theme.tokens();
    if !tokens.is_empty() {
        let mut grouped: BTreeMap<&'static str, Map<String, Value>> = BTreeMap::new();
        for (ns, name, value) in tokens {
            let (group, dtcg_type) = dtcg_category(ns);
            let mut entry = Map::new();
            entry.insert("$type".to_string(), Value::String(dtcg_type.to_string()));
            entry.insert("$value".to_string(), dtcg_value(ns, value));
            grouped
                .entry(group)
                .or_default()
                .insert(name.to_string(), Value::Object(entry));
        }
        for (group, entries) in grouped {
            root_map.insert(group.to_string(), Value::Object(entries));
        }
    } else {
        warnings.push(
            "no @theme node found; extracted fallback palette tokens from subtree".to_string(),
        );
        let palette = extract_subtree_palette(doc, root, &theme, opts.max_depth);
        let mut color_group = Map::new();
        for (idx, hex) in palette.into_iter().enumerate() {
            let mut entry = Map::new();
            entry.insert("$type".to_string(), Value::String("color".to_string()));
            entry.insert("$value".to_string(), Value::String(hex));
            color_group.insert(format!("palette-{}", idx + 1), Value::Object(entry));
        }
        if !color_group.is_empty() {
            root_map.insert("color".to_string(), Value::Object(color_group));
        }
    }

    let json_text =
        serde_json::to_string_pretty(&Value::Object(root_map)).unwrap_or_else(|_| "{}".to_string());
    let code = format!("{json_text}\n");
    finalize_output(CodeTarget::TokensDtcg, code, warnings, opts.max_bytes)
}

/// Emit WGSL shader source for `root` (or the first descendant carrying
/// `prop:shader`), or a clean starter WGSL fill template using the node's
/// primary color when no shader is attached.
pub(crate) fn emit_wgsl(doc: &Document, root: NodeId, opts: &EmitOptions) -> CodeOutput {
    let theme = extract_theme(doc);
    let mut warnings = Vec::new();

    if let Some((shader_node, raw_shader)) = find_shader_prop(doc, root, opts.max_depth) {
        let label = node_name(doc, shader_node).unwrap_or_else(|| format!("node-{shader_node}"));
        let code = format_attached_shader(&label, &raw_shader);
        return finalize_output(CodeTarget::Wgsl, code, warnings, opts.max_bytes);
    }

    warnings
        .push("no prop:shader attached in subtree; emitted starter WGSL fill template".to_string());
    let primary_color = find_primary_color(doc, root, &theme, opts.max_depth)
        .unwrap_or_else(|| "#3B82F6".to_string());
    let [r, g, b, a] = color_to_rgba_f32(&primary_color).unwrap_or([0.231, 0.510, 0.965, 1.0]);
    let label = node_name(doc, root).unwrap_or_else(|| format!("node-{root}"));

    let code = format!(
        "// Fresh WGSL Starter Fill Template (node: {label})\n\
         // Primary fill color: {primary_color}\n\
         // Uniform buffer layout matches Fresh's 256-byte u_params[16] contract.\n\n\
         struct ShaderUniforms {{\n\
         \x20   resolution: vec2<f32>,\n\
         \x20   time: f32,\n\
         \x20   _pad: f32,\n\
         \x20   u_params: array<vec4<f32>, 16>,\n\
         }};\n\n\
         @group(0) @binding(0)\n\
         var<uniform> uniforms: ShaderUniforms;\n\n\
         struct VertexOut {{\n\
         \x20   @builtin(position) position: vec4<f32>,\n\
         \x20   @location(0) uv: vec2<f32>,\n\
         }};\n\n\
         @fragment\n\
         fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {{\n\
         \x20   let base_color = vec4<f32>({r:.3}, {g:.3}, {b:.3}, {a:.3});\n\
         \x20   let wave = 0.5 + 0.5 * sin(uniforms.time + in.uv.x * 6.28318);\n\
         \x20   let speed = max(uniforms.u_params[0].x, 1.0);\n\
         \x20   let tint = mix(base_color.rgb * 0.85, base_color.rgb * 1.15, wave * clamp(speed, 0.0, 1.0));\n\
         \x20   return vec4<f32>(tint, base_color.a);\n\
         }}\n"
    );

    finalize_output(CodeTarget::Wgsl, code, warnings, opts.max_bytes)
}

fn dtcg_category(ns: Namespace) -> (&'static str, &'static str) {
    match ns {
        Namespace::Color => ("color", "color"),
        Namespace::Spacing => ("spacing", "dimension"),
        Namespace::Text => ("fontSize", "dimension"),
        Namespace::Font => ("fontFamily", "fontFamily"),
        Namespace::FontWeight => ("fontWeight", "fontWeight"),
        Namespace::Tracking => ("letterSpacing", "dimension"),
        Namespace::Leading => ("lineHeight", "dimension"),
        Namespace::Radius => ("radius", "dimension"),
        Namespace::Shadow => ("shadow", "shadow"),
        Namespace::InsetShadow => ("insetShadow", "shadow"),
        Namespace::DropShadow => ("dropShadow", "shadow"),
        Namespace::Blur => ("blur", "dimension"),
        Namespace::Breakpoint => ("breakpoint", "dimension"),
        Namespace::Container => ("container", "dimension"),
        Namespace::Aspect => ("aspect", "number"),
        Namespace::Ease => ("easing", "cubicBezier"),
    }
}

fn dtcg_value(ns: Namespace, raw: &str) -> Value {
    match ns {
        Namespace::FontWeight => raw
            .trim()
            .parse::<u64>()
            .map(Value::from)
            .unwrap_or_else(|_| Value::String(raw.to_string())),
        Namespace::Shadow | Namespace::InsetShadow | Namespace::DropShadow => {
            parse_shadow_dtcg(raw)
        }
        _ => Value::String(raw.to_string()),
    }
}

fn parse_shadow_dtcg(raw: &str) -> Value {
    let first = raw.split("),").next().unwrap_or(raw);
    let mut lengths = Vec::new();
    let mut color = "#000000".to_string();
    for tok in first.split_whitespace() {
        if tok.starts_with("rgb") || tok.starts_with('#') {
            if let Some(idx) = first.find(tok) {
                let c = first[idx..].trim();
                color = if c.starts_with("rgb") && !c.ends_with(')') {
                    format!("{c})")
                } else {
                    c.to_string()
                };
            }
            break;
        }
        lengths.push(tok.to_string());
    }
    json!({
        "color": color,
        "offsetX": lengths.first().cloned().unwrap_or_else(|| "0px".to_string()),
        "offsetY": lengths.get(1).cloned().unwrap_or_else(|| "0px".to_string()),
        "blur": lengths.get(2).cloned().unwrap_or_else(|| "0px".to_string()),
        "spread": lengths.get(3).cloned().unwrap_or_else(|| "0px".to_string()),
    })
}

fn extract_subtree_palette(
    doc: &Document,
    root: NodeId,
    theme: &Theme,
    max_depth: usize,
) -> Vec<String> {
    let mut seen = BTreeSet::new();
    collect_palette(doc, root, theme, 0, max_depth, &mut seen);
    seen.into_iter().collect()
}

fn collect_palette(
    doc: &Document,
    node: NodeId,
    theme: &Theme,
    depth: usize,
    max_depth: usize,
    seen: &mut BTreeSet<String>,
) {
    if depth >= max_depth {
        return;
    }
    if let Some(cls) = doc.get(node, "class") {
        let style = ParsedStyle::from_class_str(cls, theme);
        for maybe in [
            style.bg_color,
            style.text_color,
            style.border_color,
            style.gradient_from,
            style.gradient_via,
            style.gradient_to,
        ]
        .into_iter()
        .flatten()
        {
            if let Some((hex, _)) = color_to_hex_alpha(&maybe) {
                seen.insert(hex);
            }
        }
    }
    for child in visible_children(doc, node) {
        collect_palette(doc, child, theme, depth + 1, max_depth, seen);
    }
}

fn find_shader_prop(doc: &Document, node: NodeId, max_depth: usize) -> Option<(NodeId, String)> {
    find_shader_recursive(doc, node, 0, max_depth)
}

fn find_shader_recursive(
    doc: &Document,
    node: NodeId,
    depth: usize,
    max_depth: usize,
) -> Option<(NodeId, String)> {
    if depth >= max_depth {
        return None;
    }
    if let Some(raw) = doc.get(node, "prop:shader") {
        let clean = unquote_prop(raw);
        if !clean.trim().is_empty() {
            return Some((node, clean));
        }
    }
    for child in visible_children(doc, node) {
        if let Some(found) = find_shader_recursive(doc, child, depth + 1, max_depth) {
            return Some(found);
        }
    }
    None
}

fn find_primary_color(
    doc: &Document,
    node: NodeId,
    theme: &Theme,
    max_depth: usize,
) -> Option<String> {
    find_color_recursive(doc, node, theme, 0, max_depth)
}

fn find_color_recursive(
    doc: &Document,
    node: NodeId,
    theme: &Theme,
    depth: usize,
    max_depth: usize,
) -> Option<String> {
    if depth >= max_depth {
        return None;
    }
    if let Some(cls) = doc.get(node, "class") {
        let style = ParsedStyle::from_class_str(cls, theme);
        for candidate in [style.bg_color, style.gradient_from, style.text_color]
            .into_iter()
            .flatten()
        {
            if candidate != "transparent" && candidate != "currentColor" {
                return Some(candidate);
            }
        }
    }
    for child in visible_children(doc, node) {
        if let Some(found) = find_color_recursive(doc, child, theme, depth + 1, max_depth) {
            return Some(found);
        }
    }
    None
}

fn format_attached_shader(node_label: &str, raw: &str) -> String {
    let trimmed = raw.trim();

    // Case 1: raw WGSL source directly stored in `prop:shader`.
    if trimmed.contains("@fragment") || trimmed.contains("fn fs_main") || trimmed.starts_with("//")
    {
        return format!("// Fresh Custom WGSL Shader (node: {node_label})\n{trimmed}\n");
    }

    // Case 2: JSON payload (e.g. from `crates/shaders` serialization).
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        for key in ["wgsl", "source", "code"] {
            if let Some(src) = val.get(key).and_then(Value::as_str)
                && !src.trim().is_empty()
            {
                return format!(
                    "// Fresh Custom WGSL Shader (node: {node_label})\n{}\n",
                    src.trim()
                );
            }
        }
        let preset = val
            .get("preset")
            .or_else(|| val.get("kind"))
            .or_else(|| val.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("custom");
        let mut param_lines = Vec::new();
        if let Some(params) = val.get("params").and_then(Value::as_object) {
            for (idx, (k, v)) in params.iter().enumerate() {
                param_lines.push(format!("//   u_params[{}] -> {k} = {v}", idx / 4));
            }
        } else if let Some(obj) = val.as_object() {
            for (idx, (k, v)) in obj
                .iter()
                .filter(|(k, _)| !matches!(k.as_str(), "preset" | "kind" | "name"))
                .enumerate()
            {
                param_lines.push(format!("//   u_params[{}] -> {k} = {v}", idx / 4));
            }
        }
        return preset_wgsl_scaffold(node_label, preset, &param_lines);
    }

    // Case 3: compact token format ("preset_name key:val ...").
    let mut parts = trimmed.split_whitespace();
    let preset = parts.next().unwrap_or("shader");
    let param_lines: Vec<String> = parts
        .enumerate()
        .map(|(idx, kv)| format!("//   u_params[{}] -> {kv}", idx / 4))
        .collect();
    preset_wgsl_scaffold(node_label, preset, &param_lines)
}

fn preset_wgsl_scaffold(node_label: &str, preset: &str, param_lines: &[String]) -> String {
    let mut header = format!(
        "// Fresh WGSL Shader Scaffold (node: {node_label}, preset: {preset})\n\
         // Packed 256-byte uniform layout: u_params: array<vec4<f32>, 16>\n"
    );
    if !param_lines.is_empty() {
        header.push_str("// Bound parameters:\n");
        for line in param_lines {
            header.push_str(line);
            header.push('\n');
        }
    }
    let scale = format_num(1.0);
    format!(
        "{header}\n\
         struct ShaderUniforms {{\n\
         \x20   resolution: vec2<f32>,\n\
         \x20   time: f32,\n\
         \x20   _pad: f32,\n\
         \x20   u_params: array<vec4<f32>, 16>,\n\
         }};\n\n\
         @group(0) @binding(0)\n\
         var<uniform> uniforms: ShaderUniforms;\n\n\
         struct VertexOut {{\n\
         \x20   @builtin(position) position: vec4<f32>,\n\
         \x20   @location(0) uv: vec2<f32>,\n\
         }};\n\n\
         @fragment\n\
         fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {{\n\
         \x20   let p0 = uniforms.u_params[0];\n\
         \x20   let p1 = uniforms.u_params[1];\n\
         \x20   let t = uniforms.time * max(p0.x, {scale});\n\
         \x20   let c_a = vec3<f32>(0.18, 0.45, 0.96);\n\
         \x20   let c_b = vec3<f32>(0.55, 0.25, 0.92);\n\
         \x20   let mix_k = 0.5 + 0.5 * sin(in.uv.x * 3.14159 + in.uv.y * 2.0 + t + p1.x);\n\
         \x20   return vec4<f32>(mix(c_a, c_b, mix_k), 1.0);\n\
         }}\n"
    )
}
