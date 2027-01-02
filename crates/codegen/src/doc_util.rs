//! Document tree traversal helpers, semantic tag inference, identifier
//! formatting, and byte-budget output truncation.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crdt::{Document, NodeId};
use doc::theme::Theme;

use crate::style::ParsedStyle;
use crate::{CodeOutput, CodeTarget};

/// Reserved metadata node tags that are skipped during visual tree traversal.
const PAGE_TAG: &str = "#page";
const COMPONENT_TAG: &str = "#component";

/// Extract the document's `@theme` node, or an empty `Theme` if absent.
pub(crate) fn extract_theme(doc: &Document) -> Theme {
    let theme_node = doc
        .children(0)
        .into_iter()
        .find(|n| doc.get(*n, "tag") == Some(Theme::NODE_TAG))
        .or_else(|| {
            doc.nodes()
                .into_iter()
                .find(|n| doc.get(*n, "tag") == Some(Theme::NODE_TAG))
        });

    let Some(node) = theme_node else {
        return Theme::default();
    };
    let props = doc.properties(node);
    Theme::from_node(props.iter().map(|(k, v)| (k.as_str(), v.as_str())))
}

/// Whether a node is a non-visual document metadata node (`#theme`, `#component`).
pub(crate) fn is_meta_node(doc: &Document, node: NodeId) -> bool {
    matches!(doc.get(node, "tag"), Some(Theme::NODE_TAG | COMPONENT_TAG))
}

/// Whether a node is a text node (`#text`).
pub(crate) fn is_text_node(doc: &Document, node: NodeId) -> bool {
    doc.get(node, "tag") == Some(doc::jsx::TEXT_TAG)
}

/// Whether a node is a container wrapper that represents a page, fragment, or root.
pub(crate) fn is_wrapper_node(doc: &Document, node: NodeId) -> bool {
    matches!(
        doc.get(node, "tag"),
        Some(PAGE_TAG | doc::jsx::node::FRAGMENT_TAG)
    ) || (node == 0 && doc.get(node, "tag").is_none())
}

/// Visual children of `node`, excluding `#theme` and `#component` metadata nodes.
pub(crate) fn visible_children(doc: &Document, node: NodeId) -> Vec<NodeId> {
    doc.children(node)
        .into_iter()
        .filter(|c| !is_meta_node(doc, *c))
        .collect()
}

/// Display name of a node (`prop:name` or `name`), unquoted if JSON-encoded.
pub(crate) fn node_name(doc: &Document, node: NodeId) -> Option<String> {
    doc.get(node, "prop:name")
        .or_else(|| doc.get(node, "name"))
        .map(unquote_prop)
        .filter(|s| !s.trim().is_empty())
}

/// Decode a JSON-quoted string literal if quoted, otherwise return as-is.
pub(crate) fn unquote_prop(raw: &str) -> String {
    if raw.starts_with('"')
        && raw.ends_with('"')
        && raw.len() >= 2
        && let Ok(decoded) = serde_json::from_str::<String>(raw)
    {
        return decoded;
    }
    raw.to_string()
}

/// Infer a semantic HTML tag from a node's tag, role, name, and typography.
pub(crate) fn infer_semantic_tag(doc: &Document, node: NodeId, style: &ParsedStyle) -> String {
    let raw_tag = doc.get(node, "tag").unwrap_or("div");
    if raw_tag == doc::jsx::TEXT_TAG {
        if let Some(name) = node_name(doc, node) {
            let lower = name.to_ascii_lowercase();
            if lower.contains("h1") || lower.contains("hero title") || lower == "title" {
                return "h1".to_string();
            }
            if lower.contains("h2") || lower.contains("subtitle") {
                return "h2".to_string();
            }
            if lower.contains("h3") {
                return "h3".to_string();
            }
        }
        if let Some(size) = style.font_size {
            if size >= 28.0 {
                return "h1".to_string();
            }
            if size >= 22.0 {
                return "h2".to_string();
            }
            if size >= 18.0 && style.font_weight.unwrap_or(400) >= 600 {
                return "h3".to_string();
            }
        }
        return "p".to_string();
    }

    if !raw_tag.is_empty() && raw_tag != "div" && raw_tag != PAGE_TAG && raw_tag != "#frag" {
        return raw_tag.to_string();
    }

    let role = doc
        .get(node, "prop:role")
        .map(unquote_prop)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let name = node_name(doc, node)
        .unwrap_or_default()
        .to_ascii_lowercase();

    for hint in [role.as_str(), name.as_str()] {
        if hint.is_empty() {
            continue;
        }
        if (hint.contains("img")
            || hint.contains("image")
            || hint.contains("avatar")
            || hint.contains("photo"))
            && visible_children(doc, node).is_empty()
            && (doc.get(node, "prop:src").is_some() || doc.get(node, "prop:alt").is_some())
        {
            return "img".to_string();
        }
        if hint.contains("header") || hint.contains("topbar") || hint.contains("appbar") {
            return "header".to_string();
        }
        if hint == "nav"
            || hint.contains("navbar")
            || hint.contains("navigation")
            || hint.contains("sidebar")
        {
            return "nav".to_string();
        }
        if hint == "main" || hint.contains("main content") {
            return "main".to_string();
        }
        if hint.contains("footer") {
            return "footer".to_string();
        }
        if hint.contains("button") || hint == "btn" || hint.contains("cta") {
            return "button".to_string();
        }
        if hint.contains("section") || hint.contains("hero") {
            return "section".to_string();
        }
        if hint == "h1" {
            return "h1".to_string();
        }
        if hint == "h2" {
            return "h2".to_string();
        }
        if hint == "h3" {
            return "h3".to_string();
        }
    }

    if visible_children(doc, node).is_empty() && doc.get(node, "prop:src").is_some() {
        return "img".to_string();
    }

    "div".to_string()
}

/// Convert an arbitrary label into a valid PascalCase identifier.
pub(crate) fn pascal_case(input: &str, fallback: &str) -> String {
    let mut out = String::new();
    for word in input.split(|c: char| !c.is_ascii_alphanumeric()) {
        if word.is_empty() {
            continue;
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(chars);
        }
    }
    if out.is_empty() {
        return fallback.to_string();
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, 'C');
    }
    out
}

/// Convert an arbitrary label into a valid CSS kebab-case class name.
pub(crate) fn kebab_case(input: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            if ch.is_ascii_uppercase() && !out.is_empty() && !prev_dash {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !out.is_empty() && !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        return fallback.to_string();
    }
    if trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("el-{trimmed}")
    } else {
        trimmed.to_string()
    }
}

/// Apply the `max_bytes` budget to a generated output, truncating cleanly on
/// UTF-8 and line boundaries when needed.
pub(crate) fn finalize_output(
    target: CodeTarget,
    mut code: String,
    mut warnings: Vec<String>,
    max_bytes: usize,
) -> CodeOutput {
    let mut truncated = false;
    if code.len() > max_bytes {
        truncated = true;
        warnings.push(format!(
            "output truncated to {max_bytes} byte budget (was {} bytes)",
            code.len()
        ));
        let marker = match target {
            CodeTarget::ReactTailwind => "\n/* truncated */\n",
            CodeTarget::HtmlCss | CodeTarget::HtmlTailwind => "\n<!-- truncated -->\n",
            CodeTarget::SwiftUI | CodeTarget::Wgsl => "\n// truncated\n",
            CodeTarget::TokensDtcg => "",
        };
        let keep = max_bytes.saturating_sub(marker.len());
        let mut end = keep.min(code.len());
        while end > 0 && !code.is_char_boundary(end) {
            end -= 1;
        }
        if let Some(nl) = code[..end].rfind('\n')
            && nl > end / 2
        {
            end = nl;
        }
        code.truncate(end);
        if code.len() + marker.len() <= max_bytes {
            code.push_str(marker);
        }
    }
    let line_count = if code.is_empty() {
        0
    } else {
        code.lines().count()
    };
    CodeOutput {
        target,
        language: target.language().to_string(),
        code,
        line_count,
        warnings,
        truncated,
    }
}
