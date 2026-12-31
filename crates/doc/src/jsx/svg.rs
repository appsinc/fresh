//! Pasted SVG markup, read into the node the subset stores.
//!
//! The clipboard and the MCP tool both hand over raw SVG text; this module
//! is the one reader that turns it into node properties, so the desktop's
//! paste and `paste_svg` cannot mint two different nodes from one source
//! (D-020). It is deliberately not an SVG engine: the root tag's attributes
//! become `prop:*` entries, the content between the tags is stored verbatim
//! under [`key::SVG`], and everything this reader cannot keep inside the
//! JSX subset is dropped or refused, named below.
//!
//! What is dropped, silently: the XML prologue (`<?xml?>`, `<!DOCTYPE>`),
//! comments before the root and inside it, namespaced root attributes
//! (`xmlns:xlink`; plain `xmlns` stays), `style` and `class` on the root
//! (the node's own `className` owns layout and recolour), and bare
//! attributes with no value.
//!
//! What is refused, returning `None`: text whose root is not `<svg>`,
//! source over [`MAX_SOURCE`], and content the printed JSX could not carry
//! back: `{` or `}` (JSX reads them as expressions; this also refuses
//! `<style>` blocks), processing instructions or `<!` constructs left
//! after comment stripping, and `<script>`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::node::key;
use super::props::{quote, unquote};

/// The most source a paste or a tool call accepts: 64 KiB.
///
/// An icon is hundreds of bytes and a complex illustration a few thousand;
/// 64 KiB already strains the raster budget and anything larger belongs in
/// the asset pipeline as an uploaded `.svg`, not inline in the tree.
pub const MAX_SOURCE: usize = 64 * 1024;

/// One read SVG: the root tag's kept attributes and the verbatim content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Svg {
    /// Root attributes, in source order, values as written.
    pub attrs: Vec<(String, String)>,
    /// Everything between `<svg ...>` and `</svg>`, comments stripped.
    pub inner: String,
}

/// Read pasted text as an SVG, or decline it.
#[must_use]
pub fn read(text: &str) -> Option<Svg> {
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.len() > MAX_SOURCE {
        return None;
    }
    let start = text.find("<svg")?;
    // `<svgfoo>` must not match; the tag ends at whitespace, `>` or `/`.
    match text[start + 4..].chars().next() {
        Some(c) if c.is_whitespace() || c == '>' || c == '/' => {}
        _ => return None,
    }
    if !prologue_only(&text[..start]) {
        return None;
    }

    let (attrs, after_open, self_closing) = open_tag(&text[start + 4..])?;
    if self_closing {
        return Some(Svg {
            attrs,
            inner: String::new(),
        });
    }
    let body = &text[start + 4 + after_open..];
    let inner_end = matching_close(body)?;
    let inner = strip_comments(&body[..inner_end])?;
    if inner.contains('{')
        || inner.contains('}')
        || inner.contains("<!")
        || inner.contains("<?")
        || inner.contains("<script")
    {
        return None;
    }
    Some(Svg { attrs, inner })
}

impl Svg {
    /// One root attribute's value, as written.
    #[must_use]
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The intrinsic size in CSS pixels: `width`/`height` attributes first,
    /// the `viewBox` as the fallback, exactly the precedence a renderer uses.
    #[must_use]
    pub fn intrinsic_size(&self) -> Option<(f32, f32)> {
        let length = |name: &str| -> Option<f32> {
            let value = self.attr(name)?;
            let value = value.trim().trim_end_matches("px").trim();
            value.parse::<f32>().ok().filter(|v| *v > 0.0)
        };
        if let (Some(w), Some(h)) = (length("width"), length("height")) {
            return Some((w, h));
        }
        let view_box = self.attr("viewBox")?;
        let mut numbers = view_box
            .split([' ', ','])
            .filter(|part| !part.is_empty())
            .filter_map(|part| part.trim().parse::<f32>().ok());
        let (_, _, w, h) = (
            numbers.next()?,
            numbers.next()?,
            numbers.next()?,
            numbers.next()?,
        );
        (w > 0.0 && h > 0.0).then_some((w, h))
    }

    /// The node properties this SVG becomes: the tag, each kept root
    /// attribute as a quoted `prop:*`, and the inner markup under
    /// [`key::SVG`]. The caller adds `className` and a name; neither is
    /// this reader's decision.
    #[must_use]
    pub fn props(&self) -> Vec<(String, String)> {
        let mut out = Vec::with_capacity(self.attrs.len() + 2);
        out.push((key::TAG.to_string(), "svg".to_string()));
        for (name, value) in &self.attrs {
            out.push((format!("{}{name}", key::PROP), quote(value)));
        }
        if !self.inner.is_empty() {
            out.push((key::SVG.to_string(), self.inner.clone()));
        }
        out
    }
}

/// Reassemble a complete SVG document from a node's properties, for the
/// rasteriser. `fill` and `stroke` override (or add) the root attributes of
/// the same name: the naive recolour for sources that never say
/// `currentColor` — unfilled children inherit the root's paint, children
/// with explicit paints keep them, which is the stated limit.
#[must_use]
pub fn assemble(
    props: &[(String, String)],
    fill: Option<&str>,
    stroke: Option<&str>,
) -> Option<String> {
    if !props.iter().any(|(k, v)| k == key::TAG && v == "svg") {
        return None;
    }
    let inner = props
        .iter()
        .find(|(k, _)| k == key::SVG)
        .map(|(_, v)| v.as_str())
        .unwrap_or_default();

    let mut attrs: Vec<(String, String)> = props
        .iter()
        .filter_map(|(k, v)| {
            k.strip_prefix(key::PROP)
                .map(|name| (name.to_string(), unquote(v)))
        })
        .collect();
    let mut set = |name: &str, value: Option<&str>| {
        let Some(value) = value else { return };
        match attrs.iter_mut().find(|(n, _)| n == name) {
            Some((_, v)) => *v = value.to_string(),
            None => attrs.push((name.to_string(), value.to_string())),
        }
    };
    set("fill", fill);
    set("stroke", stroke);
    if !attrs.iter().any(|(n, _)| n == "xmlns") {
        attrs.push((
            "xmlns".to_string(),
            "http://www.w3.org/2000/svg".to_string(),
        ));
    }

    let mut out = String::with_capacity(inner.len() + 128);
    out.push_str("<svg");
    for (name, value) in &attrs {
        out.push(' ');
        out.push_str(name);
        out.push_str("=\"");
        out.push_str(value);
        out.push('"');
    }
    out.push('>');
    out.push_str(inner);
    out.push_str("</svg>");
    Some(out)
}

/// Whether the text before `<svg` is only prologue: whitespace, the XML
/// declaration, a DOCTYPE, or comments.
fn prologue_only(mut text: &str) -> bool {
    loop {
        text = text.trim_start();
        if text.is_empty() {
            return true;
        }
        if let Some(rest) = text.strip_prefix("<?") {
            let Some(end) = rest.find("?>") else {
                return false;
            };
            text = &rest[end + 2..];
        } else if let Some(rest) = text.strip_prefix("<!--") {
            let Some(end) = rest.find("-->") else {
                return false;
            };
            text = &rest[end + 3..];
        } else if text.starts_with("<!") {
            let Some(end) = text.find('>') else {
                return false;
            };
            text = &text[end + 1..];
        } else {
            return false;
        }
    }
}

/// Parse the root tag from just after `<svg`: the kept attributes, the byte
/// offset past the closing `>`, and whether the tag self-closed.
fn open_tag(text: &str) -> Option<(Vec<(String, String)>, usize, bool)> {
    let bytes = text.as_bytes();
    let mut at = 0usize;
    let mut attrs = Vec::new();
    loop {
        while at < bytes.len() && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        match bytes.get(at)? {
            b'>' => return Some((attrs, at + 1, false)),
            b'/' => {
                return (bytes.get(at + 1) == Some(&b'>')).then_some((attrs, at + 2, true));
            }
            _ => {}
        }
        let name_start = at;
        while at < bytes.len()
            && !bytes[at].is_ascii_whitespace()
            && !matches!(bytes[at], b'=' | b'>' | b'/')
        {
            at += 1;
        }
        let name = &text[name_start..at];
        while at < bytes.len() && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        if bytes.get(at) != Some(&b'=') {
            // A bare attribute carries no value the node could store; drop it.
            continue;
        }
        at += 1;
        while at < bytes.len() && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        let open_quote = *bytes.get(at)?;
        if open_quote != b'"' && open_quote != b'\'' {
            return None;
        }
        at += 1;
        let value_start = at;
        while at < bytes.len() && bytes[at] != open_quote {
            at += 1;
        }
        let value = text.get(value_start..at)?;
        at += 1;
        if keeps(name) {
            attrs.push((name.to_string(), value.to_string()));
        }
    }
}

/// Whether a root attribute survives into the node.
///
/// Namespaced names would be rejected by the JSX parser on the way back in;
/// `style` is an inline style the subset forbids; `class` would fight the
/// node's own `className`. A kept name must also be a JSX identifier, or the
/// printed file could not parse.
fn keeps(name: &str) -> bool {
    if name == "style" || name == "class" || name == "className" {
        return false;
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// The byte offset of the matching `</svg>`, counting nested `<svg` tags.
fn matching_close(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut at = 0usize;
    loop {
        let next = text[at..].find("<svg").map(|o| at + o);
        let close = text[at..].find("</svg").map(|o| at + o)?;
        if let Some(open) = next
            && open < close
            && matches!(
                text[open + 4..].chars().next(),
                Some(c) if c.is_whitespace() || c == '>' || c == '/'
            )
        {
            depth += 1;
            at = open + 4;
            continue;
        }
        if depth == 0 {
            return Some(close);
        }
        depth -= 1;
        at = close + 5;
    }
}

/// Inner markup with XML comments removed. An unterminated comment refuses
/// the whole paste rather than storing half of one.
fn strip_comments(inner: &str) -> Option<String> {
    let mut out = String::with_capacity(inner.len());
    let mut rest = inner;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 4..];
        let end = after.find("-->")?;
        rest = &after[end + 3..];
    }
    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"##;

    #[test]
    fn an_icon_reads_into_attrs_and_verbatim_inner() {
        let svg = read(ICON).expect("reads");
        assert_eq!(svg.attr("stroke"), Some("currentColor"));
        assert_eq!(svg.attr("stroke-width"), Some("2"));
        assert_eq!(svg.inner, r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#);
        assert_eq!(svg.intrinsic_size(), Some((24.0, 24.0)));
    }

    #[test]
    fn the_xml_prologue_and_doctype_are_dropped() {
        let text = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE svg>\n<!-- exported -->\n{ICON}"
        );
        assert!(read(&text).is_some());
    }

    #[test]
    fn text_that_is_not_an_svg_is_declined() {
        assert_eq!(read("hello"), None);
        assert_eq!(read("<div><svg /></div>"), None);
        assert_eq!(read("<svgs are great>"), None);
    }

    #[test]
    fn the_size_cap_declines_rather_than_truncates() {
        let huge = format!(
            "<svg viewBox=\"0 0 4 4\">{}</svg>",
            "<path d=\"M0 0\"/>".repeat(MAX_SOURCE / 16)
        );
        assert_eq!(read(&huge), None);
    }

    /// Braces would print as JSX expressions, so a `<style>` block or a
    /// templated path refuses the paste instead of storing markup the file
    /// could never parse back.
    #[test]
    fn braces_scripts_and_processing_instructions_refuse() {
        assert_eq!(read("<svg><style>.a{fill:red}</style></svg>"), None);
        assert_eq!(read("<svg><script>alert(1)</script></svg>"), None);
        assert_eq!(read("<svg><?pi?><path/></svg>"), None);
    }

    #[test]
    fn comments_inside_are_stripped_and_unterminated_ones_refuse() {
        let svg =
            read("<svg viewBox=\"0 0 4 4\"><!-- a --><path d=\"M0 0\"/></svg>").expect("reads");
        assert_eq!(svg.inner, "<path d=\"M0 0\"/>");
        assert_eq!(read("<svg><!-- open<path/></svg>"), None);
    }

    #[test]
    fn namespaced_style_and_class_attributes_are_dropped() {
        let svg = read(
            "<svg xmlns:xlink=\"x\" style=\"color:red\" class=\"a\" viewBox=\"0 0 8 4\"><path d=\"M0 0\"/></svg>",
        )
        .expect("reads");
        assert!(svg.attr("xmlns:xlink").is_none());
        assert!(svg.attr("style").is_none());
        assert!(svg.attr("class").is_none());
        assert_eq!(svg.intrinsic_size(), Some((8.0, 4.0)));
    }

    #[test]
    fn a_nested_svg_closes_at_the_outer_tag() {
        let svg = read("<svg viewBox=\"0 0 4 4\"><svg x=\"1\"><path/></svg></svg>").expect("reads");
        assert_eq!(svg.inner, "<svg x=\"1\"><path/></svg>");
    }

    #[test]
    fn the_view_box_sizes_when_width_and_height_are_absent() {
        let svg = read("<svg viewBox=\"0 0 16 9\"><path/></svg>").expect("reads");
        assert_eq!(svg.intrinsic_size(), Some((16.0, 9.0)));
    }

    /// The props round-trip through the real parser and printer: the node a
    /// paste mints serialises, and the serialisation parses back to the
    /// same tree, which is the property the subset promises.
    #[test]
    fn pasted_props_survive_the_printer_and_the_parser() {
        let svg = read(ICON).expect("reads");
        let mut node = super::super::node::Node::default();
        for (k, v) in svg.props() {
            node.set(&k, &v);
        }
        node.set(key::CLASS, "w-[24px] h-[24px]");
        let printed = super::super::print::print_element(&node);
        let framed =
            format!("export default function Pasted() {{\n  return (\n{printed}  );\n}}\n");
        let tree = super::super::parse::parse_frame(&framed, "Pasted").expect("parses");
        assert_eq!(&tree.root, &node, "parse of the print is the node");
        assert_eq!(
            tree.root.get(key::SVG),
            Some(svg.inner.as_str()),
            "the markup is byte-identical"
        );
    }

    #[test]
    fn assemble_rebuilds_a_document_and_overrides_the_root_paint() {
        let svg = read(ICON).expect("reads");
        let mut props = svg.props();
        props.push((key::CLASS.to_string(), "w-[24px]".to_string()));
        let out = assemble(&props, Some("#17C964"), None).expect("assembles");
        assert!(out.starts_with("<svg "));
        assert!(out.ends_with("</svg>"));
        assert!(out.contains("fill=\"#17C964\""), "{out}");
        assert!(!out.contains("fill=\"none\""), "the root fill was replaced");
        assert!(out.contains("stroke=\"currentColor\""), "others kept");
        assert!(out.contains(&svg.inner), "the inner markup rides along");

        // A node that is not an svg assembles nothing.
        assert_eq!(
            assemble(&[("tag".to_string(), "div".to_string())], None, None),
            None
        );
    }

    /// A paste with no xmlns still rasterises: the assembly adds the one
    /// namespace an SVG document needs.
    #[test]
    fn assemble_supplies_the_missing_xmlns() {
        let svg = read("<svg viewBox=\"0 0 4 4\"><path d=\"M0 0\"/></svg>").expect("reads");
        let out = assemble(&svg.props(), None, None).expect("assembles");
        assert!(out.contains("xmlns=\"http://www.w3.org/2000/svg\""));
    }
}
