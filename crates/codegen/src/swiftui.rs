//! Idiomatic SwiftUI code emitter.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crdt::{Document, NodeId};
use doc::theme::Theme;

use crate::palette::{color_to_hex_alpha, format_num};
use crate::style::{
    ParsedStyle, extract_theme, finalize_output, is_text_node, is_wrapper_node, node_name,
    pascal_case, unquote_prop, visible_children,
};
use crate::{CodeOutput, CodeTarget, EmitOptions};

/// Emit a SwiftUI `View` struct for the subtree rooted at `root`.
pub(crate) fn emit(doc: &Document, root: NodeId, opts: &EmitOptions) -> CodeOutput {
    let theme = extract_theme(doc);
    let mut warnings = Vec::new();
    let mut uses_hex_color = false;

    let base_name = opts
        .component_name
        .as_deref()
        .map(|s| pascal_case(s, "Fresh"))
        .or_else(|| node_name(doc, root).map(|s| pascal_case(&s, "Fresh")))
        .unwrap_or_else(|| "Fresh".to_string());
    let struct_name = if base_name.ends_with("View") {
        base_name
    } else {
        format!("{base_name}View")
    };

    let mut body = String::new();
    if is_wrapper_node(doc, root) {
        let kids = visible_children(doc, root);
        if kids.is_empty() {
            body.push_str("        EmptyView()\n");
        } else if kids.len() == 1 {
            emit_node(
                doc,
                kids[0],
                &theme,
                2,
                0,
                opts,
                &mut body,
                &mut uses_hex_color,
                &mut warnings,
            );
        } else {
            body.push_str("        VStack(alignment: .leading, spacing: 16) {\n");
            for kid in kids {
                emit_node(
                    doc,
                    kid,
                    &theme,
                    3,
                    0,
                    opts,
                    &mut body,
                    &mut uses_hex_color,
                    &mut warnings,
                );
            }
            body.push_str("        }\n");
        }
    } else {
        emit_node(
            doc,
            root,
            &theme,
            2,
            0,
            opts,
            &mut body,
            &mut uses_hex_color,
            &mut warnings,
        );
    }

    let mut code = format!(
        "import SwiftUI\n\nstruct {struct_name}: View {{\n    var body: some View {{\n{body}    }}\n}}\n"
    );

    if uses_hex_color {
        code.push_str(
            "\nprivate extension Color {\n\
             \x20   init(hex: String) {\n\
             \x20       let clean = hex.trimmingCharacters(in: CharacterSet(charactersIn: \"#\"))\n\
             \x20       var value: UInt64 = 0\n\
             \x20       Scanner(string: clean).scanHexInt64(&value)\n\
             \x20       let r = Double((value >> 16) & 0xFF) / 255.0\n\
             \x20       let g = Double((value >> 8) & 0xFF) / 255.0\n\
             \x20       let b = Double(value & 0xFF) / 255.0\n\
             \x20       self.init(red: r, green: g, blue: b)\n\
             \x20   }\n\
             }\n",
        );
    }

    finalize_output(CodeTarget::SwiftUI, code, warnings, opts.max_bytes)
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
    uses_hex: &mut bool,
    warnings: &mut Vec<String>,
) {
    let pad = "    ".repeat(indent);
    if depth >= opts.max_depth {
        warnings.push(format!(
            "max depth {} reached at node {node}; deeper children omitted",
            opts.max_depth
        ));
        out.push_str(&format!("{pad}// max depth reached\n"));
        return;
    }

    let class_str = doc.get(node, "class").unwrap_or("").trim();
    let style = ParsedStyle::from_class_str(class_str, theme);

    if doc.get(node, "prop:shader").is_some() {
        out.push_str(&format!(
            "{pad}// Fresh shader fill attached (consider .colorEffect / Metal shader)\n"
        ));
    }
    if doc.get(node, "prop:photo").is_some() {
        out.push_str(&format!("{pad}// Fresh photo grade attached\n"));
    }

    if is_text_node(doc, node) {
        let text = doc.get(node, "text").unwrap_or("");
        emit_text_view(text, &style, &pad, out, uses_hex);
        return;
    }

    let children = visible_children(doc, node);

    // Inline single plain text child into a `Text("...")` with the container's modifiers.
    if children.len() == 1 && is_text_node(doc, children[0]) {
        let child_class = doc.get(children[0], "class").unwrap_or("").trim();
        if child_class.is_empty() {
            let text = doc.get(children[0], "text").unwrap_or("");
            emit_text_view(text, &style, &pad, out, uses_hex);
            return;
        }
    }

    if children.is_empty() {
        if let Some(text) = doc.get(node, "text").filter(|t| !t.is_empty()) {
            emit_text_view(text, &style, &pad, out, uses_hex);
            return;
        }
        if let Some(src) = doc.get(node, "prop:src") {
            let url = escape_swift(&unquote_prop(src));
            out.push_str(&format!("{pad}AsyncImage(url: URL(string: \"{url}\"))\n"));
            emit_modifiers(&style, &pad, out, uses_hex);
            return;
        }
        if let Some(r) = uniform_radius(&style.radii) {
            if r >= 9000.0 {
                out.push_str(&format!("{pad}Capsule()\n"));
            } else if r > 0.0 {
                out.push_str(&format!(
                    "{pad}RoundedRectangle(cornerRadius: {})\n",
                    format_num(r)
                ));
            } else {
                out.push_str(&format!("{pad}Rectangle()\n"));
            }
        } else {
            out.push_str(&format!("{pad}Rectangle()\n"));
        }
        emit_modifiers(&style, &pad, out, uses_hex);
        return;
    }

    let has_absolute_child = children.iter().any(|c| {
        let cls = doc.get(*c, "class").unwrap_or("");
        cls.split_whitespace().any(|t| t == "absolute")
    });

    let container_head = choose_container(&style, has_absolute_child);
    out.push_str(&format!("{pad}{container_head} {{\n"));
    for child in children {
        emit_node(
            doc,
            child,
            theme,
            indent + 1,
            depth + 1,
            opts,
            out,
            uses_hex,
            warnings,
        );
    }
    out.push_str(&format!("{pad}}}\n"));
    emit_modifiers(&style, &pad, out, uses_hex);
}

fn choose_container(style: &ParsedStyle, has_absolute_child: bool) -> String {
    if has_absolute_child || style.position.as_deref() == Some("absolute") {
        return "ZStack(alignment: .topLeading)".to_string();
    }
    if matches!(style.display.as_deref(), Some("grid" | "inline-grid")) {
        let cols = extract_grid_col_count(style.grid_cols.as_deref()).unwrap_or(2);
        let col_gap = style.gap_x.unwrap_or(0.0);
        let row_gap = style.gap_y.unwrap_or(col_gap);
        return format!(
            "LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: {}), count: {cols}), spacing: {})",
            format_num(col_gap),
            format_num(row_gap)
        );
    }
    let is_row = matches!(style.display.as_deref(), Some("flex" | "inline-flex"))
        && !matches!(style.flex_dir.as_deref(), Some("column" | "column-reverse"));

    if is_row {
        let align = match style.align_items.as_deref() {
            Some("flex-start") => ".top",
            Some("flex-end") => ".bottom",
            Some("baseline") => ".firstTextBaseline",
            _ => ".center",
        };
        let spacing = style.gap_x.or(style.gap_y).unwrap_or(0.0);
        format!(
            "HStack(alignment: {align}, spacing: {})",
            format_num(spacing)
        )
    } else {
        let align = match style.align_items.as_deref() {
            Some("center") => ".center",
            Some("flex-end") => ".trailing",
            _ => ".leading",
        };
        let spacing = style.gap_y.or(style.gap_x).unwrap_or(0.0);
        format!(
            "VStack(alignment: {align}, spacing: {})",
            format_num(spacing)
        )
    }
}

fn emit_text_view(
    text: &str,
    style: &ParsedStyle,
    pad: &str,
    out: &mut String,
    uses_hex: &mut bool,
) {
    out.push_str(&format!("{pad}Text(\"{}\")\n", escape_swift(text)));
    if style.font_size.is_some() || style.font_weight.is_some() {
        let size = format_num(style.font_size.unwrap_or(16.0));
        let weight = swift_font_weight(style.font_weight.unwrap_or(400));
        out.push_str(&format!(
            "{pad}    .font(.system(size: {size}, weight: {weight}))\n"
        ));
    }
    if let Some(color) = &style.text_color {
        let expr = swift_color_expr(color, uses_hex);
        out.push_str(&format!("{pad}    .foregroundStyle({expr})\n"));
    }
    if let Some(align) = &style.text_align {
        let swift_align = match align.as_str() {
            "center" => ".center",
            "right" => ".trailing",
            _ => ".leading",
        };
        out.push_str(&format!(
            "{pad}    .multilineTextAlignment({swift_align})\n"
        ));
    }
    emit_modifiers(style, pad, out, uses_hex);
}

fn emit_modifiers(style: &ParsedStyle, pad: &str, out: &mut String, uses_hex: &mut bool) {
    let mpad = format!("{pad}    ");

    // Padding
    if style.padding.iter().any(Option::is_some) {
        let [t, r, b, l] = [
            style.padding[0].unwrap_or(0.0),
            style.padding[1].unwrap_or(0.0),
            style.padding[2].unwrap_or(0.0),
            style.padding[3].unwrap_or(0.0),
        ];
        let eq = |a: f32, b: f32| (a - b).abs() < 0.001;
        if eq(t, r) && eq(r, b) && eq(b, l) {
            out.push_str(&format!("{mpad}.padding({})\n", format_num(t)));
        } else if eq(t, b) && eq(l, r) {
            if l > 0.0 {
                out.push_str(&format!("{mpad}.padding(.horizontal, {})\n", format_num(l)));
            }
            if t > 0.0 {
                out.push_str(&format!("{mpad}.padding(.vertical, {})\n", format_num(t)));
            }
        } else {
            out.push_str(&format!(
                "{mpad}.padding(EdgeInsets(top: {}, leading: {}, bottom: {}, trailing: {}))\n",
                format_num(t),
                format_num(l),
                format_num(b),
                format_num(r)
            ));
        }
    }

    // Frame sizing
    let mut frame_args = Vec::new();
    if let Some(w) = style.width_px {
        frame_args.push(format!("width: {}", format_num(w)));
    } else if style.width_css.as_deref() == Some("100%") || style.flex_1 {
        frame_args.push("maxWidth: .infinity".to_string());
    }
    if let Some(h) = style.height_px {
        frame_args.push(format!("height: {}", format_num(h)));
    } else if style.height_css.as_deref() == Some("100%") {
        frame_args.push("maxHeight: .infinity".to_string());
    }
    if !frame_args.is_empty() {
        out.push_str(&format!("{mpad}.frame({})\n", frame_args.join(", ")));
    }

    // Background fill / gradient
    if style.gradient_dir.is_some() && style.gradient_from.is_some() && style.gradient_to.is_some()
    {
        let mut colors = Vec::new();
        if let Some(c) = &style.gradient_from {
            colors.push(swift_color_expr(c, uses_hex));
        }
        if let Some(c) = &style.gradient_via {
            colors.push(swift_color_expr(c, uses_hex));
        }
        if let Some(c) = &style.gradient_to {
            colors.push(swift_color_expr(c, uses_hex));
        }
        let (start, end) =
            swift_gradient_points(style.gradient_dir.as_deref().unwrap_or("to right"));
        out.push_str(&format!(
            "{mpad}.background(LinearGradient(colors: [{}], startPoint: {start}, endPoint: {end}))\n",
            colors.join(", ")
        ));
    } else if let Some(bg) = &style.bg_color {
        let expr = swift_color_expr(bg, uses_hex);
        out.push_str(&format!("{mpad}.background({expr})\n"));
    }

    // Corner radius
    if let Some(r) = uniform_radius(&style.radii) {
        if r >= 9000.0 {
            out.push_str(&format!("{mpad}.clipShape(Capsule())\n"));
        } else if r > 0.0 {
            out.push_str(&format!(
                "{mpad}.clipShape(RoundedRectangle(cornerRadius: {}))\n",
                format_num(r)
            ));
        }
    }

    // Border overlay
    let bw = style
        .border_widths
        .iter()
        .flatten()
        .copied()
        .fold(0.0, f32::max);
    if bw > 0.0 {
        let radius = uniform_radius(&style.radii).unwrap_or(0.0).min(999.0);
        let color_expr = style
            .border_color
            .as_deref()
            .map(|c| swift_color_expr(c, uses_hex))
            .unwrap_or_else(|| "Color.primary".to_string());
        out.push_str(&format!(
            "{mpad}.overlay(RoundedRectangle(cornerRadius: {}).stroke({color_expr}, lineWidth: {}))\n",
            format_num(radius),
            format_num(bw)
        ));
    }

    // Shadow
    if let Some(shadow) = &style.box_shadow
        && shadow != "none"
    {
        let (x, y, radius, color) = parse_primary_shadow(shadow);
        let color_expr = swift_color_expr(&color, uses_hex);
        out.push_str(&format!(
            "{mpad}.shadow(color: {color_expr}, radius: {}, x: {}, y: {})\n",
            format_num(radius),
            format_num(x),
            format_num(y)
        ));
    }

    // Opacity, rotation, blur
    if let Some(op) = style.opacity {
        out.push_str(&format!("{mpad}.opacity({})\n", format_num(op)));
    }
    if let Some(deg) = style.rotate_deg {
        out.push_str(&format!(
            "{mpad}.rotationEffect(.degrees({}))\n",
            format_num(deg)
        ));
    }
    if let Some(blur) = style.blur
        && blur > 0.0
    {
        out.push_str(&format!("{mpad}.blur(radius: {})\n", format_num(blur)));
    }
}

fn swift_color_expr(css_color: &str, uses_hex: &mut bool) -> String {
    if css_color == "transparent" {
        return "Color.clear".to_string();
    }
    if let Some((hex, alpha)) = color_to_hex_alpha(css_color) {
        *uses_hex = true;
        if alpha < 0.999 {
            return format!("Color(hex: \"{hex}\").opacity({})", format_num(alpha));
        }
        return format!("Color(hex: \"{hex}\")");
    }
    "Color.primary".to_string()
}

fn swift_font_weight(weight: u16) -> &'static str {
    match weight {
        0..=150 => ".ultraLight",
        151..=250 => ".thin",
        251..=350 => ".light",
        351..=450 => ".regular",
        451..=550 => ".medium",
        551..=650 => ".semibold",
        651..=750 => ".bold",
        751..=850 => ".heavy",
        _ => ".black",
    }
}

fn swift_gradient_points(dir: &str) -> (&'static str, &'static str) {
    match dir {
        "to bottom" => (".top", ".bottom"),
        "to top" => (".bottom", ".top"),
        "to left" => (".trailing", ".leading"),
        "to bottom right" => (".topLeading", ".bottomTrailing"),
        "to bottom left" => (".topTrailing", ".bottomLeading"),
        "to top right" => (".bottomLeading", ".topTrailing"),
        "to top left" => (".bottomTrailing", ".topLeading"),
        _ => (".leading", ".trailing"),
    }
}

fn uniform_radius(radii: &[Option<f32>; 4]) -> Option<f32> {
    if radii.iter().all(Option::is_none) {
        return None;
    }
    let max_r = radii.iter().flatten().copied().fold(0.0, f32::max);
    Some(max_r)
}

fn extract_grid_col_count(template: Option<&str>) -> Option<u16> {
    let t = template?;
    let rest = t.strip_prefix("repeat(")?;
    let first = rest.split(',').next()?.trim();
    first.parse::<u16>().ok()
}

fn parse_primary_shadow(css: &str) -> (f32, f32, f32, String) {
    let first_layer = css.split("),").next().unwrap_or(css);
    let mut nums = Vec::new();
    for tok in first_layer.split_whitespace() {
        if tok.starts_with("rgb") || tok.starts_with('#') {
            break;
        }
        if let Ok(n) = tok.trim_end_matches("px").parse::<f32>() {
            nums.push(n);
        }
    }
    let x = nums.first().copied().unwrap_or(0.0);
    let y = nums.get(1).copied().unwrap_or(4.0);
    let radius = nums.get(2).copied().unwrap_or(8.0);
    let color = if let Some(idx) = first_layer.find("rgba(") {
        let slice = &first_layer[idx..];
        if slice.ends_with(')') {
            slice.to_string()
        } else {
            format!("{slice})")
        }
    } else if let Some(idx) = first_layer.find('#') {
        first_layer[idx..]
            .split_whitespace()
            .next()
            .unwrap_or("#000000")
            .to_string()
    } else {
        "rgba(0, 0, 0, 0.15)".to_string()
    };
    (x, y, radius, color)
}

fn escape_swift(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}
