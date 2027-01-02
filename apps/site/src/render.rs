//! A document tree to plain HTML.
//!
//! **This is the renderer that makes a share link "the actual page"**
//! (`0004-document-format.md`): the source is JSX, the published artifact is
//! HTML. No wasm, indexable, works on an old phone.
//!
//! # Escaping is the whole security story here
//!
//! `apps/site`'s README is explicit: share pages render **attacker-controlled
//! content**, and the hostname split exists because a renderer injection bug on
//! the origin holding the session cookie would be session theft. The
//! declarative-only JSX subset is *a second line of defence, not the first* —
//! it already refuses handler bodies and `dangerouslySetInnerHTML`, but a
//! document is still a string someone else wrote.
//!
//! So: every text node and every attribute value is escaped, and the tag and
//! attribute *names* are checked against an allow-list rather than escaped.
//! A name is not a place escaping helps — `<img onerror=…>` is bad because of
//! what the name means, not because of a character in it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use doc::jsx::{Node, Tree, node::key};

/// Elements a share page may contain.
///
/// An allow-list rather than a deny-list, because the cost of being wrong runs
/// one way: a missing element renders as a `div` and someone files a bug, while
/// a missed dangerous element is a vulnerability on a page strangers open.
const ALLOWED: &[&str] = &[
    "a",
    "article",
    "aside",
    "b",
    "blockquote",
    "br",
    "button",
    "code",
    "dd",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "i",
    "img",
    "input",
    "label",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "small",
    "span",
    "strong",
    "sub",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "time",
    "tr",
    "u",
    "ul",
    // Vector is in the document format (D-023) and is markup, not script.
    "svg",
    "path",
    "circle",
    "rect",
    "line",
    "polyline",
    "polygon",
    "g",
    "defs",
    "linearGradient",
    "radialGradient",
    "stop",
    "ellipse",
    "text",
    "tspan",
];

/// Elements with no closing tag.
const VOID: &[&str] = &["br", "hr", "img", "input"];

/// Elements whose children are **not content**.
///
/// An unknown element keeps its children — a `<custom-card>` wrapping real text
/// should still show the text. But the body of a `<style>` is CSS and the body
/// of a `<script>` is code, and rendering either as escaped text puts source on
/// the page as visible garbage. Drop the subtree instead.
const OPAQUE: &[&str] = &["style", "script", "template", "noscript", "head", "title"];

/// Props that may reach the HTML, beyond `class`.
///
/// Everything else in the document — component props, bindings, slots — is
/// design data and has no business in the output. **No `on*` name can ever
/// appear here**, and no `href`/`src` without the scheme check below.
const ATTRS: &[&str] = &[
    "alt",
    "title",
    "type",
    "value",
    "placeholder",
    "width",
    "height",
    "viewBox",
    "fill",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "d",
    "cx",
    "cy",
    "r",
    "x",
    "y",
    "x1",
    "y1",
    "x2",
    "y2",
    "points",
    "rx",
    "ry",
    "offset",
    "stop-color",
    "datetime",
    "colspan",
    "rowspan",
    "aria-label",
    "role",
];

/// What a render produced, and what it could not.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Rendered {
    pub html: String,
    /// Every class the page uses, for the stylesheet.
    pub classes: BTreeSet<String>,
    /// Tags that were dropped because they are not on the allow-list. Reported
    /// rather than silent: a page missing content should say so somewhere a
    /// developer can see.
    pub dropped: BTreeSet<String>,
    /// True when at least one valid, safe `data-interactions` attribute reached
    /// the rendered HTML.
    pub has_interactions: bool,
}

/// Whether a host element tag is permitted in rendered share-page HTML.
#[must_use]
pub(crate) fn is_allowed_tag(tag: &str) -> bool {
    ALLOWED.contains(&tag)
}

/// Whether a tag's entire subtree is dropped as non-content source.
#[must_use]
pub(crate) fn is_opaque_tag(tag: &str) -> bool {
    OPAQUE.contains(&tag)
}

/// Validate a raw `prop:interactions` value through `doc::proto::parse` and
/// return its canonical string form, or `None` if no valid safe entries remain.
#[must_use]
pub(crate) fn validate_interactions(value: &str) -> Option<String> {
    let parsed = doc::proto::parse(value);
    if parsed.is_empty() {
        return None;
    }
    Some(doc::proto::print(&parsed))
}

/// Render a frame's tree to HTML.
#[must_use]
pub fn render(tree: &Tree) -> Rendered {
    render_with_ids(tree, None)
}

/// Render a frame's tree to HTML, optionally stamping trusted `data-node-id`
/// attributes from a CRDT sidecar map (structural path -> node id).
///
/// `data-node-id` is never read from JSX props: only entries from `ids` reach
/// the HTML, so untrusted JSX cannot spoof prototype targets.
#[must_use]
pub fn render_with_ids(tree: &Tree, ids: Option<&BTreeMap<String, u64>>) -> Rendered {
    let mut out = Rendered::default();
    let mut trail = Vec::new();
    node(&tree.root, ids, &mut trail, &mut out);
    out
}

fn path_of(trail: &[usize]) -> String {
    if trail.is_empty() {
        String::from("root")
    } else {
        trail
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(".")
    }
}

fn node(n: &Node, ids: Option<&BTreeMap<String, u64>>, trail: &mut Vec<usize>, out: &mut Rendered) {
    if n.is_text() {
        // A bound text node has no content of its own until components are
        // expanded; rendering the binding name would leak an implementation
        // detail onto a public page.
        if let Some(text) = n.get(key::TEXT) {
            escape_into(text, &mut out.html);
        }
        return;
    }

    if n.is_fragment() {
        for (i, child) in n.children().iter().enumerate() {
            trail.push(i);
            node(child, ids, trail, out);
            trail.pop();
        }
        return;
    }

    let tag = n.tag();

    // A component that reached the renderer was never expanded. Its children
    // are still real content, so render them rather than dropping the subtree.
    if n.is_component() {
        out.dropped.insert(tag.to_string());
        for (i, child) in n.children().iter().enumerate() {
            trail.push(i);
            node(child, ids, trail, out);
            trail.pop();
        }
        return;
    }

    if !ALLOWED.contains(&tag) {
        out.dropped.insert(tag.to_string());
        if !OPAQUE.contains(&tag) {
            for (i, child) in n.children().iter().enumerate() {
                trail.push(i);
                node(child, ids, trail, out);
                trail.pop();
            }
        }
        return;
    }

    out.html.push('<');
    out.html.push_str(tag);

    if let Some(id_map) = ids {
        let path = path_of(trail);
        if let Some(&node_id) = id_map.get(&path)
            && node_id > 0
        {
            let _ = write!(out.html, " data-node-id=\"{node_id}\"");
        }
    }

    if let Some(class) = n.get(key::CLASS) {
        for name in class.split_whitespace() {
            out.classes.insert(name.to_string());
        }
        out.html.push_str(" class=\"");
        escape_into(class, &mut out.html);
        out.html.push('"');
    }

    for (name, value) in n.props() {
        if let Some(attr) = attribute(name, value) {
            if attr.0 == "data-interactions" {
                out.has_interactions = true;
            }
            let _ = write!(out.html, " {}=\"", attr.0);
            escape_into(&attr.1, &mut out.html);
            out.html.push('"');
        }
    }

    if VOID.contains(&tag) {
        out.html.push_str(" />");
        return;
    }

    out.html.push('>');
    for (i, child) in n.children().iter().enumerate() {
        trail.push(i);
        node(child, ids, trail, out);
        trail.pop();
    }
    let _ = write!(out.html, "</{tag}>");
}

/// Decide whether a document property becomes an HTML attribute.
///
/// Returns the attribute name and its value, or `None` to drop it.
fn attribute(name: &str, value: &str) -> Option<(String, String)> {
    // `prop:` carries literals; `bind:`, `slot:` and the rest are design data.
    let name = name.strip_prefix(key::PROP)?;

    // Belt and braces. The JSX subset refuses handler bodies, but a `prop:`
    // key is a string from a file and this renderer must not depend on another
    // crate's validation having run.
    if name.starts_with("on") || name.eq_ignore_ascii_case("style") {
        return None;
    }

    let text = unquote(value);

    if name == "href" || name == "src" {
        return safe_url(&text).map(|url| (name.to_string(), url));
    }
    if name == doc::proto::INTERACTIONS_PROP {
        return validate_interactions(&text)
            .map(|canonical| ("data-interactions".to_string(), canonical));
    }
    if name == doc::proto::FIXED_PROP {
        return (text.trim() == "true").then(|| ("data-fixed".to_string(), "true".to_string()));
    }
    if !ATTRS.contains(&name) {
        return None;
    }
    Some((name.to_string(), text))
}

/// Only schemes that cannot execute.
///
/// `javascript:` is the obvious one; `data:` is the one people forget, because
/// `data:text/html` is a same-origin script in a link.
fn safe_url(value: &str) -> Option<String> {
    let lowered = value.trim().to_ascii_lowercase();
    let relative = value.starts_with('/') || value.starts_with('#') || value.starts_with('.');
    if relative || lowered.starts_with("https://") || lowered.starts_with("mailto:") {
        return Some(value.trim().to_string());
    }
    None
}

/// Strip the JSON quoting `crates/doc` stores literals under.
pub(crate) fn unquote(value: &str) -> String {
    doc::jsx::parse::json_unstring(value).unwrap_or_else(|| value.to_string())
}

/// Escape for both text content and a double-quoted attribute value.
///
/// One function for both, deliberately: two escapers is how one of them ends up
/// missing a character.
pub fn escape_into(value: &str, out: &mut String) {
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
}

#[must_use]
pub fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    escape_into(value, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_with_ids_stamps_trusted_node_ids_by_structural_path() {
        let tree = doc::jsx::parse_frame(
            r#"export default function Frame() {
  return (
    <section className="p-4">
      <button>Go</button>
      <div><span>Nested</span></div>
    </section>
  );
}"#,
            "Frame",
        )
        .expect("parse");

        let ids = BTreeMap::from([
            ("root".to_string(), 10),
            ("0".to_string(), 11),
            ("1".to_string(), 12),
            ("1.0".to_string(), 13),
        ]);
        let rendered = render_with_ids(&tree, Some(&ids));
        assert!(
            rendered.html.contains("<section data-node-id=\"10\""),
            "{}",
            rendered.html
        );
        assert!(
            rendered
                .html
                .contains("<button data-node-id=\"11\">Go</button>"),
            "{}",
            rendered.html
        );
        assert!(
            rendered
                .html
                .contains("<div data-node-id=\"12\"><span data-node-id=\"13\">Nested</span></div>"),
            "{}",
            rendered.html
        );
    }

    #[test]
    fn hand_written_data_node_id_in_untrusted_jsx_is_ignored() {
        let tree = doc::jsx::parse_frame(
            r#"export default function Frame() {
  return (
    <div data-node-id="999">
      <button data-node-id="888">Click</button>
    </div>
  );
}"#,
            "Frame",
        )
        .expect("parse");

        // Without trusted ids, zero data-node-id attributes reach HTML.
        let untrusted = render(&tree);
        assert!(
            !untrusted.html.contains("data-node-id"),
            "hand-written data-node-id must never reach HTML: {}",
            untrusted.html
        );

        // With trusted ids, only the trusted map values appear.
        let ids = BTreeMap::from([("root".to_string(), 2), ("0".to_string(), 3)]);
        let trusted = render_with_ids(&tree, Some(&ids));
        assert!(trusted.html.contains("<div data-node-id=\"2\">"));
        assert!(trusted.html.contains("<button data-node-id=\"3\">"));
        assert!(!trusted.html.contains("999"));
        assert!(!trusted.html.contains("888"));
    }

    #[test]
    fn zero_node_id_is_not_emitted() {
        let tree = doc::jsx::parse_frame(
            "export default function Frame() { return (<div />); }",
            "Frame",
        )
        .expect("parse");
        let ids = BTreeMap::from([("root".to_string(), 0)]);
        let rendered = render_with_ids(&tree, Some(&ids));
        assert!(!rendered.html.contains("data-node-id"));
    }
}
