//! Standard Tailwind v4 color, spacing, typography, radius, and shadow scales
//! used as fallbacks when a document `@theme` node does not override a token.

use alloc::format;
use alloc::string::{String, ToString};

use doc::theme::{Namespace, Theme};

/// Resolve a Tailwind color token (with optional `/opacity` suffix or arbitrary
/// `[#hex]` syntax) to a CSS color string (`#RRGGBB`, `rgba(...)`, or keyword).
pub(crate) fn resolve_color(raw: &str, theme: &Theme) -> Option<String> {
    let (base, alpha) = split_alpha(raw);
    let resolved = resolve_base_color(base, theme)?;
    if let Some(a) = alpha
        && let Some((r, g, b, _)) = parse_hex_rgba(&resolved)
    {
        return Some(format!("rgba({r}, {g}, {b}, {})", format_alpha(a)));
    }
    Some(resolved)
}

/// Resolve a color string (hex or rgba) to `(hex_rrggbb, alpha_0_to_1)`.
pub(crate) fn color_to_hex_alpha(color: &str) -> Option<(String, f32)> {
    let trimmed = color.trim();
    if let Some((r, g, b, a)) = parse_hex_rgba(trimmed) {
        return Some((format!("#{r:02X}{g:02X}{b:02X}"), a));
    }
    if let Some(inner) = trimmed
        .strip_prefix("rgba(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let parts: alloc::vec::Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() == 4 {
            let r: u8 = parts[0].parse().ok()?;
            let g: u8 = parts[1].parse().ok()?;
            let b: u8 = parts[2].parse().ok()?;
            let a: f32 = parts[3].parse().ok()?;
            return Some((format!("#{r:02X}{g:02X}{b:02X}"), a.clamp(0.0, 1.0)));
        }
    }
    if let Some(inner) = trimmed
        .strip_prefix("rgb(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let parts: alloc::vec::Vec<&str> = inner
            .split(|c: char| c == ',' || c == '/' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() >= 3 {
            let r: u8 = parts[0].parse().ok()?;
            let g: u8 = parts[1].parse().ok()?;
            let b: u8 = parts[2].parse().ok()?;
            let a: f32 = parts.get(3).and_then(|v| v.parse().ok()).unwrap_or(1.0);
            return Some((format!("#{r:02X}{g:02X}{b:02X}"), a.clamp(0.0, 1.0)));
        }
    }
    None
}

/// Convert a CSS color to normalized linear-ish sRGB `[r, g, b, a]` in `0.0..=1.0`.
pub(crate) fn color_to_rgba_f32(color: &str) -> Option<[f32; 4]> {
    let (hex, a) = color_to_hex_alpha(color)?;
    let (r, g, b, _) = parse_hex_rgba(&hex)?;
    Some([
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        a,
    ])
}

/// Parse `#RGB`, `#RGBA`, `#RRGGBB`, or `#RRGGBBAA` to `(r, g, b, alpha_0_1)`.
pub(crate) fn parse_hex_rgba(raw: &str) -> Option<(u8, u8, u8, f32)> {
    let hex = raw.trim().strip_prefix('#')?;
    let nibble = |i: usize| -> Option<u8> {
        let s = hex.get(i..i + 1)?;
        u8::from_str_radix(s, 16).ok().map(|v| v * 17)
    };
    let byte = |i: usize| -> Option<u8> {
        let s = hex.get(i..i + 2)?;
        u8::from_str_radix(s, 16).ok()
    };
    match hex.len() {
        3 => Some((nibble(0)?, nibble(1)?, nibble(2)?, 1.0)),
        4 => Some((
            nibble(0)?,
            nibble(1)?,
            nibble(2)?,
            f32::from(nibble(3)?) / 255.0,
        )),
        6 => Some((byte(0)?, byte(2)?, byte(4)?, 1.0)),
        8 => Some((byte(0)?, byte(2)?, byte(4)?, f32::from(byte(6)?) / 255.0)),
        _ => None,
    }
}

fn split_alpha(raw: &str) -> (&str, Option<f32>) {
    let Some((head, tail)) = raw.rsplit_once('/') else {
        return (raw, None);
    };
    if let Some(inner) = tail.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if let Some(pct) = inner.strip_suffix('%') {
            if let Ok(n) = pct.parse::<f32>() {
                return (head, Some((n / 100.0).clamp(0.0, 1.0)));
            }
        } else if let Ok(n) = inner.parse::<f32>() {
            return (head, Some(n.clamp(0.0, 1.0)));
        }
    } else if let Ok(pct) = tail.parse::<f32>() {
        return (head, Some((pct / 100.0).clamp(0.0, 1.0)));
    }
    (raw, None)
}

fn resolve_base_color(base: &str, theme: &Theme) -> Option<String> {
    if base == "transparent" {
        return Some("transparent".to_string());
    }
    if base == "current" {
        return Some("currentColor".to_string());
    }
    if let Some(inner) = base.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if inner.starts_with('#')
            || inner.starts_with("rgb(")
            || inner.starts_with("rgba(")
            || inner.starts_with("hsl(")
            || inner.starts_with("oklch(")
        {
            return Some(inner.replace('_', " "));
        }
        return None;
    }
    if let Some(val) = theme.get(Namespace::Color, base) {
        return Some(val.to_string());
    }
    named_tailwind_color(base).map(ToString::to_string)
}

fn format_alpha(a: f32) -> String {
    let rounded = (a * 100.0).round() / 100.0;
    let s = format!("{rounded}");
    s.strip_suffix(".0").unwrap_or(&s).to_string()
}

/// Resolve a spacing token to pixels, checking `@theme` before Tailwind defaults.
pub(crate) fn resolve_spacing_px(token: &str, theme: &Theme) -> Option<f32> {
    if let Some(inner) = token.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return parse_length_px(inner);
    }
    if let Some(val) = theme.get(Namespace::Spacing, token)
        && let Some(px) = parse_length_px(val)
    {
        return Some(px);
    }
    match token {
        "0" => Some(0.0),
        "px" => Some(1.0),
        "0.5" => Some(2.0),
        "1.5" => Some(6.0),
        "2.5" => Some(10.0),
        "3.5" => Some(14.0),
        _ => token.parse::<f32>().ok().map(|n| n * 4.0),
    }
}

/// Parse a CSS length literal (`16px`, `1.5rem`, `0`) into pixels.
pub(crate) fn parse_length_px(raw: &str) -> Option<f32> {
    let s = raw.trim();
    if s == "0" {
        return Some(0.0);
    }
    if let Some(n) = s.strip_suffix("px") {
        return n.trim().parse().ok();
    }
    if let Some(n) = s.strip_suffix("rem") {
        return n.trim().parse::<f32>().ok().map(|v| v * 16.0);
    }
    if let Some(n) = s.strip_suffix("em") {
        return n.trim().parse::<f32>().ok().map(|v| v * 16.0);
    }
    s.parse().ok()
}

/// Resolve a `rounded-*` value to pixels.
pub(crate) fn resolve_radius_px(token: &str, theme: &Theme) -> Option<f32> {
    if let Some(inner) = token.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return parse_length_px(inner);
    }
    if let Some(val) = theme.get(Namespace::Radius, token)
        && let Some(px) = parse_length_px(val)
    {
        return Some(px);
    }
    Some(match token {
        "none" => 0.0,
        "xs" => 2.0,
        "sm" => 4.0,
        "md" => 6.0,
        "lg" => 8.0,
        "xl" => 12.0,
        "2xl" => 16.0,
        "3xl" => 24.0,
        "full" => 9999.0,
        _ => return None,
    })
}

/// Resolve a `text-*` size token to pixels.
pub(crate) fn resolve_font_size_px(token: &str, theme: &Theme) -> Option<f32> {
    if let Some(inner) = token.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if inner.ends_with("px") || inner.ends_with("rem") || inner.ends_with("em") {
            return parse_length_px(inner);
        }
        return None;
    }
    if let Some(val) = theme.get(Namespace::Text, token)
        && let Some(px) = parse_length_px(val)
    {
        return Some(px);
    }
    Some(match token {
        "xs" => 12.0,
        "sm" => 14.0,
        "base" => 16.0,
        "lg" => 18.0,
        "xl" => 20.0,
        "2xl" => 24.0,
        "3xl" => 30.0,
        "4xl" => 36.0,
        "5xl" => 48.0,
        "6xl" => 60.0,
        "7xl" => 72.0,
        "8xl" => 96.0,
        "9xl" => 128.0,
        _ => return None,
    })
}

/// Resolve a `font-*` weight token to a CSS numeric weight (100..=900).
pub(crate) fn resolve_font_weight(token: &str, theme: &Theme) -> Option<u16> {
    if let Some(val) = theme.get(Namespace::FontWeight, token)
        && let Ok(w) = val.trim().parse::<u16>()
    {
        return Some(w);
    }
    if let Ok(w) = token.parse::<u16>()
        && (100..=900).contains(&w)
        && w % 100 == 0
    {
        return Some(w);
    }
    Some(match token {
        "thin" => 100,
        "extralight" => 200,
        "light" => 300,
        "normal" => 400,
        "medium" => 500,
        "semibold" => 600,
        "bold" => 700,
        "extrabold" => 800,
        "black" => 900,
        _ => return None,
    })
}

/// Resolve a `font-*` family token to a CSS font-family stack.
pub(crate) fn resolve_font_family(token: &str, theme: &Theme) -> Option<String> {
    if let Some(val) = theme.get(Namespace::Font, token) {
        return Some(val.to_string());
    }
    Some(
        match token {
            "sans" => "ui-sans-serif, system-ui, sans-serif",
            "serif" => "ui-serif, Georgia, Cambria, serif",
            "mono" => "ui-monospace, SFMono-Regular, Menlo, monospace",
            _ => return None,
        }
        .to_string(),
    )
}

/// Resolve a `leading-*` token to a CSS line-height string.
pub(crate) fn resolve_line_height(token: &str, theme: &Theme) -> Option<String> {
    if let Some(inner) = token.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return Some(inner.to_string());
    }
    if let Some(val) = theme.get(Namespace::Leading, token) {
        return Some(val.to_string());
    }
    Some(
        match token {
            "none" => "1",
            "tight" => "1.25",
            "snug" => "1.375",
            "normal" => "1.5",
            "relaxed" => "1.625",
            "loose" => "2",
            _ => {
                let px = resolve_spacing_px(token, theme)?;
                return Some(format_px(px));
            }
        }
        .to_string(),
    )
}

/// Resolve a `tracking-*` token to a CSS letter-spacing string.
pub(crate) fn resolve_letter_spacing(token: &str, theme: &Theme) -> Option<String> {
    if let Some(inner) = token.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return Some(inner.to_string());
    }
    if let Some(val) = theme.get(Namespace::Tracking, token) {
        return Some(val.to_string());
    }
    Some(
        match token {
            "tighter" => "-0.05em",
            "tight" => "-0.025em",
            "normal" => "0em",
            "wide" => "0.025em",
            "wider" => "0.05em",
            "widest" => "0.1em",
            _ => return None,
        }
        .to_string(),
    )
}

/// Resolve a `blur-*` or `backdrop-blur-*` token to pixels.
pub(crate) fn resolve_blur_px(token: &str, theme: &Theme) -> Option<f32> {
    if let Some(inner) = token.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return parse_length_px(inner);
    }
    if let Some(val) = theme.get(Namespace::Blur, token)
        && let Some(px) = parse_length_px(val)
    {
        return Some(px);
    }
    Some(match token {
        "none" => 0.0,
        "xs" => 4.0,
        "sm" => 8.0,
        "md" => 12.0,
        "lg" => 16.0,
        "xl" => 24.0,
        "2xl" => 40.0,
        "3xl" => 64.0,
        _ => return None,
    })
}

/// Resolve a `shadow-*` token to a CSS box-shadow value.
pub(crate) fn resolve_shadow(token: &str, theme: &Theme) -> Option<String> {
    if token == "none" {
        return Some("none".to_string());
    }
    if let Some(inner) = token.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return Some(inner.replace('_', " "));
    }
    if let Some(val) = theme.get(Namespace::Shadow, token) {
        return Some(val.to_string());
    }
    Some(
        match token {
            "2xs" => "0 1px 0 rgba(0, 0, 0, 0.05)",
            "xs" => "0 1px 2px 0 rgba(0, 0, 0, 0.05)",
            "sm" => "0 1px 3px 0 rgba(0, 0, 0, 0.1), 0 1px 2px -1px rgba(0, 0, 0, 0.1)",
            "md" => "0 4px 6px -1px rgba(0, 0, 0, 0.1), 0 2px 4px -2px rgba(0, 0, 0, 0.1)",
            "lg" => "0 10px 15px -3px rgba(0, 0, 0, 0.1), 0 4px 6px -4px rgba(0, 0, 0, 0.1)",
            "xl" => "0 20px 25px -5px rgba(0, 0, 0, 0.1), 0 8px 10px -6px rgba(0, 0, 0, 0.1)",
            "2xl" => "0 25px 50px -12px rgba(0, 0, 0, 0.25)",
            _ => return None,
        }
        .to_string(),
    )
}

/// Format a pixel float concisely (`16px` instead of `16.0px`, `0` for zero).
pub(crate) fn format_px(px: f32) -> String {
    if px.abs() < 0.001 {
        return "0".to_string();
    }
    format!("{}px", format_num(px))
}

/// Format a float without trailing `.0`.
pub(crate) fn format_num(n: f32) -> String {
    let rounded = (n * 100.0).round() / 100.0;
    if (rounded - rounded.round()).abs() < 0.001 {
        format!("{}", rounded.round() as i64)
    } else {
        let s = format!("{rounded}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Standard Tailwind v4 named color palette.
pub(crate) fn named_tailwind_color(name: &str) -> Option<&'static str> {
    Some(match name {
        "white" => "#FFFFFF",
        "black" => "#000000",
        "slate-50" => "#F8FAFC",
        "slate-100" => "#F1F5F9",
        "slate-200" => "#E2E8F0",
        "slate-300" => "#CBD5E1",
        "slate-400" => "#94A3B8",
        "slate-500" => "#64748B",
        "slate-600" => "#475569",
        "slate-700" => "#334155",
        "slate-800" => "#1E293B",
        "slate-900" => "#0F172A",
        "slate-950" => "#020617",
        "gray-50" => "#F9FAFB",
        "gray-100" => "#F3F4F6",
        "gray-200" => "#E5E7EB",
        "gray-300" => "#D1D5DB",
        "gray-400" => "#9CA3AF",
        "gray-500" => "#6B7280",
        "gray-600" => "#4B5563",
        "gray-700" => "#374151",
        "gray-800" => "#1F2937",
        "gray-900" => "#111827",
        "gray-950" => "#030712",
        "zinc-50" => "#FAFAFA",
        "zinc-100" => "#F4F4F5",
        "zinc-200" => "#E4E4E7",
        "zinc-300" => "#D4D4D8",
        "zinc-400" => "#A1A1AA",
        "zinc-500" => "#71717A",
        "zinc-600" => "#52525B",
        "zinc-700" => "#3F3F46",
        "zinc-800" => "#27272A",
        "zinc-900" => "#18181B",
        "zinc-950" => "#09090B",
        "neutral-50" => "#FAFAFA",
        "neutral-100" => "#F5F5F5",
        "neutral-200" => "#E5E5E5",
        "neutral-300" => "#D4D4D4",
        "neutral-400" => "#A3A3A3",
        "neutral-500" => "#737373",
        "neutral-600" => "#525252",
        "neutral-700" => "#404040",
        "neutral-800" => "#262626",
        "neutral-900" => "#171717",
        "neutral-950" => "#0A0A0A",
        "red-100" => "#FEE2E2",
        "red-400" => "#F87171",
        "red-500" => "#EF4444",
        "red-600" => "#DC2626",
        "red-700" => "#B91C1C",
        "orange-400" => "#FB923C",
        "orange-500" => "#F97316",
        "orange-600" => "#EA580C",
        "amber-400" => "#FBBF24",
        "amber-500" => "#F59E0B",
        "yellow-400" => "#FACC15",
        "yellow-500" => "#EAB308",
        "green-400" => "#4ADE80",
        "green-500" => "#22C55E",
        "green-600" => "#16A34A",
        "emerald-400" => "#34D399",
        "emerald-500" => "#10B981",
        "emerald-600" => "#059669",
        "teal-400" => "#2DD4BF",
        "teal-500" => "#14B8A6",
        "cyan-400" => "#22D3EE",
        "cyan-500" => "#06B6D4",
        "sky-400" => "#38BDF8",
        "sky-500" => "#0EA5E9",
        "blue-100" => "#DBEAFE",
        "blue-400" => "#60A5FA",
        "blue-500" => "#3B82F6",
        "blue-600" => "#2563EB",
        "blue-700" => "#1D4ED8",
        "indigo-400" => "#818CF8",
        "indigo-500" => "#6366F1",
        "indigo-600" => "#4F46E5",
        "violet-500" => "#8B5CF6",
        "violet-600" => "#7C3AED",
        "purple-400" => "#C084FC",
        "purple-500" => "#A855F7",
        "purple-600" => "#9333EA",
        "fuchsia-500" => "#D946EF",
        "pink-400" => "#F472B6",
        "pink-500" => "#EC4899",
        "rose-500" => "#F43F5E",
        _ => return None,
    })
}
