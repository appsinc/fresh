//! Mapping CSS declarations to Fresh's Tailwind CSS v4 utility subset.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::palette::{format_num, parse_length_px};

/// Map one CSS `(property, value)` declaration to zero or more Tailwind classes.
pub(crate) fn css_decl_to_tailwind(prop: &str, val: &str) -> Vec<String> {
    let v = val.trim();
    match prop {
        "display" => match v {
            "flex" => vec!["flex".into()],
            "inline-flex" => vec!["inline-flex".into()],
            "grid" => vec!["grid".into()],
            "inline-grid" => vec!["inline-grid".into()],
            "block" => vec!["block".into()],
            "inline" => vec!["inline".into()],
            "inline-block" => vec!["inline-block".into()],
            "none" => vec!["hidden".into()],
            _ => Vec::new(),
        },
        "flex-direction" => match v {
            "row" => vec!["flex-row".into()],
            "row-reverse" => vec!["flex-row-reverse".into()],
            "column" => vec!["flex-col".into()],
            "column-reverse" => vec!["flex-col-reverse".into()],
            _ => Vec::new(),
        },
        "flex-wrap" => match v {
            "wrap" => vec!["flex-wrap".into()],
            "nowrap" => vec!["flex-nowrap".into()],
            "wrap-reverse" => vec!["flex-wrap-reverse".into()],
            _ => Vec::new(),
        },
        "justify-content" => match v {
            "flex-start" | "start" => vec!["justify-start".into()],
            "flex-end" | "end" => vec!["justify-end".into()],
            "center" => vec!["justify-center".into()],
            "space-between" => vec!["justify-between".into()],
            _ => Vec::new(),
        },
        "align-items" => match v {
            "flex-start" | "start" => vec!["items-start".into()],
            "flex-end" | "end" => vec!["items-end".into()],
            "center" => vec!["items-center".into()],
            "stretch" => vec!["items-stretch".into()],
            "baseline" => vec!["items-baseline".into()],
            _ => Vec::new(),
        },
        "gap" => map_spacing_stem("gap", v).into_iter().collect(),
        "column-gap" => map_spacing_stem("gap-x", v).into_iter().collect(),
        "row-gap" => map_spacing_stem("gap-y", v).into_iter().collect(),
        "grid-template-columns" => map_grid_cols(v).into_iter().collect(),
        "width" => map_size_stem("w", v).into_iter().collect(),
        "height" => map_size_stem("h", v).into_iter().collect(),
        "min-width" => map_size_stem("min-w", v).into_iter().collect(),
        "max-width" => map_size_stem("max-w", v).into_iter().collect(),
        "min-height" => map_size_stem("min-h", v).into_iter().collect(),
        "max-height" => map_size_stem("max-h", v).into_iter().collect(),
        "padding" => map_box_shorthand("p", v),
        "padding-top" => map_spacing_stem("pt", v).into_iter().collect(),
        "padding-right" => map_spacing_stem("pr", v).into_iter().collect(),
        "padding-bottom" => map_spacing_stem("pb", v).into_iter().collect(),
        "padding-left" => map_spacing_stem("pl", v).into_iter().collect(),
        "margin" => map_box_shorthand("m", v),
        "margin-top" => map_spacing_stem("mt", v).into_iter().collect(),
        "margin-right" => map_spacing_stem("mr", v).into_iter().collect(),
        "margin-bottom" => map_spacing_stem("mb", v).into_iter().collect(),
        "margin-left" => map_spacing_stem("ml", v).into_iter().collect(),
        "background-color" | "background" => map_color_stem("bg", v).into_iter().collect(),
        "color" => map_color_stem("text", v).into_iter().collect(),
        "font-size" => map_font_size(v).into_iter().collect(),
        "font-weight" => map_font_weight(v).into_iter().collect(),
        "line-height" => vec![format!("leading-[{}]", v.replace(' ', "_"))],
        "letter-spacing" => vec![format!("tracking-[{}]", v.replace(' ', "_"))],
        "text-align" => match v {
            "left" | "center" | "right" | "justify" => vec![format!("text-{v}")],
            _ => Vec::new(),
        },
        "font-style" => match v {
            "italic" => vec!["italic".into()],
            "normal" => vec!["not-italic".into()],
            _ => Vec::new(),
        },
        "text-decoration" => match v {
            "underline" => vec!["underline".into()],
            "line-through" => vec!["line-through".into()],
            "none" => vec!["no-underline".into()],
            _ => Vec::new(),
        },
        "text-transform" => match v {
            "uppercase" => vec!["uppercase".into()],
            "lowercase" => vec!["lowercase".into()],
            "capitalize" => vec!["capitalize".into()],
            "none" => vec!["normal-case".into()],
            _ => Vec::new(),
        },
        "border-radius" => map_radius(v).into_iter().collect(),
        "border" => map_border_shorthand(v),
        "border-width" => map_border_width(v).into_iter().collect(),
        "border-color" => map_color_stem("border", v).into_iter().collect(),
        "opacity" => map_opacity(v).into_iter().collect(),
        "overflow" => match v {
            "hidden" | "auto" | "scroll" | "visible" | "clip" => vec![format!("overflow-{v}")],
            _ => Vec::new(),
        },
        "overflow-x" => match v {
            "hidden" | "auto" | "scroll" | "visible" | "clip" => vec![format!("overflow-x-{v}")],
            _ => Vec::new(),
        },
        "overflow-y" => match v {
            "hidden" | "auto" | "scroll" | "visible" | "clip" => vec![format!("overflow-y-{v}")],
            _ => Vec::new(),
        },
        "position" => match v {
            "static" | "relative" | "absolute" | "fixed" | "sticky" => vec![v.to_string()],
            _ => Vec::new(),
        },
        "top" => map_spacing_stem("top", v).into_iter().collect(),
        "right" => map_spacing_stem("right", v).into_iter().collect(),
        "bottom" => map_spacing_stem("bottom", v).into_iter().collect(),
        "left" => map_spacing_stem("left", v).into_iter().collect(),
        "inset" => map_spacing_stem("inset", v).into_iter().collect(),
        "z-index" => vec![format!("z-{v}")],
        "box-shadow" => {
            if v == "none" {
                vec!["shadow-none".into()]
            } else {
                vec![format!("shadow-[{}]", v.replace(' ', "_"))]
            }
        }
        "filter" => v
            .strip_prefix("blur(")
            .and_then(|s| s.strip_suffix(')'))
            .map(|inner| vec![format!("blur-[{}]", inner.trim())])
            .unwrap_or_default(),
        "backdrop-filter" => v
            .strip_prefix("blur(")
            .and_then(|s| s.strip_suffix(')'))
            .map(|inner| vec![format!("backdrop-blur-[{}]", inner.trim())])
            .unwrap_or_default(),
        "flex" => {
            if v.starts_with("1 ") || v == "1" {
                vec!["flex-1".into()]
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    }
}

fn map_spacing_stem(stem: &str, val: &str) -> Option<String> {
    if val == "auto" {
        return Some(format!("{stem}-auto"));
    }
    let px = parse_length_px(val)?;
    if px < 0.0 {
        return Some(format!("-{stem}-[{}px]", format_num(-px)));
    }
    if px.abs() < 0.001 {
        return Some(format!("{stem}-0"));
    }
    if (px - 1.0).abs() < 0.001 {
        return Some(format!("{stem}-px"));
    }
    let steps = px / 4.0;
    if (steps - steps.round()).abs() < 0.001 && steps <= 96.0 {
        return Some(format!("{stem}-{}", steps.round() as u32));
    }
    Some(format!("{stem}-[{}px]", format_num(px)))
}

fn map_size_stem(stem: &str, val: &str) -> Option<String> {
    match val {
        "100%" => Some(format!("{stem}-full")),
        "100vw" | "100vh" => Some(format!("{stem}-screen")),
        "auto" => Some(format!("{stem}-auto")),
        "fit-content" => Some(format!("{stem}-fit")),
        _ if val.ends_with('%') => Some(format!("{stem}-[{val}]")),
        _ => map_spacing_stem(stem, val),
    }
}

fn map_box_shorthand(prefix: &str, val: &str) -> Vec<String> {
    let parts: Vec<&str> = val.split_whitespace().collect();
    match parts.as_slice() {
        [all] => map_spacing_stem(prefix, all).into_iter().collect(),
        [y, x] => {
            let mut out = Vec::new();
            if let Some(c) = map_spacing_stem(&format!("{prefix}y"), y) {
                out.push(c);
            }
            if let Some(c) = map_spacing_stem(&format!("{prefix}x"), x) {
                out.push(c);
            }
            out
        }
        [t, r, b, l] => {
            let mut out = Vec::new();
            for (side, v) in [("t", t), ("r", r), ("b", b), ("l", l)] {
                if let Some(c) = map_spacing_stem(&format!("{prefix}{side}"), v) {
                    out.push(c);
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

fn map_color_stem(stem: &str, val: &str) -> Option<String> {
    let lower = val.to_ascii_lowercase();
    match lower.as_str() {
        "transparent" => Some(format!("{stem}-transparent")),
        "currentcolor" => Some(format!("{stem}-current")),
        "#fff" | "#ffffff" | "white" => Some(format!("{stem}-white")),
        "#000" | "#000000" | "black" => Some(format!("{stem}-black")),
        _ if val.starts_with('#') || lower.starts_with("rgb(") || lower.starts_with("rgba(") => {
            Some(format!("{stem}-[{}]", val.replace(' ', "")))
        }
        _ => None,
    }
}

fn map_font_size(val: &str) -> Option<String> {
    let px = parse_length_px(val)?;
    let named = match px.round() as i32 {
        12 => Some("xs"),
        14 => Some("sm"),
        16 => Some("base"),
        18 => Some("lg"),
        20 => Some("xl"),
        24 => Some("2xl"),
        30 => Some("3xl"),
        36 => Some("4xl"),
        48 => Some("5xl"),
        _ => None,
    };
    if let Some(tok) = named {
        Some(format!("text-{tok}"))
    } else {
        Some(format!("text-[{}px]", format_num(px)))
    }
}

fn map_font_weight(val: &str) -> Option<String> {
    let w = match val.to_ascii_lowercase().as_str() {
        "100" | "thin" => "thin",
        "200" => "extralight",
        "300" | "light" => "light",
        "400" | "normal" => "normal",
        "500" | "medium" => "medium",
        "600" | "semibold" => "semibold",
        "700" | "bold" => "bold",
        "800" | "extrabold" => "extrabold",
        "900" | "black" => "black",
        _ => return None,
    };
    Some(format!("font-{w}"))
}

fn map_radius(val: &str) -> Option<String> {
    if val == "9999px" || val == "50%" {
        return Some("rounded-full".to_string());
    }
    let px = parse_length_px(val)?;
    let tok = match px.round() as i32 {
        0 => Some("none"),
        2 => Some("xs"),
        4 => Some("sm"),
        6 => Some("md"),
        8 => Some("lg"),
        12 => Some("xl"),
        16 => Some("2xl"),
        24 => Some("3xl"),
        _ => None,
    };
    if let Some(t) = tok {
        Some(format!("rounded-{t}"))
    } else {
        Some(format!("rounded-[{}px]", format_num(px)))
    }
}

fn map_border_shorthand(val: &str) -> Vec<String> {
    if val == "none" {
        return vec!["border-none".into()];
    }
    let mut out = Vec::new();
    for tok in val.split_whitespace() {
        if let Some(w) = map_border_width(tok) {
            out.push(w);
        } else if matches!(tok, "solid" | "dashed" | "dotted") {
            if tok != "solid" {
                out.push(format!("border-{tok}"));
            }
        } else if let Some(c) = map_color_stem("border", tok) {
            out.push(c);
        }
    }
    out
}

fn map_border_width(val: &str) -> Option<String> {
    let px = parse_length_px(val)?;
    let n = px.round() as u32;
    if n == 1 {
        Some("border".to_string())
    } else {
        Some(format!("border-{n}"))
    }
}

fn map_opacity(val: &str) -> Option<String> {
    let n: f32 = val.trim_end_matches('%').parse().ok()?;
    let pct = if val.ends_with('%') || n > 1.0 {
        n.round() as u16
    } else {
        (n * 100.0).round() as u16
    };
    Some(format!("opacity-{}", pct.min(100)))
}

fn map_grid_cols(val: &str) -> Option<String> {
    if let Some(rest) = val.strip_prefix("repeat(")
        && let Some(count) = rest
            .split(',')
            .next()
            .and_then(|s| s.trim().parse::<u16>().ok())
    {
        return Some(format!("grid-cols-{count}"));
    }
    None
}
