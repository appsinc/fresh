//! HTML + CSS and HTML + Tailwind code emitters.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crdt::{Document, NodeId};
use doc::theme::Theme;

use crate::palette::{format_num, format_px};
use crate::style::{
    ParsedStyle, extract_theme, finalize_output, infer_semantic_tag, is_text_node, is_wrapper_node,
    kebab_case, node_name, unquote_prop, visible_children,
};
use crate::{CodeOutput, CodeTarget, EmitOptions};

const VOID_TAGS: &[&str] = &["img", "br", "hr", "input", "meta", "link"];

/// Emit standalone semantic HTML paired with a `<style>` block containing real
/// CSS rules translated from each node's Tailwind classes.
pub(crate) fn emit_html_css(doc: &Document, root: NodeId, opts: &EmitOptions) -> CodeOutput {
    let theme = extract_theme(doc);
    let mut warnings = Vec::new();
    let mut css_rules = Vec::new();
    let mut media_rules: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut used_names: BTreeMap<String, usize> = BTreeMap::new();
    let mut html = String::new();

    if is_wrapper_node(doc, root) {
        for kid in visible_children(doc, root) {
            emit_css_node(
                doc,
                kid,
                &theme,
                0,
                0,
                opts,
                &mut used_names,
                &mut css_rules,
                &mut media_rules,
                &mut html,
                &mut warnings,
            );
        }
    } else {
        emit_css_node(
            doc,
            root,
            &theme,
            0,
            0,
            opts,
            &mut used_names,
            &mut css_rules,
            &mut media_rules,
            &mut html,
            &mut warnings,
        );
    }

    let mut out = String::new();
    if !css_rules.is_empty() || !media_rules.is_empty() {
        out.push_str("<style>\n");
        for rule in &css_rules {
            out.push_str(rule);
            out.push('\n');
        }
        for (query, rules) in &media_rules {
            out.push_str(&format!("{query} {{\n"));
            for rule in rules {
                for line in rule.lines() {
                    out.push_str("  ");
                    out.push_str(line);
                    out.push('\n');
                }
            }
            out.push_str("}\n");
        }
        out.push_str("</style>\n\n");
    }
    out.push_str(&html);

    finalize_output(CodeTarget::HtmlCss, out, warnings, opts.max_bytes)
}

/// Emit semantic HTML preserving Tailwind v4 utility classes directly in `class="..."`.
pub(crate) fn emit_html_tailwind(doc: &Document, root: NodeId, opts: &EmitOptions) -> CodeOutput {
    let theme = extract_theme(doc);
    let mut warnings = Vec::new();
    let mut html = String::new();

    if is_wrapper_node(doc, root) {
        for kid in visible_children(doc, root) {
            emit_tw_node(doc, kid, &theme, 0, 0, opts, &mut html, &mut warnings);
        }
    } else {
        emit_tw_node(doc, root, &theme, 0, 0, opts, &mut html, &mut warnings);
    }

    finalize_output(CodeTarget::HtmlTailwind, html, warnings, opts.max_bytes)
}

#[allow(clippy::too_many_arguments)]
fn emit_css_node(
    doc: &Document,
    node: NodeId,
    theme: &Theme,
    indent: usize,
    depth: usize,
    opts: &EmitOptions,
    used_names: &mut BTreeMap<String, usize>,
    css_rules: &mut Vec<String>,
    media_rules: &mut BTreeMap<String, Vec<String>>,
    html: &mut String,
    warnings: &mut Vec<String>,
) {
    let pad = "  ".repeat(indent);
    if depth >= opts.max_depth {
        warnings.push(format!(
            "max depth {} reached at node {node}; deeper children omitted",
            opts.max_depth
        ));
        html.push_str(&format!("{pad}<!-- max depth reached -->\n"));
        return;
    }

    let class_str = doc.get(node, "class").unwrap_or("").trim();
    let style = ParsedStyle::from_class_str(class_str, theme);
    let tag = infer_semantic_tag(doc, node, &style);

    let decls = style_to_css_declarations(&style);
    let class_name = if !decls.is_empty() || !style.variants.is_empty() {
        let base_hint = node_name(doc, node).unwrap_or_else(|| tag.clone());
        let cls = alloc_unique_class(&kebab_case(&base_hint, &tag), used_names);
        if !decls.is_empty() {
            css_rules.push(format_css_rule(&format!(".{cls}"), &decls));
        }
        emit_variant_rules(&cls, &style, theme, css_rules, media_rules);
        Some(cls)
    } else {
        None
    };

    if is_text_node(doc, node) {
        let text = escape_html(doc.get(node, "text").unwrap_or(""));
        match class_name {
            Some(cls) => html.push_str(&format!("{pad}<{tag} class=\"{cls}\">{text}</{tag}>\n")),
            None => html.push_str(&format!("{pad}<{tag}>{text}</{tag}>\n")),
        }
        return;
    }

    let attrs = collect_html_attrs(doc, node, &tag, class_name.as_deref());
    let attr_str = if attrs.is_empty() {
        String::new()
    } else {
        format!(" {}", attrs.join(" "))
    };

    if let Some(svg_inner) = doc.get(node, "svg") {
        html.push_str(&format!("{pad}<{tag}{attr_str}>{svg_inner}</{tag}>\n"));
        return;
    }

    let shader_note = doc.get(node, "prop:shader").is_some();
    let photo_note = doc.get(node, "prop:photo").is_some();
    let children = visible_children(doc, node);
    let direct_text = doc.get(node, "text").filter(|t| !t.is_empty());

    if VOID_TAGS.contains(&tag.as_str()) {
        if shader_note {
            html.push_str(&format!("{pad}<!-- Shader fill attached -->\n"));
        }
        if photo_note {
            html.push_str(&format!("{pad}<!-- Photo grade attached -->\n"));
        }
        html.push_str(&format!("{pad}<{tag}{attr_str} />\n"));
        return;
    }

    if children.is_empty() && direct_text.is_none() && !shader_note && !photo_note {
        html.push_str(&format!("{pad}<{tag}{attr_str}></{tag}>\n"));
        return;
    }

    if !shader_note && !photo_note && children.len() == 1 {
        let only = children[0];
        if is_text_node(doc, only) && doc.get(only, "class").unwrap_or("").trim().is_empty() {
            let text = escape_html(doc.get(only, "text").unwrap_or(""));
            html.push_str(&format!("{pad}<{tag}{attr_str}>{text}</{tag}>\n"));
            return;
        }
    }

    html.push_str(&format!("{pad}<{tag}{attr_str}>\n"));
    let child_pad = "  ".repeat(indent + 1);
    if shader_note {
        html.push_str(&format!("{child_pad}<!-- Shader fill attached -->\n"));
    }
    if photo_note {
        html.push_str(&format!("{child_pad}<!-- Photo grade attached -->\n"));
    }
    if let Some(text) = direct_text {
        html.push_str(&format!("{child_pad}{}\n", escape_html(text)));
    }
    for child in children {
        emit_css_node(
            doc,
            child,
            theme,
            indent + 1,
            depth + 1,
            opts,
            used_names,
            css_rules,
            media_rules,
            html,
            warnings,
        );
    }
    html.push_str(&format!("{pad}</{tag}>\n"));
}

#[allow(clippy::too_many_arguments)]
fn emit_tw_node(
    doc: &Document,
    node: NodeId,
    theme: &Theme,
    indent: usize,
    depth: usize,
    opts: &EmitOptions,
    html: &mut String,
    warnings: &mut Vec<String>,
) {
    let pad = "  ".repeat(indent);
    if depth >= opts.max_depth {
        warnings.push(format!(
            "max depth {} reached at node {node}; deeper children omitted",
            opts.max_depth
        ));
        html.push_str(&format!("{pad}<!-- max depth reached -->\n"));
        return;
    }

    let class_str = doc.get(node, "class").unwrap_or("").trim();
    let style = ParsedStyle::from_class_str(class_str, theme);
    let tag = infer_semantic_tag(doc, node, &style);

    if is_text_node(doc, node) {
        let text = escape_html(doc.get(node, "text").unwrap_or(""));
        if class_str.is_empty() {
            html.push_str(&format!("{pad}<{tag}>{text}</{tag}>\n"));
        } else {
            html.push_str(&format!(
                "{pad}<{tag} class=\"{}\">{text}</{tag}>\n",
                escape_attr(class_str)
            ));
        }
        return;
    }

    let cls = if class_str.is_empty() {
        None
    } else {
        Some(class_str)
    };
    let attrs = collect_html_attrs(doc, node, &tag, cls);
    let attr_str = if attrs.is_empty() {
        String::new()
    } else {
        format!(" {}", attrs.join(" "))
    };

    if let Some(svg_inner) = doc.get(node, "svg") {
        html.push_str(&format!("{pad}<{tag}{attr_str}>{svg_inner}</{tag}>\n"));
        return;
    }

    let shader_note = doc.get(node, "prop:shader").is_some();
    let photo_note = doc.get(node, "prop:photo").is_some();
    let children = visible_children(doc, node);
    let direct_text = doc.get(node, "text").filter(|t| !t.is_empty());

    if VOID_TAGS.contains(&tag.as_str()) {
        if shader_note {
            html.push_str(&format!("{pad}<!-- Shader fill attached -->\n"));
        }
        if photo_note {
            html.push_str(&format!("{pad}<!-- Photo grade attached -->\n"));
        }
        html.push_str(&format!("{pad}<{tag}{attr_str} />\n"));
        return;
    }

    if children.is_empty() && direct_text.is_none() && !shader_note && !photo_note {
        html.push_str(&format!("{pad}<{tag}{attr_str}></{tag}>\n"));
        return;
    }

    if !shader_note && !photo_note && children.len() == 1 {
        let only = children[0];
        if is_text_node(doc, only) && doc.get(only, "class").unwrap_or("").trim().is_empty() {
            let text = escape_html(doc.get(only, "text").unwrap_or(""));
            html.push_str(&format!("{pad}<{tag}{attr_str}>{text}</{tag}>\n"));
            return;
        }
    }

    html.push_str(&format!("{pad}<{tag}{attr_str}>\n"));
    let child_pad = "  ".repeat(indent + 1);
    if shader_note {
        html.push_str(&format!("{child_pad}<!-- Shader fill attached -->\n"));
    }
    if photo_note {
        html.push_str(&format!("{child_pad}<!-- Photo grade attached -->\n"));
    }
    if let Some(text) = direct_text {
        html.push_str(&format!("{child_pad}{}\n", escape_html(text)));
    }
    for child in children {
        emit_tw_node(
            doc,
            child,
            theme,
            indent + 1,
            depth + 1,
            opts,
            html,
            warnings,
        );
    }
    html.push_str(&format!("{pad}</{tag}>\n"));
}

fn alloc_unique_class(base: &str, counts: &mut BTreeMap<String, usize>) -> String {
    let entry = counts.entry(base.to_string()).or_insert(0);
    *entry += 1;
    if *entry == 1 {
        base.to_string()
    } else {
        format!("{base}-{}", *entry)
    }
}

fn emit_variant_rules(
    cls: &str,
    style: &ParsedStyle,
    theme: &Theme,
    css_rules: &mut Vec<String>,
    media_rules: &mut BTreeMap<String, Vec<String>>,
) {
    let mut grouped: BTreeMap<Vec<String>, ParsedStyle> = BTreeMap::new();
    for (variants, util) in &style.variants {
        grouped
            .entry(variants.clone())
            .or_default()
            .apply_utility(util, theme);
    }
    for (variants, sub_style) in grouped {
        let decls = style_to_css_declarations(&sub_style);
        if decls.is_empty() {
            continue;
        }
        let mut selector = format!(".{cls}");
        let mut media: Option<&'static str> = None;
        for v in &variants {
            match v.as_str() {
                "hover" => selector.push_str(":hover"),
                "focus" => selector.push_str(":focus"),
                "focus-visible" => selector.push_str(":focus-visible"),
                "active" => selector.push_str(":active"),
                "disabled" => selector.push_str(":disabled"),
                "sm" => media = Some("@media (min-width: 640px)"),
                "md" => media = Some("@media (min-width: 768px)"),
                "lg" => media = Some("@media (min-width: 1024px)"),
                "dark" => media = Some("@media (prefers-color-scheme: dark)"),
                _ => {}
            }
        }
        let rule = format_css_rule(&selector, &decls);
        if let Some(mq) = media {
            media_rules.entry(mq.to_string()).or_default().push(rule);
        } else {
            css_rules.push(rule);
        }
    }
}

fn format_css_rule(selector: &str, decls: &[(&'static str, String)]) -> String {
    let mut out = format!("{selector} {{\n");
    for (prop, val) in decls {
        out.push_str(&format!("  {prop}: {val};\n"));
    }
    out.push('}');
    out
}

/// Convert a `ParsedStyle` into ordered CSS `(property, value)` declarations.
pub(crate) fn style_to_css_declarations(s: &ParsedStyle) -> Vec<(&'static str, String)> {
    let mut d: Vec<(&'static str, String)> = Vec::new();

    if let Some(v) = &s.display {
        d.push(("display", v.clone()));
    }
    if let Some(v) = &s.flex_dir {
        d.push(("flex-direction", v.clone()));
    }
    if let Some(v) = &s.flex_wrap {
        d.push(("flex-wrap", v.clone()));
    }
    if let Some(v) = &s.justify {
        d.push(("justify-content", v.clone()));
    }
    if let Some(v) = &s.align_items {
        d.push(("align-items", v.clone()));
    }
    if s.flex_1 {
        d.push(("flex", "1 1 0%".to_string()));
    } else {
        if let Some(g) = s.flex_grow {
            d.push(("flex-grow", g.to_string()));
        }
        if let Some(sh) = s.flex_shrink {
            d.push(("flex-shrink", sh.to_string()));
        }
    }
    match (s.gap_x, s.gap_y) {
        (Some(x), Some(y)) if (x - y).abs() < 0.001 => d.push(("gap", format_px(x))),
        (Some(x), Some(y)) => d.push(("gap", format!("{} {}", format_px(y), format_px(x)))),
        (Some(x), None) => d.push(("column-gap", format_px(x))),
        (None, Some(y)) => d.push(("row-gap", format_px(y))),
        (None, None) => {}
    }
    if let Some(v) = &s.grid_cols {
        d.push(("grid-template-columns", v.clone()));
    }
    if let Some(v) = &s.grid_rows {
        d.push(("grid-template-rows", v.clone()));
    }
    if let Some(v) = &s.position {
        d.push(("position", v.clone()));
    }
    push_inset(&s.inset, &mut d);
    if let Some(v) = &s.z_index {
        d.push(("z-index", v.clone()));
    }
    if let Some(v) = &s.width_css {
        d.push(("width", v.clone()));
    }
    if let Some(v) = &s.height_css {
        d.push(("height", v.clone()));
    }
    if let Some(v) = &s.min_width_css {
        d.push(("min-width", v.clone()));
    }
    if let Some(v) = &s.max_width_css {
        d.push(("max-width", v.clone()));
    }
    if let Some(v) = &s.min_height_css {
        d.push(("min-height", v.clone()));
    }
    if let Some(v) = &s.max_height_css {
        d.push(("max-height", v.clone()));
    }
    push_box_px("padding", &s.padding, &mut d);
    push_box_str("margin", &s.margin, &mut d);

    if let Some(v) = &s.bg_color {
        d.push(("background-color", v.clone()));
    }
    if let Some(grad) = s.gradient_css() {
        d.push(("background-image", grad));
    } else if let Some(img) = &s.bg_image {
        d.push(("background-image", img.clone()));
    }
    if let Some(v) = &s.text_color {
        d.push(("color", v.clone()));
    }
    if let Some(v) = &s.font_family {
        d.push(("font-family", v.clone()));
    }
    if let Some(px) = s.font_size {
        d.push(("font-size", format_px(px)));
    }
    if let Some(w) = s.font_weight {
        d.push(("font-weight", w.to_string()));
    }
    if let Some(v) = &s.line_height {
        d.push(("line-height", v.clone()));
    }
    if let Some(v) = &s.letter_spacing {
        d.push(("letter-spacing", v.clone()));
    }
    if let Some(v) = &s.text_align {
        d.push(("text-align", v.clone()));
    }
    if s.italic {
        d.push(("font-style", "italic".to_string()));
    }
    if let Some(v) = &s.text_decoration {
        d.push(("text-decoration", v.clone()));
    }
    if let Some(v) = &s.text_transform {
        d.push(("text-transform", v.clone()));
    }
    if let Some(v) = &s.whitespace {
        d.push(("white-space", v.clone()));
    }
    push_border(s, &mut d);
    push_radii(&s.radii, &mut d);
    if let Some(v) = &s.box_shadow {
        d.push(("box-shadow", v.clone()));
    }
    if let Some(op) = s.opacity {
        d.push(("opacity", format_num(op)));
    }
    if let Some(blur) = s.blur {
        d.push(("filter", format!("blur({})", format_px(blur))));
    }
    if let Some(blur) = s.backdrop_blur {
        d.push(("backdrop-filter", format!("blur({})", format_px(blur))));
    }
    let mut transforms = Vec::new();
    if let Some(deg) = s.rotate_deg {
        transforms.push(format!("rotate({}deg)", format_num(deg)));
    }
    match (s.scale_x, s.scale_y) {
        (Some(x), Some(y)) if (x - y).abs() < 0.001 => {
            transforms.push(format!("scale({})", format_num(x)));
        }
        (x, y) => {
            if let Some(sx) = x {
                transforms.push(format!("scaleX({})", format_num(sx)));
            }
            if let Some(sy) = y {
                transforms.push(format!("scaleY({})", format_num(sy)));
            }
        }
    }
    if !transforms.is_empty() {
        d.push(("transform", transforms.join(" ")));
    }
    if let Some(v) = &s.overflow {
        d.push(("overflow", v.clone()));
    }
    if let Some(v) = &s.overflow_x {
        d.push(("overflow-x", v.clone()));
    }
    if let Some(v) = &s.overflow_y {
        d.push(("overflow-y", v.clone()));
    }
    d
}

fn push_inset(inset: &[Option<String>; 4], d: &mut Vec<(&'static str, String)>) {
    if inset.iter().all(Option::is_none) {
        return;
    }
    if let [Some(t), Some(r), Some(b), Some(l)] = inset
        && t == r
        && r == b
        && b == l
    {
        d.push(("inset", t.clone()));
        return;
    }
    for (prop, val) in [
        ("top", &inset[0]),
        ("right", &inset[1]),
        ("bottom", &inset[2]),
        ("left", &inset[3]),
    ] {
        if let Some(v) = val {
            d.push((prop, v.clone()));
        }
    }
}

fn push_box_px(prop: &'static str, sides: &[Option<f32>; 4], d: &mut Vec<(&'static str, String)>) {
    if sides.iter().all(Option::is_none) {
        return;
    }
    let vals = [
        sides[0].unwrap_or(0.0),
        sides[1].unwrap_or(0.0),
        sides[2].unwrap_or(0.0),
        sides[3].unwrap_or(0.0),
    ];
    let eq = |a: f32, b: f32| (a - b).abs() < 0.001;
    let formatted = if eq(vals[0], vals[1]) && eq(vals[1], vals[2]) && eq(vals[2], vals[3]) {
        format_px(vals[0])
    } else if eq(vals[0], vals[2]) && eq(vals[1], vals[3]) {
        format!("{} {}", format_px(vals[0]), format_px(vals[1]))
    } else {
        format!(
            "{} {} {} {}",
            format_px(vals[0]),
            format_px(vals[1]),
            format_px(vals[2]),
            format_px(vals[3])
        )
    };
    d.push((prop, formatted));
}

fn push_box_str(
    prop: &'static str,
    sides: &[Option<String>; 4],
    d: &mut Vec<(&'static str, String)>,
) {
    if sides.iter().all(Option::is_none) {
        return;
    }
    let vals = [
        sides[0].as_deref().unwrap_or("0"),
        sides[1].as_deref().unwrap_or("0"),
        sides[2].as_deref().unwrap_or("0"),
        sides[3].as_deref().unwrap_or("0"),
    ];
    let formatted = if vals[0] == vals[1] && vals[1] == vals[2] && vals[2] == vals[3] {
        vals[0].to_string()
    } else if vals[0] == vals[2] && vals[1] == vals[3] {
        format!("{} {}", vals[0], vals[1])
    } else {
        format!("{} {} {} {}", vals[0], vals[1], vals[2], vals[3])
    };
    d.push((prop, formatted));
}

fn push_border(s: &ParsedStyle, d: &mut Vec<(&'static str, String)>) {
    if s.border_widths.iter().all(Option::is_none)
        && s.border_color.is_none()
        && s.border_style.is_none()
    {
        return;
    }
    let style = s.border_style.as_deref().unwrap_or("solid");
    let color = s.border_color.as_deref().unwrap_or("currentColor");
    if let [Some(t), Some(r), Some(b), Some(l)] = s.border_widths {
        let eq = |x: f32, y: f32| (x - y).abs() < 0.001;
        if eq(t, r) && eq(r, b) && eq(b, l) {
            d.push(("border", format!("{} {style} {color}", format_px(t))));
            return;
        }
    }
    for (prop, w) in [
        ("border-top", s.border_widths[0]),
        ("border-right", s.border_widths[1]),
        ("border-bottom", s.border_widths[2]),
        ("border-left", s.border_widths[3]),
    ] {
        if let Some(px) = w {
            d.push((prop, format!("{} {style} {color}", format_px(px))));
        }
    }
}

fn push_radii(radii: &[Option<f32>; 4], d: &mut Vec<(&'static str, String)>) {
    if radii.iter().all(Option::is_none) {
        return;
    }
    let vals = [
        radii[0].unwrap_or(0.0),
        radii[1].unwrap_or(0.0),
        radii[2].unwrap_or(0.0),
        radii[3].unwrap_or(0.0),
    ];
    let eq = |a: f32, b: f32| (a - b).abs() < 0.001;
    let formatted = if eq(vals[0], vals[1]) && eq(vals[1], vals[2]) && eq(vals[2], vals[3]) {
        format_px(vals[0])
    } else {
        format!(
            "{} {} {} {}",
            format_px(vals[0]),
            format_px(vals[1]),
            format_px(vals[2]),
            format_px(vals[3])
        )
    };
    d.push(("border-radius", formatted));
}

fn collect_html_attrs(
    doc: &Document,
    node: NodeId,
    tag: &str,
    class_attr: Option<&str>,
) -> Vec<String> {
    let mut attrs = Vec::new();
    if let Some(cls) = class_attr {
        attrs.push(format!("class=\"{}\"", escape_attr(cls)));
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
        let fallback = node_name(doc, node).unwrap_or_default();
        attrs.push(format!("alt=\"{}\"", escape_attr(&fallback)));
    }
    if let Some(href) = doc.get(node, "prop:href") {
        attrs.push(format!("href=\"{}\"", escape_attr(&unquote_prop(href))));
    }
    attrs
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_attr(val: &str) -> String {
    val.replace('&', "&amp;").replace('"', "&quot;")
}
