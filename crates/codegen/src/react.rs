//! React + Tailwind v4 TSX code emitter.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crdt::{Document, NodeId};
use doc::theme::Theme;

use crate::style::{
    ParsedStyle, extract_theme, finalize_output, infer_semantic_tag, is_text_node, is_wrapper_node,
    node_name, pascal_case, unquote_prop, visible_children,
};
use crate::{CodeOutput, CodeTarget, EmitOptions};

const VOID_TAGS: &[&str] = &["img", "br", "hr", "input", "meta", "link"];

/// Emit a React + Tailwind v4 TSX component for the subtree rooted at `root`.
pub(crate) fn emit(doc: &Document, root: NodeId, opts: &EmitOptions) -> CodeOutput {
    let theme = extract_theme(doc);
    let mut warnings = Vec::new();
    let comp_name = opts
        .component_name
        .as_deref()
        .map(|s| pascal_case(s, "FreshComponent"))
        .or_else(|| node_name(doc, root).map(|s| pascal_case(&s, "FreshComponent")))
        .unwrap_or_else(|| "FreshComponent".to_string());

    let mut body = String::new();
    if is_wrapper_node(doc, root) {
        let kids = visible_children(doc, root);
        if kids.is_empty() {
            body.push_str("    <div />\n");
        } else if kids.len() == 1 {
            emit_node(doc, kids[0], &theme, 2, 0, opts, &mut body, &mut warnings);
        } else {
            body.push_str("    <>\n");
            for kid in kids {
                emit_node(doc, kid, &theme, 3, 0, opts, &mut body, &mut warnings);
            }
            body.push_str("    </>\n");
        }
    } else {
        emit_node(doc, root, &theme, 2, 0, opts, &mut body, &mut warnings);
    }

    let code = format!("export function {comp_name}() {{\n  return (\n{body}  );\n}}\n");
    finalize_output(CodeTarget::ReactTailwind, code, warnings, opts.max_bytes)
}

#[allow(clippy::too_many_arguments)]
fn emit_node(
    doc: &Document,
    node: NodeId,
    theme: &Theme,
    indent: usize,
    depth: usize,
    opts: &EmitOptions,
    out: &mut String,
    warnings: &mut Vec<String>,
) {
    let pad = "  ".repeat(indent);
    if depth >= opts.max_depth {
        warnings.push(format!(
            "max depth {} reached at node {node}; deeper children omitted",
            opts.max_depth
        ));
        out.push_str(&format!("{pad}{{/* max depth reached */}}\n"));
        return;
    }

    let class_str = doc.get(node, "class").unwrap_or("").trim();
    let style = ParsedStyle::from_class_str(class_str, theme);

    if is_text_node(doc, node) {
        let text = doc.get(node, "text").unwrap_or("");
        let tag = infer_semantic_tag(doc, node, &style);
        let escaped = escape_jsx_text(text);
        if class_str.is_empty() {
            out.push_str(&format!("{pad}<{tag}>{escaped}</{tag}>\n"));
        } else {
            out.push_str(&format!(
                "{pad}<{tag} className=\"{}\">{escaped}</{tag}>\n",
                escape_attr(class_str)
            ));
        }
        return;
    }

    let tag = infer_semantic_tag(doc, node, &style);
    let attrs = collect_jsx_attrs(doc, node, &tag, class_str);
    let attr_str = if attrs.is_empty() {
        String::new()
    } else {
        format!(" {}", attrs.join(" "))
    };

    let shader_note = doc.get(node, "prop:shader").map(summarize_prop);
    let photo_note = doc.get(node, "prop:photo").map(summarize_prop);

    if let Some(svg_inner) = doc.get(node, "svg") {
        out.push_str(&format!("{pad}<{tag}{attr_str}>{svg_inner}</{tag}>\n"));
        return;
    }

    let children = visible_children(doc, node);
    let direct_text = doc.get(node, "text").filter(|t| !t.is_empty());

    if VOID_TAGS.contains(&tag.as_str()) || (children.is_empty() && direct_text.is_none()) {
        if let Some(note) = &shader_note {
            out.push_str(&format!("{pad}{{/* Shader fill: {note} */}}\n"));
        }
        if let Some(note) = &photo_note {
            out.push_str(&format!("{pad}{{/* Photo grade: {note} */}}\n"));
        }
        out.push_str(&format!("{pad}<{tag}{attr_str} />\n"));
        return;
    }

    // Inline single plain text child without extra classes into the parent tag.
    if shader_note.is_none() && photo_note.is_none() && children.len() == 1 {
        let only = children[0];
        if is_text_node(doc, only) && doc.get(only, "class").unwrap_or("").trim().is_empty() {
            let text = escape_jsx_text(doc.get(only, "text").unwrap_or(""));
            out.push_str(&format!("{pad}<{tag}{attr_str}>{text}</{tag}>\n"));
            return;
        }
    }

    if shader_note.is_none()
        && photo_note.is_none()
        && children.is_empty()
        && let Some(text) = direct_text
    {
        out.push_str(&format!(
            "{pad}<{tag}{attr_str}>{}</{tag}>\n",
            escape_jsx_text(text)
        ));
        return;
    }

    out.push_str(&format!("{pad}<{tag}{attr_str}>\n"));
    let child_pad = "  ".repeat(indent + 1);
    if let Some(note) = shader_note {
        out.push_str(&format!("{child_pad}{{/* Shader fill: {note} */}}\n"));
    }
    if let Some(note) = photo_note {
        out.push_str(&format!("{child_pad}{{/* Photo grade: {note} */}}\n"));
    }
    if let Some(text) = direct_text {
        out.push_str(&format!("{child_pad}{}\n", escape_jsx_text(text)));
    }
    for child in children {
        emit_node(
            doc,
            child,
            theme,
            indent + 1,
            depth + 1,
            opts,
            out,
            warnings,
        );
    }
    out.push_str(&format!("{pad}</{tag}>\n"));
}

fn collect_jsx_attrs(doc: &Document, node: NodeId, tag: &str, class_str: &str) -> Vec<String> {
    let mut attrs = Vec::new();
    if !class_str.is_empty() {
        attrs.push(format!("className=\"{}\"", escape_attr(class_str)));
    }
    if tag == "button" && doc.get(node, "prop:type").is_none() {
        attrs.push("type=\"button\"".to_string());
    }
    if let Some(src) = doc.get(node, "prop:src") {
        attrs.push(format!("src=\"{}\"", escape_attr(&unquote_prop(src))));
    }
    if let Some(alt) = doc.get(node, "prop:alt") {
        attrs.push(format!("alt=\"{}\"", escape_attr(&unquote_prop(alt))));
    } else if tag == "img" {
        let fallback_alt = node_name(doc, node).unwrap_or_default();
        attrs.push(format!("alt=\"{}\"", escape_attr(&fallback_alt)));
    }
    if let Some(href) = doc.get(node, "prop:href") {
        attrs.push(format!("href=\"{}\"", escape_attr(&unquote_prop(href))));
    }
    if let Some(aria) = doc.get(node, "prop:aria-label") {
        attrs.push(format!(
            "aria-label=\"{}\"",
            escape_attr(&unquote_prop(aria))
        ));
    }
    if let Some(ty) = doc.get(node, "prop:type") {
        attrs.push(format!("type=\"{}\"", escape_attr(&unquote_prop(ty))));
    }
    attrs
}

fn summarize_prop(raw: &str) -> String {
    let clean = unquote_prop(raw);
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&clean)
        && let Some(preset) = val
            .get("preset")
            .or_else(|| val.get("kind"))
            .or_else(|| val.get("name"))
            .and_then(|v| v.as_str())
    {
        return format!("preset '{preset}' attached");
    }
    let single_line = clean.lines().next().unwrap_or("").trim();
    if single_line.len() > 48 {
        format!("{}...", &single_line[..48])
    } else if single_line.is_empty() {
        "attached".to_string()
    } else {
        single_line.replace("*/", "* /")
    }
}

fn escape_jsx_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '{' => out.push_str("{'{'}"),
            '}' => out.push_str("{'}'}"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

fn escape_attr(val: &str) -> String {
    val.replace('&', "&amp;").replace('"', "&quot;")
}
