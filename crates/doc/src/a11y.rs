//! Accessibility checks: WCAG 2.1 AA contrast and 44px hit targets (0049).
//!
//! Pure Rust, three-target safe (native, browser wasm, Workers wasm), zero I/O.
//! Both the desktop inspector badge and MCP's `check_a11y` tool read from this
//! module so there is one definition of a contrast failure or a small target
//! (D-020).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::class::ClassList;
use crate::layout;
use crate::theme::{Namespace, Theme};

/// Minimum WCAG 2.1 AA contrast ratio for normal-sized text.
pub const MIN_AA_NORMAL: f32 = 4.5;

/// Minimum WCAG 2.1 AA contrast ratio for large text (>= 18px regular or >= 14px bold).
pub const MIN_AA_LARGE: f32 = 3.0;

/// Minimum recommended interactive hit target dimension in CSS pixels.
pub const MIN_HIT_TARGET_PX: f32 = 44.0;

/// Default font size (px) assumed when no explicit size class is present.
pub const DEFAULT_FONT_SIZE_PX: f32 = 16.0;

/// Straight (non-premultiplied) sRGB RGBA colour with channels in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    /// Construct an opaque sRGB colour from normalised channels.
    #[must_use]
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    /// Construct a straight sRGB colour with alpha from normalised channels.
    #[must_use]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }
}

/// A WCAG 2.1 AA contrast warning for a single node.
#[derive(Debug, Clone, PartialEq)]
pub struct ContrastWarning {
    pub node: u64,
    pub fg: String,
    pub bg: String,
    pub ratio: f32,
    pub required: f32,
    pub large_text: bool,
}

/// A hit-target size warning for an interactive-looking node.
#[derive(Debug, Clone, PartialEq)]
pub struct HitTargetWarning {
    pub node: u64,
    pub width: f32,
    pub height: f32,
    pub min_px: f32,
}

/// Combined accessibility report across contrast and hit-target checks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub contrast: Vec<ContrastWarning>,
    pub hit_targets: Vec<HitTargetWarning>,
}

impl Report {
    /// True when no contrast or hit-target warnings were recorded.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.contrast.is_empty() && self.hit_targets.is_empty()
    }
}

/// Style facts extracted from a node's resolved base classes for a11y checks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NodeStyle {
    pub fg: Option<String>,
    pub bg: Option<String>,
    pub font_size_px: Option<f32>,
    pub bold: bool,
    pub width: Option<f32>,
    pub height: Option<f32>,
}

/// Parse a CSS hex colour (`#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`) into straight sRGB RGBA.
#[must_use]
pub fn parse_hex(input: &str) -> Option<Rgba> {
    let hex = input.trim().strip_prefix('#')?;
    let bytes = hex.as_bytes();
    match bytes.len() {
        3 => Some(Rgba {
            r: hex_nibble(bytes[0])?,
            g: hex_nibble(bytes[1])?,
            b: hex_nibble(bytes[2])?,
            a: 1.0,
        }),
        4 => Some(Rgba {
            r: hex_nibble(bytes[0])?,
            g: hex_nibble(bytes[1])?,
            b: hex_nibble(bytes[2])?,
            a: hex_nibble(bytes[3])?,
        }),
        6 => Some(Rgba {
            r: hex_byte(bytes[0], bytes[1])?,
            g: hex_byte(bytes[2], bytes[3])?,
            b: hex_byte(bytes[4], bytes[5])?,
            a: 1.0,
        }),
        8 => Some(Rgba {
            r: hex_byte(bytes[0], bytes[1])?,
            g: hex_byte(bytes[2], bytes[3])?,
            b: hex_byte(bytes[4], bytes[5])?,
            a: hex_byte(bytes[6], bytes[7])?,
        }),
        _ => None,
    }
}

/// Composite `fg` over `bg` using Porter-Duff source-over alpha blending in sRGB.
#[must_use]
pub fn composite_over(fg: Rgba, bg: Rgba) -> Rgba {
    let fg_a = fg.a.clamp(0.0, 1.0);
    let bg_a = bg.a.clamp(0.0, 1.0);
    let out_a = fg_a + bg_a * (1.0 - fg_a);
    if out_a <= 0.0 {
        return Rgba::new(0.0, 0.0, 0.0, 0.0);
    }
    Rgba {
        r: (fg.r.clamp(0.0, 1.0) * fg_a + bg.r.clamp(0.0, 1.0) * bg_a * (1.0 - fg_a)) / out_a,
        g: (fg.g.clamp(0.0, 1.0) * fg_a + bg.g.clamp(0.0, 1.0) * bg_a * (1.0 - fg_a)) / out_a,
        b: (fg.b.clamp(0.0, 1.0) * fg_a + bg.b.clamp(0.0, 1.0) * bg_a * (1.0 - fg_a)) / out_a,
        a: out_a,
    }
}

/// Compute WCAG 2.1 relative luminance for an sRGB colour (`0.0` black to `1.0` white).
#[must_use]
pub fn relative_luminance(color: Rgba) -> f32 {
    0.2126 * linearise_srgb(color.r)
        + 0.7152 * linearise_srgb(color.g)
        + 0.0722 * linearise_srgb(color.b)
}

/// Compute the WCAG 2.1 contrast ratio between `fg` and `bg` (`1.0` to `21.0`).
///
/// Semi-transparent foreground colours are composited over `bg` first so the
/// reported ratio reflects what is actually painted.
#[must_use]
pub fn contrast_ratio(fg: Rgba, bg: Rgba) -> f32 {
    let effective_fg = if fg.a < 1.0 {
        composite_over(fg, bg)
    } else {
        fg
    };
    let l1 = relative_luminance(effective_fg);
    let l2 = relative_luminance(bg);
    let (lighter, darker) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (lighter + 0.05) / (darker + 0.05)
}

/// Whether `ratio` passes WCAG 2.1 AA for the given text size category.
///
/// Normal text requires at least `4.5:1`; large text requires at least `3.0:1`.
#[must_use]
pub fn passes_aa(ratio: f32, large_text: bool) -> bool {
    let required = if large_text {
        MIN_AA_LARGE
    } else {
        MIN_AA_NORMAL
    };
    ratio >= required
}

/// Whether text qualifies as WCAG 2.1 large text (`>= 18px` regular or `>= 14px` bold).
#[must_use]
pub fn is_large_text(font_size_px: f32, bold: bool) -> bool {
    font_size_px >= 18.0 || (bold && font_size_px >= 14.0)
}

/// Whether a node should be checked for minimum interactive hit-target size.
#[must_use]
pub fn is_interactive(tag: Option<&str>, has_interactions: bool) -> bool {
    has_interactions || matches!(tag, Some("button" | "a" | "input"))
}

/// Check a hex foreground/background pair against WCAG 2.1 AA.
///
/// Returns `None` if either colour cannot be parsed as hex or if the pair passes AA.
#[must_use]
pub fn check_contrast(
    node: u64,
    fg: &str,
    bg: &str,
    font_size_px: f32,
    bold: bool,
) -> Option<ContrastWarning> {
    let fg_rgba = parse_hex(fg)?;
    let bg_rgba = parse_hex(bg)?;
    let ratio = contrast_ratio(fg_rgba, bg_rgba);
    let large_text = is_large_text(font_size_px, bold);
    let required = if large_text {
        MIN_AA_LARGE
    } else {
        MIN_AA_NORMAL
    };
    if passes_aa(ratio, large_text) {
        None
    } else {
        Some(ContrastWarning {
            node,
            fg: fg.trim().to_string(),
            bg: bg.trim().to_string(),
            ratio,
            required,
            large_text,
        })
    }
}

/// Check an interactive node's resolved dimensions against `min_px`.
///
/// Non-interactive nodes always return `None`.
#[must_use]
pub fn check_hit_target(
    node: u64,
    tag: Option<&str>,
    has_interactions: bool,
    width: f32,
    height: f32,
    min_px: f32,
) -> Option<HitTargetWarning> {
    if !is_interactive(tag, has_interactions) {
        return None;
    }
    if width < min_px || height < min_px {
        Some(HitTargetWarning {
            node,
            width,
            height,
            min_px,
        })
    } else {
        None
    }
}

/// Extract base-state colour, typography, and fixed size hints from a class list.
///
/// Variant-prefixed classes (such as `hover:bg-accent` or `dark:text-white`) are
/// skipped so checks reflect the default rendered state.
#[must_use]
pub fn read_style(classes: &ClassList, theme: &Theme) -> NodeStyle {
    let mut style = NodeStyle::default();
    for class in classes.accepted() {
        if !class.variants.is_empty() {
            continue;
        }
        let u = class.utility.as_str();
        if let Some(value) = u.strip_prefix("bg-") {
            if let Some(hex) = resolve_hex(value, theme) {
                style.bg = Some(hex);
            }
        } else if let Some(value) = u.strip_prefix("text-") {
            if let Some(hex) = resolve_hex(value, theme) {
                style.fg = Some(hex);
            } else if let Some(px) = resolve_text_size(value, theme) {
                style.font_size_px = Some(px);
            }
        } else if let Some(value) = u.strip_prefix("font-") {
            if let Some(bold) = resolve_is_bold(value, theme) {
                style.bold = bold;
            }
        } else if let Some(value) = u.strip_prefix("w-") {
            if let Some(px) = layout::length(value, theme) {
                style.width = Some(px);
            }
        } else if let Some(value) = u.strip_prefix("h-") {
            if let Some(px) = layout::length(value, theme) {
                style.height = Some(px);
            }
        } else if let Some(value) = u.strip_prefix("size-")
            && let Some(px) = layout::length(value, theme)
        {
            style.width = Some(px);
            style.height = Some(px);
        }
    }
    style
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn hex_nibble(byte: u8) -> Option<f32> {
    hex_value(byte).map(|v| f32::from(v * 17) / 255.0)
}

fn hex_byte(hi: u8, lo: u8) -> Option<f32> {
    let hi = hex_value(hi)?;
    let lo = hex_value(lo)?;
    Some(f32::from(hi * 16 + lo) / 255.0)
}

fn linearise_srgb(channel: f32) -> f32 {
    let c = channel.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn resolve_hex(value: &str, theme: &Theme) -> Option<String> {
    let candidate = if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        inner
    } else {
        theme.get(Namespace::Color, value)?
    };
    parse_hex(candidate)?;
    Some(candidate.trim().to_string())
}

fn resolve_text_size(value: &str, theme: &Theme) -> Option<f32> {
    if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        return layout::px(inner);
    }
    if let Some(raw) = theme.get(Namespace::Text, value) {
        return layout::px(raw);
    }
    match value {
        "xs" => Some(12.0),
        "sm" => Some(14.0),
        "base" => Some(16.0),
        "lg" => Some(18.0),
        "xl" => Some(20.0),
        "2xl" => Some(24.0),
        "3xl" => Some(30.0),
        "4xl" => Some(36.0),
        _ => None,
    }
}

fn resolve_is_bold(value: &str, theme: &Theme) -> Option<bool> {
    if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        let weight: u16 = inner.parse().ok()?;
        return Some(weight >= 700);
    }
    if let Some(raw) = theme.get(Namespace::FontWeight, value) {
        let weight: u16 = raw.trim().parse().ok()?;
        return Some(weight >= 700);
    }
    match value {
        "thin" | "extralight" | "light" | "normal" | "medium" | "semibold" => Some(false),
        "bold" | "extrabold" | "black" => Some(true),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::class;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn black_on_white_is_21_to_1() {
        let black = parse_hex("#000000").expect("black parses");
        let white = parse_hex("#FFFFFF").expect("white parses");
        let ratio = contrast_ratio(black, white);
        assert!((ratio - 21.0).abs() < 0.01, "expected 21.0, got {ratio}");
        assert!((contrast_ratio(white, black) - 21.0).abs() < 0.01);
        assert!(passes_aa(ratio, false));
        assert!(passes_aa(ratio, true));
    }

    #[test]
    fn gray_777_on_white_fails_normal_aa_and_passes_large_aa() {
        let fg = parse_hex("#777777").expect("gray parses");
        let bg = parse_hex("#FFFFFF").expect("white parses");
        let ratio = contrast_ratio(fg, bg);
        assert!(ratio > 4.4 && ratio < 4.5, "unexpected ratio {ratio}");
        assert!(!passes_aa(ratio, false));
        assert!(passes_aa(ratio, true));

        let normal = check_contrast(1, "#777777", "#FFFFFF", 16.0, false);
        assert!(normal.is_some());
        let warning = normal.expect("warning present");
        assert_eq!(warning.node, 1);
        assert!(!warning.large_text);
        assert!((warning.required - MIN_AA_NORMAL).abs() < f32::EPSILON);

        assert!(check_contrast(1, "#777777", "#FFFFFF", 18.0, false).is_none());
        assert!(check_contrast(1, "#777777", "#FFFFFF", 14.0, true).is_none());
        assert!(check_contrast(1, "#777777", "#FFFFFF", 14.0, false).is_some());
    }

    #[test]
    fn parses_short_full_and_alpha_hex_forms() {
        let short = parse_hex("#0f8").expect("short hex");
        assert!((short.r - 0.0).abs() < f32::EPSILON);
        assert!((short.g - 1.0).abs() < f32::EPSILON);
        assert!((short.b - (136.0 / 255.0)).abs() < 0.001);
        assert!((short.a - 1.0).abs() < f32::EPSILON);

        let full = parse_hex("  #00ff88  ").expect("trimmed full hex");
        assert_eq!(short, full);

        let alpha = parse_hex("#00000080").expect("8-digit hex");
        assert!((alpha.a - (128.0 / 255.0)).abs() < 0.001);

        let short_alpha = parse_hex("#0008").expect("4-digit hex");
        assert!((short_alpha.a - (136.0 / 255.0)).abs() < 0.001);

        assert!(parse_hex("rgb(0,0,0)").is_none());
        assert!(parse_hex("#12").is_none());
        assert!(parse_hex("#12345").is_none());
        assert!(parse_hex("#GGGGGG").is_none());
    }

    #[test]
    fn alpha_compositing_lowers_effective_contrast() {
        let bg = parse_hex("#FFFFFF").expect("white");
        let opaque_black = parse_hex("#000000").expect("black");
        let translucent_black = parse_hex("#00000040").expect("25% black");

        let opaque_ratio = contrast_ratio(opaque_black, bg);
        let alpha_ratio = contrast_ratio(translucent_black, bg);
        assert!((opaque_ratio - 21.0).abs() < 0.01);
        assert!(
            alpha_ratio < 2.0,
            "25% black over white should be light gray, got {alpha_ratio}"
        );
        assert!(check_contrast(2, "#00000040", "#FFFFFF", 16.0, false).is_some());
    }

    #[test]
    fn hit_target_boundary_and_interactive_filter() {
        assert!(check_hit_target(10, Some("button"), false, 44.0, 44.0, 44.0).is_none());
        assert!(check_hit_target(10, Some("button"), false, 43.9, 44.0, 44.0).is_some());
        assert!(check_hit_target(11, Some("a"), false, 80.0, 24.0, 44.0).is_some());
        assert!(check_hit_target(12, Some("input"), false, 120.0, 32.0, 44.0).is_some());
        assert!(check_hit_target(13, Some("div"), true, 24.0, 24.0, 44.0).is_some());

        // Non-interactive nodes are ignored even when tiny.
        assert!(check_hit_target(14, Some("div"), false, 8.0, 8.0, 44.0).is_none());
        assert!(check_hit_target(15, Some("span"), false, 12.0, 12.0, 44.0).is_none());
        assert!(check_hit_target(16, None, false, 1.0, 1.0, 44.0).is_none());
    }

    #[test]
    fn report_is_clean_reflects_both_warning_lists() {
        let mut report = Report::default();
        assert!(report.is_clean());

        report.hit_targets.push(HitTargetWarning {
            node: 3,
            width: 24.0,
            height: 24.0,
            min_px: MIN_HIT_TARGET_PX,
        });
        assert!(!report.is_clean());
    }

    #[test]
    fn read_style_resolves_theme_tokens_and_ignores_variants() {
        let theme = Theme::parse(
            "@theme { --color-ink: #111111; --color-surface: #FFFFFF; --spacing-10: 40px; --text-lg: 18px; --font-weight-bold: 700; }",
        );
        let (list, _) = class::parse(
            "bg-surface text-ink text-lg font-bold size-10 hover:bg-[#000000]",
            &theme,
        );
        let style = read_style(&list, &theme);
        assert_eq!(style.bg.as_deref(), Some("#FFFFFF"));
        assert_eq!(style.fg.as_deref(), Some("#111111"));
        assert_eq!(style.font_size_px, Some(18.0));
        assert!(style.bold);
        assert_eq!(style.width, Some(40.0));
        assert_eq!(style.height, Some(40.0));
    }
}
