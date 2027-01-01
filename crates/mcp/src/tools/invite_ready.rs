//! Phase H invite-ready read tools: `export_tokens` and `check_a11y` (0049).
//!
//! Standalone module ready for Stage 2 registration in `tools/mod.rs`. Both
//! tools are read-only document-scoped queries designed for a tight token
//! budget (counts and `total` beside `count` on capped warning lists).

use std::collections::BTreeMap;

use crdt::{Document, NodeId};
use doc::a11y::{
    DEFAULT_FONT_SIZE_PX, MIN_HIT_TARGET_PX, check_contrast, check_hit_target, read_style,
};
use doc::theme::{Namespace, Theme};
use serde_json::{Value, json};

use crate::Host;
use crate::tool::{Scope, Tool, ToolError, ToolResult};

const DEFAULT_A11Y_LIMIT: usize = 50;
const MAX_A11Y_LIMIT: usize = 200;

/// Tool descriptors for `export_tokens` and `check_a11y`.
#[must_use]
pub(crate) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "export_tokens",
            mutates: false,
            scope: Scope::Document,
            description: "Export the document's design tokens as CSS custom properties, \
                          a Tailwind v4 @theme block, or a Tailwind JS config object. \
                          Output is sorted deterministically by namespace and name.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "format": {
                        "type": "string",
                        "enum": ["css", "tailwind-v4", "tailwind-config"],
                        "default": "css",
                        "description": "Output format for the exported tokens.",
                    },
                },
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "check_a11y",
            mutates: false,
            scope: Scope::Document,
            description: "Run WCAG 2.1 AA contrast checks and interactive hit-target \
                          size checks across live nodes in the document. Warning lists \
                          are capped with `total` beside `count`.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "minTarget": {
                        "type": "number",
                        "default": 44,
                        "description": "Minimum interactive hit-target width/height in pixels.",
                    },
                    "limit": {
                        "type": "integer",
                        "default": 50,
                        "maximum": 200,
                        "description": "Maximum warnings returned per category (hard-capped at 200).",
                    },
                },
                "additionalProperties": false,
            }),
        },
    ]
}

/// Dispatch `export_tokens` or `check_a11y`, returning `None` for other names.
pub(crate) fn call<H: Host>(
    host: &mut H,
    name: &str,
    args: &Value,
) -> Option<Result<ToolResult, ToolError>> {
    match name {
        "export_tokens" => Some(export_tokens(host, args)),
        "check_a11y" => Some(check_a11y(host, args)),
        _ => None,
    }
}

fn export_tokens<H: Host>(host: &H, args: &Value) -> Result<ToolResult, ToolError> {
    let carried = super::theme::document_theme(host.document());
    let theme = match carried.as_ref() {
        Some(theme) => theme,
        None => host.theme().ok_or(ToolError::NoTheme)?,
    };
    let format = args.get("format").and_then(Value::as_str).unwrap_or("css");
    let content = match format {
        "css" => format_css_variables(theme),
        "tailwind-v4" => format_tailwind_v4(theme),
        "tailwind-config" => format_tailwind_config(theme),
        other => {
            return Err(ToolError::BadParameter {
                parameter: "format",
                expected: "one of css, tailwind-v4, tailwind-config",
                got: other.to_owned(),
            });
        }
    };
    let token_count = theme.tokens().len();
    Ok(ToolResult::read(json!({
        "format": format,
        "tokenCount": token_count,
        "content": content,
    })))
}

fn check_a11y<H: Host>(host: &H, args: &Value) -> Result<ToolResult, ToolError> {
    let min_target = match args.get("minTarget") {
        None => MIN_HIT_TARGET_PX,
        Some(val) => {
            let num = val.as_f64().ok_or_else(|| ToolError::BadParameter {
                parameter: "minTarget",
                expected: "a positive number in pixels",
                got: val.to_string(),
            })?;
            if !num.is_finite() || num <= 0.0 {
                return Err(ToolError::BadParameter {
                    parameter: "minTarget",
                    expected: "a positive finite number in pixels",
                    got: val.to_string(),
                });
            }
            num as f32
        }
    };
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map_or(DEFAULT_A11Y_LIMIT, |n| (n as usize).min(MAX_A11Y_LIMIT));

    let doc = host.document();
    let carried = super::theme::document_theme(doc);
    let theme = carried
        .as_ref()
        .or_else(|| host.theme())
        .cloned()
        .unwrap_or_default();

    let mut contrast_warnings = Vec::new();
    let mut contrast_total = 0usize;
    let mut hit_warnings = Vec::new();
    let mut hit_total = 0usize;

    for node in doc.nodes() {
        if doc.is_removed(node) {
            continue;
        }
        let tag = doc.get(node, "tag");
        if matches!(tag, Some("#theme" | "#component" | "#page")) {
            continue;
        }
        let class = doc.get(node, "class").unwrap_or_default();
        let (classes, _) = doc::class::parse(class, &theme);
        let style = read_style(&classes, &theme);

        // Contrast check when the node paints text (has fg colour or text tag).
        let is_text = tag == Some(doc::jsx::TEXT_TAG) || doc.get(node, "text").is_some();
        if let Some(fg) = style.fg.as_deref()
            && (is_text || style.bg.is_some())
            && let Some(bg) = style
                .bg
                .as_deref()
                .map(ToOwned::to_owned)
                .or_else(|| inherited_bg(doc, node, &theme))
        {
            let size = style.font_size_px.unwrap_or(DEFAULT_FONT_SIZE_PX);
            if let Some(w) = check_contrast(node, fg, &bg, size, style.bold) {
                contrast_total += 1;
                if contrast_warnings.len() < limit {
                    contrast_warnings.push(json!({
                        "node": w.node,
                        "fg": w.fg,
                        "bg": w.bg,
                        "ratio": (w.ratio * 100.0).round() / 100.0,
                        "required": w.required,
                        "largeText": w.large_text,
                    }));
                }
            }
        }

        // Hit-target check for interactive nodes with resolved fixed width and height.
        let has_interactions = doc.get(node, "prop:interactions").is_some();
        if let (Some(w), Some(h)) = (style.width, style.height)
            && let Some(warn) = check_hit_target(node, tag, has_interactions, w, h, min_target)
        {
            hit_total += 1;
            if hit_warnings.len() < limit {
                hit_warnings.push(json!({
                    "node": warn.node,
                    "width": warn.width,
                    "height": warn.height,
                    "minPx": warn.min_px,
                }));
            }
        }
    }

    let clean = contrast_total == 0 && hit_total == 0;
    Ok(ToolResult::read(json!({
        "clean": clean,
        "minTarget": min_target,
        "contrast": {
            "count": contrast_warnings.len(),
            "total": contrast_total,
            "warnings": contrast_warnings,
        },
        "hitTargets": {
            "count": hit_warnings.len(),
            "total": hit_total,
            "warnings": hit_warnings,
        },
    })))
}

fn inherited_bg(doc: &Document, node: NodeId, theme: &Theme) -> Option<String> {
    let mut current = node;
    for _ in 0..doc.nodes().len().saturating_add(1) {
        let (parent, _) = doc.placement(current)?;
        if parent == 0 {
            return None;
        }
        let class = doc.get(parent, "class").unwrap_or_default();
        let (classes, _) = doc::class::parse(class, theme);
        if let Some(bg) = read_style(&classes, theme).bg {
            return Some(bg);
        }
        current = parent;
    }
    None
}

fn sorted_tokens(theme: &Theme) -> Vec<(Namespace, &str, &str)> {
    let mut tokens = theme.tokens();
    tokens.sort_by(|a, b| a.0.prefix().cmp(b.0.prefix()).then(a.1.cmp(b.1)));
    tokens
}

fn format_css_variables(theme: &Theme) -> String {
    let mut light: Vec<(String, &str)> = Vec::new();
    let mut dark: Vec<(String, &str)> = Vec::new();
    for (ns, token, value) in sorted_tokens(theme) {
        if let Some(base) = token.strip_suffix("-dark").filter(|b| !b.is_empty()) {
            dark.push((Theme::property(ns, base), value));
        } else {
            light.push((Theme::property(ns, token), value));
        }
    }
    if light.is_empty() && dark.is_empty() {
        return String::from(":root {}\n");
    }
    let mut out = String::from(":root {");
    if light.is_empty() {
        out.push_str("}\n");
    } else {
        out.push('\n');
        for (prop, value) in &light {
            out.push_str("  ");
            out.push_str(prop);
            out.push_str(": ");
            out.push_str(value);
            out.push_str(";\n");
        }
        out.push_str("}\n");
    }
    if !dark.is_empty() {
        out.push_str("\n@media (prefers-color-scheme: dark) {\n  :root {\n");
        for (prop, value) in &dark {
            out.push_str("    ");
            out.push_str(prop);
            out.push_str(": ");
            out.push_str(value);
            out.push_str(";\n");
        }
        out.push_str("  }\n}\n\n[data-theme=\"dark\"] {\n");
        for (prop, value) in &dark {
            out.push_str("  ");
            out.push_str(prop);
            out.push_str(": ");
            out.push_str(value);
            out.push_str(";\n");
        }
        out.push_str("}\n");
    }
    out
}

fn format_tailwind_v4(theme: &Theme) -> String {
    let mut out = String::from("@theme {\n");
    for (ns, token, value) in sorted_tokens(theme) {
        out.push_str("  ");
        out.push_str(&Theme::property(ns, token));
        out.push_str(": ");
        out.push_str(value);
        out.push_str(";\n");
    }
    out.push_str("}\n");
    out
}

fn format_tailwind_config(theme: &Theme) -> String {
    let mut groups: BTreeMap<&'static str, BTreeMap<&str, &str>> = BTreeMap::new();
    for (ns, token, value) in sorted_tokens(theme) {
        groups
            .entry(tailwind_section(ns))
            .or_default()
            .insert(token, value);
    }
    if groups.is_empty() {
        return String::from("export default {\n  theme: {\n    extend: {},\n  },\n};\n");
    }
    let mut out = String::from("export default {\n  theme: {\n    extend: {\n");
    for (section, entries) in groups {
        out.push_str(&format!("      {section}: {{\n"));
        for (token, value) in entries {
            out.push_str("        ");
            out.push_str(&js_string(token));
            out.push_str(": ");
            out.push_str(&js_string(value));
            out.push_str(",\n");
        }
        out.push_str("      },\n");
    }
    out.push_str("    },\n  },\n};\n");
    out
}

const fn tailwind_section(ns: Namespace) -> &'static str {
    match ns {
        Namespace::Color => "colors",
        Namespace::Spacing => "spacing",
        Namespace::Text => "fontSize",
        Namespace::Font => "fontFamily",
        Namespace::FontWeight => "fontWeight",
        Namespace::Tracking => "letterSpacing",
        Namespace::Leading => "lineHeight",
        Namespace::Radius => "borderRadius",
        Namespace::Shadow => "boxShadow",
        Namespace::InsetShadow => "insetBoxShadow",
        Namespace::DropShadow => "dropShadow",
        Namespace::Blur => "blur",
        Namespace::Breakpoint => "screens",
        Namespace::Container => "containers",
        Namespace::Aspect => "aspectRatio",
        Namespace::Ease => "transitionTimingFunction",
    }
}

fn js_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    out.push('"');
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemoryHost;
    use crdt::{FracIndex, Op, Stamp};

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn export_tokens_supports_all_formats_and_rejects_unknown_format() {
        let mut host = MemoryHost::new(1).with_theme(
            "@theme { --color-surface: #FFFFFF; --color-surface-dark: #11181C; --spacing-4: 16px; }",
        );

        let css = call(&mut host, "export_tokens", &json!({}))
            .expect("handled")
            .expect("ok");
        assert_eq!(css.value["format"], "css");
        assert_eq!(css.value["tokenCount"], 3);
        assert!(
            css.value["content"]
                .as_str()
                .expect("string")
                .contains("@media (prefers-color-scheme: dark)")
        );

        let v4 = call(
            &mut host,
            "export_tokens",
            &json!({ "format": "tailwind-v4" }),
        )
        .expect("handled")
        .expect("ok");
        assert!(
            v4.value["content"]
                .as_str()
                .expect("string")
                .starts_with("@theme {")
        );

        let config = call(
            &mut host,
            "export_tokens",
            &json!({ "format": "tailwind-config" }),
        )
        .expect("handled")
        .expect("ok");
        assert!(
            config.value["content"]
                .as_str()
                .expect("string")
                .contains("export default {")
        );

        let err = call(&mut host, "export_tokens", &json!({ "format": "yaml" }))
            .expect("handled")
            .expect_err("bad format");
        assert!(matches!(
            err,
            ToolError::BadParameter {
                parameter: "format",
                ..
            }
        ));
    }

    #[test]
    fn check_a11y_reports_contrast_and_hit_target_warnings() {
        let mut host = MemoryHost::new(1);
        host.seed(&[
            Op::InsertNode {
                node: 1,
                parent: 0,
                index: FracIndex::middle(),
                stamp: Stamp::new(1, 1),
            },
            Op::SetProperty {
                node: 1,
                key: "tag".into(),
                value: "button".into(),
                stamp: Stamp::new(2, 1),
            },
            Op::SetProperty {
                node: 1,
                key: "class".into(),
                value: "bg-[#FFFFFF] text-[#777777] w-[32px] h-[32px]".into(),
                stamp: Stamp::new(3, 1),
            },
        ]);

        let result = call(&mut host, "check_a11y", &json!({}))
            .expect("handled")
            .expect("ok");
        assert_eq!(result.value["clean"], false);
        assert_eq!(result.value["contrast"]["total"], 1);
        assert_eq!(result.value["contrast"]["count"], 1);
        assert_eq!(result.value["hitTargets"]["total"], 1);
        assert_eq!(result.value["hitTargets"]["count"], 1);

        let unknown = call(&mut host, "get_document", &json!({}));
        assert!(unknown.is_none());
    }
}
