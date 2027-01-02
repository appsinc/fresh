//! Shared Tailwind class decoding and box-model extraction.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use doc::theme::Theme;

use crate::BoxModelInfo;
pub(crate) use crate::doc_util::{
    extract_theme, finalize_output, infer_semantic_tag, is_text_node, is_wrapper_node, kebab_case,
    node_name, pascal_case, unquote_prop, visible_children,
};
use crate::palette::{
    format_num, format_px, parse_length_px, resolve_blur_px, resolve_color, resolve_font_family,
    resolve_font_size_px, resolve_font_weight, resolve_letter_spacing, resolve_line_height,
    resolve_radius_px, resolve_shadow, resolve_spacing_px,
};

/// Parsed visual and layout properties extracted from a Tailwind class string.
#[derive(Debug, Clone, Default)]
pub(crate) struct ParsedStyle {
    pub display: Option<String>,
    pub flex_dir: Option<String>,
    pub flex_wrap: Option<String>,
    pub flex_1: bool,
    pub flex_grow: Option<u8>,
    pub flex_shrink: Option<u8>,
    pub justify: Option<String>,
    pub align_items: Option<String>,
    pub gap_x: Option<f32>,
    pub gap_y: Option<f32>,
    pub grid_cols: Option<String>,
    pub grid_rows: Option<String>,
    pub width_css: Option<String>,
    pub width_px: Option<f32>,
    pub height_css: Option<String>,
    pub height_px: Option<f32>,
    pub min_width_css: Option<String>,
    pub max_width_css: Option<String>,
    pub min_height_css: Option<String>,
    pub max_height_css: Option<String>,
    pub padding: [Option<f32>; 4],
    pub margin: [Option<String>; 4],
    pub margin_px: [Option<f32>; 4],
    pub position: Option<String>,
    pub inset: [Option<String>; 4],
    pub z_index: Option<String>,
    pub bg_color: Option<String>,
    pub bg_image: Option<String>,
    pub gradient_dir: Option<String>,
    pub gradient_from: Option<String>,
    pub gradient_via: Option<String>,
    pub gradient_to: Option<String>,
    pub text_color: Option<String>,
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    pub font_weight: Option<u16>,
    pub line_height: Option<String>,
    pub letter_spacing: Option<String>,
    pub text_align: Option<String>,
    pub italic: bool,
    pub text_decoration: Option<String>,
    pub text_transform: Option<String>,
    pub whitespace: Option<String>,
    pub border_widths: [Option<f32>; 4],
    pub border_style: Option<String>,
    pub border_color: Option<String>,
    pub radii: [Option<f32>; 4],
    pub box_shadow: Option<String>,
    pub opacity: Option<f32>,
    pub blur: Option<f32>,
    pub backdrop_blur: Option<f32>,
    pub rotate_deg: Option<f32>,
    pub scale_x: Option<f32>,
    pub scale_y: Option<f32>,
    pub overflow: Option<String>,
    pub overflow_x: Option<String>,
    pub overflow_y: Option<String>,
    /// Variant-prefixed classes `(variants, utility)` preserved for CSS rules.
    pub variants: Vec<(Vec<String>, String)>,
}

impl ParsedStyle {
    /// Parse a Tailwind `class` string against the document's `@theme`.
    pub(crate) fn from_class_str(class_str: &str, theme: &Theme) -> Self {
        let mut style = Self::default();
        for token in class_str.split_whitespace() {
            let (variants, utility) = split_variant_prefixes(token);
            if !variants.is_empty() {
                style.variants.push((variants, utility.to_string()));
                continue;
            }
            style.apply_utility(utility, theme);
        }
        style
    }

    pub(crate) fn apply_utility(&mut self, utility: &str, theme: &Theme) {
        if self.apply_bare(utility) {
            return;
        }
        let (neg, body) = match utility.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, utility),
        };
        let sign = |v: f32| if neg { -v } else { v };

        if self.apply_layout_and_sizing(body, sign, theme) {
            return;
        }
        if self.apply_spacing_and_position(body, sign, theme) {
            return;
        }
        if self.apply_fill_and_border(body, theme) {
            return;
        }
        self.apply_typography_and_effects(body, sign, theme);
    }

    fn apply_bare(&mut self, utility: &str) -> bool {
        match utility {
            "flex" => self.display = Some("flex".to_string()),
            "inline-flex" => self.display = Some("inline-flex".to_string()),
            "grid" => self.display = Some("grid".to_string()),
            "inline-grid" => self.display = Some("inline-grid".to_string()),
            "block" => self.display = Some("block".to_string()),
            "inline" => self.display = Some("inline".to_string()),
            "inline-block" => self.display = Some("inline-block".to_string()),
            "hidden" => self.display = Some("none".to_string()),
            "flex-row" => self.flex_dir = Some("row".to_string()),
            "flex-row-reverse" => self.flex_dir = Some("row-reverse".to_string()),
            "flex-col" => self.flex_dir = Some("column".to_string()),
            "flex-col-reverse" => self.flex_dir = Some("column-reverse".to_string()),
            "flex-wrap" => self.flex_wrap = Some("wrap".to_string()),
            "flex-wrap-reverse" => self.flex_wrap = Some("wrap-reverse".to_string()),
            "flex-nowrap" => self.flex_wrap = Some("nowrap".to_string()),
            "flex-1" => self.flex_1 = true,
            "grow" => self.flex_grow = Some(1),
            "grow-0" => self.flex_grow = Some(0),
            "shrink" => self.flex_shrink = Some(1),
            "shrink-0" => self.flex_shrink = Some(0),
            "static" | "relative" | "absolute" | "fixed" | "sticky" => {
                self.position = Some(utility.to_string());
            }
            "border" => {
                self.border_widths = [Some(1.0); 4];
                self.border_style.get_or_insert_with(|| "solid".to_string());
            }
            "border-solid" => self.border_style = Some("solid".to_string()),
            "border-dashed" => self.border_style = Some("dashed".to_string()),
            "border-dotted" => self.border_style = Some("dotted".to_string()),
            "border-none" => {
                self.border_style = Some("none".to_string());
                self.border_widths = [Some(0.0); 4];
            }
            "rounded" => self.radii = [Some(4.0); 4],
            "italic" => self.italic = true,
            "not-italic" => self.italic = false,
            "underline" => self.text_decoration = Some("underline".to_string()),
            "overline" => self.text_decoration = Some("overline".to_string()),
            "line-through" => self.text_decoration = Some("line-through".to_string()),
            "no-underline" => self.text_decoration = Some("none".to_string()),
            "uppercase" => self.text_transform = Some("uppercase".to_string()),
            "lowercase" => self.text_transform = Some("lowercase".to_string()),
            "capitalize" => self.text_transform = Some("capitalize".to_string()),
            "normal-case" => self.text_transform = Some("none".to_string()),
            "text-left" => self.text_align = Some("left".to_string()),
            "text-center" => self.text_align = Some("center".to_string()),
            "text-right" => self.text_align = Some("right".to_string()),
            "text-justify" => self.text_align = Some("justify".to_string()),
            "truncate" => {
                self.overflow = Some("hidden".to_string());
                self.whitespace = Some("nowrap".to_string());
            }
            "shadow" => {
                self.box_shadow = Some(
                    "0 1px 3px 0 rgba(0, 0, 0, 0.1), 0 1px 2px -1px rgba(0, 0, 0, 0.1)".into(),
                );
            }
            "blur" => self.blur = Some(8.0),
            "backdrop-blur" => self.backdrop_blur = Some(8.0),
            _ => return false,
        }
        true
    }

    fn apply_layout_and_sizing(
        &mut self,
        body: &str,
        _sign: impl Fn(f32) -> f32,
        theme: &Theme,
    ) -> bool {
        if let Some(val) = body.strip_prefix("justify-") {
            self.justify = Some(
                match val {
                    "start" => "flex-start",
                    "end" => "flex-end",
                    "center" => "center",
                    "between" => "space-between",
                    "around" => "space-around",
                    "evenly" => "space-evenly",
                    other => other,
                }
                .to_string(),
            );
            return true;
        }
        if let Some(val) = body.strip_prefix("items-") {
            self.align_items = Some(
                match val {
                    "start" => "flex-start",
                    "end" => "flex-end",
                    "center" => "center",
                    "stretch" => "stretch",
                    "baseline" => "baseline",
                    other => other,
                }
                .to_string(),
            );
            return true;
        }
        if let Some(val) = body.strip_prefix("grid-cols-") {
            self.grid_cols = Some(resolve_grid_template(val));
            return true;
        }
        if let Some(val) = body.strip_prefix("grid-rows-") {
            self.grid_rows = Some(resolve_grid_template(val));
            return true;
        }
        if let Some(val) = body.strip_prefix("min-w-") {
            self.min_width_css = resolve_size_css(val, theme).map(|(c, _)| c);
            return true;
        }
        if let Some(val) = body.strip_prefix("max-w-") {
            self.max_width_css = resolve_max_w_css(val, theme);
            return true;
        }
        if let Some(val) = body.strip_prefix("min-h-") {
            self.min_height_css = resolve_size_css(val, theme).map(|(c, _)| c);
            return true;
        }
        if let Some(val) = body.strip_prefix("max-h-") {
            self.max_height_css = resolve_size_css(val, theme).map(|(c, _)| c);
            return true;
        }
        if let Some(val) = body.strip_prefix("size-") {
            if let Some((css, px)) = resolve_size_css(val, theme) {
                self.width_css = Some(css.clone());
                self.height_css = Some(css);
                self.width_px = px;
                self.height_px = px;
            }
            return true;
        }
        if let Some(val) = body.strip_prefix("w-") {
            if let Some((css, px)) = resolve_size_css(val, theme) {
                self.width_css = Some(css);
                self.width_px = px;
            }
            return true;
        }
        if let Some(val) = body.strip_prefix("h-") {
            if let Some((css, px)) = resolve_size_css(val, theme) {
                self.height_css = Some(css);
                self.height_px = px;
            }
            return true;
        }
        false
    }

    fn apply_spacing_and_position(
        &mut self,
        body: &str,
        sign: impl Fn(f32) -> f32,
        theme: &Theme,
    ) -> bool {
        if let Some(val) = body.strip_prefix("gap-x-") {
            self.gap_x = resolve_spacing_px(val, theme);
            return true;
        }
        if let Some(val) = body.strip_prefix("gap-y-") {
            self.gap_y = resolve_spacing_px(val, theme);
            return true;
        }
        if let Some(val) = body.strip_prefix("gap-") {
            if let Some(px) = resolve_spacing_px(val, theme) {
                self.gap_x = Some(px);
                self.gap_y = Some(px);
            }
            return true;
        }
        for (prefix, sides) in [
            ("px-", &[1usize, 3][..]),
            ("py-", &[0, 2]),
            ("pt-", &[0]),
            ("pr-", &[1]),
            ("pb-", &[2]),
            ("pl-", &[3]),
            ("p-", &[0, 1, 2, 3]),
        ] {
            if let Some(val) = body.strip_prefix(prefix) {
                if let Some(px) = resolve_spacing_px(val, theme) {
                    for &s in sides {
                        self.padding[s] = Some(px);
                    }
                }
                return true;
            }
        }
        for (prefix, sides) in [
            ("mx-", &[1usize, 3][..]),
            ("my-", &[0, 2]),
            ("mt-", &[0]),
            ("mr-", &[1]),
            ("mb-", &[2]),
            ("ml-", &[3]),
            ("m-", &[0, 1, 2, 3]),
        ] {
            if let Some(val) = body.strip_prefix(prefix) {
                if val == "auto" {
                    for &s in sides {
                        self.margin[s] = Some("auto".to_string());
                    }
                } else if let Some(px) = resolve_spacing_px(val, theme) {
                    let signed = sign(px);
                    for &s in sides {
                        self.margin[s] = Some(format_px(signed));
                        self.margin_px[s] = Some(signed);
                    }
                }
                return true;
            }
        }
        for (prefix, sides) in [
            ("inset-x-", &[1usize, 3][..]),
            ("inset-y-", &[0, 2]),
            ("inset-", &[0, 1, 2, 3]),
            ("top-", &[0]),
            ("right-", &[1]),
            ("bottom-", &[2]),
            ("left-", &[3]),
        ] {
            if let Some(val) = body.strip_prefix(prefix) {
                let css = if val == "auto" {
                    Some("auto".to_string())
                } else if val == "full" {
                    Some("100%".to_string())
                } else {
                    resolve_spacing_px(val, theme).map(|px| format_px(sign(px)))
                };
                if let Some(c) = css {
                    for &s in sides {
                        self.inset[s] = Some(c.clone());
                    }
                }
                return true;
            }
        }
        if let Some(val) = body.strip_prefix("z-") {
            self.z_index = Some(val.trim_matches(|c| c == '[' || c == ']').to_string());
            return true;
        }
        false
    }

    fn apply_fill_and_border(&mut self, body: &str, theme: &Theme) -> bool {
        if let Some(dir) = body
            .strip_prefix("bg-linear-to-")
            .or_else(|| body.strip_prefix("bg-gradient-to-"))
        {
            self.gradient_dir = Some(gradient_direction_css(dir).to_string());
            return true;
        }
        if let Some(angle) = body.strip_prefix("bg-linear-")
            && let Ok(deg) = angle.parse::<i32>()
        {
            self.gradient_dir = Some(format!("{deg}deg"));
            return true;
        }
        if let Some(val) = body.strip_prefix("from-") {
            if let Some(c) = resolve_color(val, theme) {
                self.gradient_from = Some(c);
            }
            return true;
        }
        if let Some(val) = body.strip_prefix("via-") {
            if let Some(c) = resolve_color(val, theme) {
                self.gradient_via = Some(c);
            }
            return true;
        }
        if let Some(val) = body.strip_prefix("to-") {
            if let Some(c) = resolve_color(val, theme) {
                self.gradient_to = Some(c);
            }
            return true;
        }
        if let Some(val) = body.strip_prefix("bg-") {
            if let Some(inner) = val.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
                && inner.starts_with("url(")
            {
                self.bg_image = Some(inner.to_string());
                return true;
            }
            if let Some(c) = resolve_color(val, theme) {
                self.bg_color = Some(c);
            }
            return true;
        }
        for (prefix, corners) in [
            ("rounded-tl-", &[0usize][..]),
            ("rounded-tr-", &[1]),
            ("rounded-br-", &[2]),
            ("rounded-bl-", &[3]),
            ("rounded-t-", &[0, 1]),
            ("rounded-r-", &[1, 2]),
            ("rounded-b-", &[2, 3]),
            ("rounded-l-", &[0, 3]),
            ("rounded-", &[0, 1, 2, 3]),
        ] {
            if let Some(val) = body.strip_prefix(prefix) {
                if let Some(px) = resolve_radius_px(val, theme) {
                    for &c in corners {
                        self.radii[c] = Some(px);
                    }
                }
                return true;
            }
        }
        for (prefix, sides) in [
            ("border-t-", &[0usize][..]),
            ("border-r-", &[1]),
            ("border-b-", &[2]),
            ("border-l-", &[3]),
            ("border-x-", &[1, 3]),
            ("border-y-", &[0, 2]),
        ] {
            if let Some(val) = body.strip_prefix(prefix) {
                if let Ok(px) = val.parse::<f32>() {
                    for &s in sides {
                        self.border_widths[s] = Some(px);
                    }
                    self.border_style.get_or_insert_with(|| "solid".to_string());
                } else if let Some(inner) = val.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
                    && let Some(px) = parse_length_px(inner)
                {
                    for &s in sides {
                        self.border_widths[s] = Some(px);
                    }
                    self.border_style.get_or_insert_with(|| "solid".to_string());
                }
                return true;
            }
        }
        if let Some(val) = body.strip_prefix("border-") {
            if let Ok(px) = val.parse::<f32>() {
                self.border_widths = [Some(px); 4];
                self.border_style.get_or_insert_with(|| "solid".to_string());
            } else if let Some(c) = resolve_color(val, theme) {
                self.border_color = Some(c);
                if self.border_widths.iter().all(Option::is_none) {
                    self.border_widths = [Some(1.0); 4];
                }
                self.border_style.get_or_insert_with(|| "solid".to_string());
            } else if let Some(inner) = val.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
                && let Some(px) = parse_length_px(inner)
            {
                self.border_widths = [Some(px); 4];
                self.border_style.get_or_insert_with(|| "solid".to_string());
            }
            return true;
        }
        false
    }

    fn apply_typography_and_effects(
        &mut self,
        body: &str,
        sign: impl Fn(f32) -> f32,
        theme: &Theme,
    ) {
        if let Some(val) = body.strip_prefix("text-") {
            if let Some(px) = resolve_font_size_px(val, theme) {
                self.font_size = Some(px);
            } else if let Some(c) = resolve_color(val, theme) {
                self.text_color = Some(c);
            }
        } else if let Some(val) = body.strip_prefix("font-") {
            if let Some(w) = resolve_font_weight(val, theme) {
                self.font_weight = Some(w);
            } else if let Some(f) = resolve_font_family(val, theme) {
                self.font_family = Some(f);
            }
        } else if let Some(val) = body.strip_prefix("leading-") {
            self.line_height = resolve_line_height(val, theme);
        } else if let Some(val) = body.strip_prefix("tracking-") {
            self.letter_spacing = resolve_letter_spacing(val, theme);
        } else if let Some(val) = body.strip_prefix("whitespace-") {
            self.whitespace = Some(val.to_string());
        } else if let Some(val) = body.strip_prefix("shadow-") {
            self.box_shadow = resolve_shadow(val, theme);
        } else if let Some(val) = body.strip_prefix("opacity-") {
            let trimmed = val
                .trim_matches(|c| c == '[' || c == ']')
                .trim_end_matches('%');
            if let Ok(n) = trimmed.parse::<f32>() {
                let norm = if n > 1.0 || val.ends_with("%]") || !val.starts_with('[') {
                    n / 100.0
                } else {
                    n
                };
                self.opacity = Some(norm.clamp(0.0, 1.0));
            }
        } else if let Some(val) = body.strip_prefix("backdrop-blur-") {
            self.backdrop_blur = resolve_blur_px(val, theme);
        } else if let Some(val) = body.strip_prefix("blur-") {
            self.blur = resolve_blur_px(val, theme);
        } else if let Some(val) = body.strip_prefix("rotate-") {
            let inner = val
                .trim_matches(|c| c == '[' || c == ']')
                .trim_end_matches("deg");
            if let Ok(deg) = inner.parse::<f32>() {
                self.rotate_deg = Some(sign(deg));
            }
        } else if let Some(val) = body.strip_prefix("scale-x-") {
            if let Ok(pct) = val.parse::<f32>() {
                self.scale_x = Some(sign(pct / 100.0));
            }
        } else if let Some(val) = body.strip_prefix("scale-y-") {
            if let Ok(pct) = val.parse::<f32>() {
                self.scale_y = Some(sign(pct / 100.0));
            }
        } else if let Some(val) = body.strip_prefix("scale-") {
            if let Ok(pct) = val.parse::<f32>() {
                let s = sign(pct / 100.0);
                self.scale_x = Some(s);
                self.scale_y = Some(s);
            }
        } else if let Some(val) = body.strip_prefix("overflow-x-") {
            self.overflow_x = Some(val.to_string());
        } else if let Some(val) = body.strip_prefix("overflow-y-") {
            self.overflow_y = Some(val.to_string());
        } else if let Some(val) = body.strip_prefix("overflow-") {
            self.overflow = Some(val.to_string());
        }
    }

    /// Build a CSS linear-gradient string if gradient utilities were present.
    pub(crate) fn gradient_css(&self) -> Option<String> {
        let dir = self.gradient_dir.as_deref()?;
        let mut stops = Vec::new();
        if let Some(from) = &self.gradient_from {
            stops.push(from.as_str());
        }
        if let Some(via) = &self.gradient_via {
            stops.push(via.as_str());
        }
        if let Some(to) = &self.gradient_to {
            stops.push(to.as_str());
        }
        if stops.len() < 2 {
            return None;
        }
        Some(format!("linear-gradient({dir}, {})", stops.join(", ")))
    }

    /// Convert to a `BoxModelInfo` summary for the inspector panel.
    pub(crate) fn to_box_model(&self) -> BoxModelInfo {
        let padding = [
            self.padding[0].unwrap_or(0.0),
            self.padding[1].unwrap_or(0.0),
            self.padding[2].unwrap_or(0.0),
            self.padding[3].unwrap_or(0.0),
        ];
        let margin = [
            self.margin_px[0].unwrap_or(0.0),
            self.margin_px[1].unwrap_or(0.0),
            self.margin_px[2].unwrap_or(0.0),
            self.margin_px[3].unwrap_or(0.0),
        ];
        let radius = [
            self.radii[0].unwrap_or(0.0),
            self.radii[1].unwrap_or(0.0),
            self.radii[2].unwrap_or(0.0),
            self.radii[3].unwrap_or(0.0),
        ];
        let border_width = self
            .border_widths
            .iter()
            .flatten()
            .copied()
            .fold(0.0, f32::max);
        let display = self.display.clone().unwrap_or_else(|| "block".to_string());
        let direction = if display == "flex" || display == "inline-flex" {
            Some(self.flex_dir.clone().unwrap_or_else(|| "row".to_string()))
        } else {
            None
        };
        let background = self.bg_color.clone().or_else(|| self.gradient_css());
        BoxModelInfo {
            width: self.width_css.clone(),
            height: self.height_css.clone(),
            padding,
            margin,
            gap: self.gap_x.or(self.gap_y),
            display,
            direction,
            border_width,
            border_color: self.border_color.clone(),
            radius,
            background,
            color: self.text_color.clone(),
            font_size: self.font_size,
            font_weight: self.font_weight,
        }
    }
}

fn split_variant_prefixes(token: &str) -> (Vec<String>, &str) {
    let mut variants = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, b) in token.bytes().enumerate() {
        match b {
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            b':' if depth == 0 => {
                variants.push(token[start..i].to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    (variants, &token[start..])
}

fn resolve_grid_template(val: &str) -> String {
    if val == "none" {
        return "none".to_string();
    }
    if let Some(inner) = val.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return inner.replace('_', " ");
    }
    if let Ok(n) = val.parse::<u16>() {
        return format!("repeat({n}, minmax(0, 1fr))");
    }
    val.to_string()
}

fn resolve_size_css(val: &str, theme: &Theme) -> Option<(String, Option<f32>)> {
    if let Some(inner) = val.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return Some((inner.to_string(), parse_length_px(inner)));
    }
    match val {
        "full" => return Some(("100%".to_string(), None)),
        "screen" => return Some(("100vw".to_string(), None)),
        "auto" => return Some(("auto".to_string(), None)),
        "fit" => return Some(("fit-content".to_string(), None)),
        "min" => return Some(("min-content".to_string(), None)),
        "max" => return Some(("max-content".to_string(), None)),
        _ => {}
    }
    if let Some((a, b)) = val.split_once('/')
        && let (Ok(num), Ok(den)) = (a.parse::<f32>(), b.parse::<f32>())
        && den > 0.0
    {
        let pct = format_num((num / den) * 100.0);
        return Some((format!("{pct}%"), None));
    }
    let px = resolve_spacing_px(val, theme)?;
    Some((format_px(px), Some(px)))
}

fn resolve_max_w_css(val: &str, theme: &Theme) -> Option<String> {
    if let Some(v) = theme.get(doc::theme::Namespace::Container, val) {
        return Some(v.to_string());
    }
    let named = match val {
        "xs" => Some("320px"),
        "sm" => Some("384px"),
        "md" => Some("448px"),
        "lg" => Some("512px"),
        "xl" => Some("576px"),
        "2xl" => Some("672px"),
        "3xl" => Some("768px"),
        "4xl" => Some("896px"),
        "5xl" => Some("1024px"),
        "6xl" => Some("1152px"),
        "7xl" => Some("1280px"),
        "none" => Some("none"),
        _ => None,
    };
    if let Some(s) = named {
        return Some(s.to_string());
    }
    resolve_size_css(val, theme).map(|(c, _)| c)
}

fn gradient_direction_css(dir: &str) -> &'static str {
    match dir {
        "t" => "to top",
        "tr" => "to top right",
        "r" => "to right",
        "br" => "to bottom right",
        "b" => "to bottom",
        "bl" => "to bottom left",
        "l" => "to left",
        "tl" => "to top left",
        _ => "to right",
    }
}
