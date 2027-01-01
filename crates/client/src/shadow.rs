//! A node's shadows, resolved through the theme and the mode in force.
//!
//! The same shape as [`crate::paint`] and [`crate::radius`]: both shells draw
//! the same document, so the one answer to "what shadow does this cast" lives
//! here rather than in either of them.
//!
//! Two families, two readers. `shadow-*` is the outer box shadow and resolves
//! through `--shadow-*`; `inset-shadow-*` is the inner one, through
//! `--inset-shadow-*`. A token's value is a CSS shadow list, and **at most two
//! layers of it are kept**: Tailwind v4's own tokens carry at most two, and a
//! cap that is documented beats a list that silently grows the draw call.

use alloc::string::String;
use alloc::vec::Vec;

use doc::class::ClassList;
use doc::resolve::Active;
use doc::theme::{Namespace, Theme};

use crdt::NodeId;

use crate::editor::Editor;
use crate::paint::Rgba;

/// One shadow layer, as CSS declares it. Lengths in canvas units (px).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    /// `[dx, dy]`, the first two lengths.
    pub offset: [f32; 2],
    /// The blur radius, never negative.
    pub blur: f32,
    /// The spread, which may be negative.
    pub spread: f32,
    /// Straight (non-premultiplied) sRGB RGBA.
    pub colour: Rgba,
}

/// How many layers of a token's list are kept. Tailwind v4's largest tokens
/// (`--shadow-sm` through `--shadow-xl`) carry exactly two.
pub const MAX_LAYERS: usize = 2;

/// A node's outer shadows in the mode in force, resolving an instance
/// against a library. Empty means no shadow.
#[must_use]
pub fn shadows_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Vec<Shadow> {
    shadows(
        &crate::layout::classes_with(editor, node, active, library, theme),
        theme,
    )
}

/// A node's inner (`inset-shadow-*`) shadows, resolved the same way.
#[must_use]
pub fn inset_shadows_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Vec<Shadow> {
    inset_shadows(
        &crate::layout::classes_with(editor, node, active, library, theme),
        theme,
    )
}

/// The `shadow-*` layers in an already-resolved class list.
#[must_use]
pub fn shadows(classes: &ClassList, theme: &Theme) -> Vec<Shadow> {
    family(classes, theme, "shadow-", Namespace::Shadow)
}

/// The `inset-shadow-*` layers in an already-resolved class list.
#[must_use]
pub fn inset_shadows(classes: &ClassList, theme: &Theme) -> Vec<Shadow> {
    family(classes, theme, "inset-shadow-", Namespace::InsetShadow)
}

/// One family's resolution: last wins, `-none` clears, a token resolves
/// through its namespace and an arbitrary value parses with underscores as
/// the spaces Tailwind's own arbitrary syntax replaces.
///
/// The outer reader never sees the inner family: `inset-shadow-sm` starts
/// with `inset-`, not `shadow-`, so the prefixes cannot collide.
fn family(classes: &ClassList, theme: &Theme, prefix: &str, ns: Namespace) -> Vec<Shadow> {
    let mut chosen: Vec<Shadow> = Vec::new();
    for class in classes.accepted() {
        let Some(value) = class.utility.strip_prefix(prefix) else {
            continue;
        };
        if value == "none" {
            chosen.clear();
            continue;
        }
        let parsed = if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']'))
        {
            let spaced: String = inner
                .chars()
                .map(|c| if c == '_' { ' ' } else { c })
                .collect();
            parse_list(&spaced)
        } else {
            theme.get(ns, value).map(parse_list).unwrap_or_default()
        };
        // An unparseable value keeps whatever stood, rather than clearing:
        // **better unchanged than wrong**, the same stance `paint::rgba`
        // takes with a colour it cannot read.
        if !parsed.is_empty() {
            chosen = parsed;
        }
    }
    chosen
}

/// The arbitrary utility a shadow list serialises to: the write half of
/// the Effects controls. Underscores where CSS has spaces, which is
/// Tailwind's own arbitrary-value spelling, and the exact string
/// [`parse_list`] reads back, so edit, serialise, resolve is a fixed point.
#[must_use]
pub fn utility(layers: &[Shadow], inset: bool) -> String {
    use core::fmt::Write as _;
    let stem = if inset { "inset-shadow" } else { "shadow" };
    let mut inner = String::new();
    for (at, layer) in layers.iter().take(MAX_LAYERS).enumerate() {
        if at > 0 {
            inner.push(',');
        }
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let a = (layer.colour[3].clamp(0.0, 1.0) * 100.0).round() / 100.0;
        let _ = write!(
            inner,
            "{}px_{}px_{}px_{}px_rgb({}_{}_{}_/_{})",
            trim(layer.offset[0]),
            trim(layer.offset[1]),
            trim(layer.blur),
            trim(layer.spread),
            byte(layer.colour[0]),
            byte(layer.colour[1]),
            byte(layer.colour[2]),
            a,
        );
    }
    alloc::format!("{stem}-[{inner}]")
}

/// A length with no trailing `.0`, so the class stays readable.
fn trim(v: f32) -> String {
    if (v - v.round()).abs() < f32::EPSILON {
        alloc::format!("{}", v.round() as i64)
    } else {
        alloc::format!("{v}")
    }
}

/// A CSS shadow list: comma-separated layers, [`MAX_LAYERS`] kept, the rest
/// dropped. Commas inside `rgb(...)` do not split.
#[must_use]
pub fn parse_list(css: &str) -> Vec<Shadow> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let bytes = css.as_bytes();
    for (at, byte) in bytes.iter().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                if let Some(layer) = parse_one(&css[start..at]) {
                    out.push(layer);
                }
                start = at + 1;
            }
            _ => {}
        }
    }
    if let Some(layer) = parse_one(&css[start..]) {
        out.push(layer);
    }
    out.truncate(MAX_LAYERS);
    out
}

/// One layer: two to four lengths and a colour, in either order, with an
/// optional `inset` keyword (the inset tokens carry it; the reader's family
/// already said which side of the box the shadow is on, so it is skipped).
///
/// `None` when the shape is not that: a layer we cannot read must not paint
/// as a layer we invented.
fn parse_one(css: &str) -> Option<Shadow> {
    let css = css.trim();
    if css.is_empty() || css == "none" {
        return None;
    }
    // Cut the colour out first: it is the one part that contains spaces
    // (`rgb(0 0 0 / 0.1)`), so splitting on whitespace has to wait.
    let mut rest = String::new();
    let mut colour: Option<Rgba> = None;
    let mut remaining = css;
    while let Some(at) = remaining.find("rgb") {
        let close = remaining[at..].find(')')?;
        if colour.is_some() {
            return None; // two colours is not a shadow
        }
        colour = rgb(&remaining[at..=at + close]);
        colour?;
        rest.push_str(&remaining[..at]);
        remaining = &remaining[at + close + 1..];
    }
    rest.push_str(remaining);

    let mut lengths = [0.0f32; 4];
    let mut count = 0usize;
    for word in rest.split_whitespace() {
        if word == "inset" {
            continue;
        }
        if let Some(hex) = word.strip_prefix('#') {
            if colour.is_some() {
                return None;
            }
            colour = crate::paint::rgba(&alloc::format!("#{hex}"));
            colour?;
            continue;
        }
        if count == 4 {
            return None; // five lengths is not a shadow
        }
        lengths[count] = doc::layout::px(word)?;
        count += 1;
    }
    if count < 2 {
        return None;
    }
    Some(Shadow {
        offset: [lengths[0], lengths[1]],
        // CSS forbids a negative blur; clamping beats painting one.
        blur: lengths[2].max(0.0),
        spread: lengths[3],
        // No colour means CSS's `currentColor`, which needs the node in
        // hand; the theme's own tokens always name one, so the readers
        // treat a colourless layer as unreadable rather than guessing ink.
        colour: colour?,
    })
}

/// `rgb(...)` / `rgba(...)`, in the modern slash form (`rgb(0 0 0 / 0.1)`)
/// and the legacy comma form (`rgba(0, 0, 0, 0.1)`). Channels are 0..=255,
/// alpha a fraction or a percentage.
fn rgb(css: &str) -> Option<Rgba> {
    let inner = css
        .strip_prefix("rgba")
        .or_else(|| css.strip_prefix("rgb"))?
        .trim()
        .strip_prefix('(')?
        .strip_suffix(')')?;
    let spaced: String = inner
        .chars()
        .map(|c| if c == ',' || c == '/' { ' ' } else { c })
        .collect();
    let mut parts = spaced.split_whitespace();
    let mut channel = |max: f32| -> Option<f32> {
        let word = parts.next()?;
        let (number, scale) = match word.strip_suffix('%') {
            Some(percent) => (percent, 100.0),
            None => (word, max),
        };
        let value = number.parse::<f32>().ok()? / scale;
        Some(value.clamp(0.0, 1.0))
    };
    let out = [
        channel(255.0)?,
        channel(255.0)?,
        channel(255.0)?,
        channel(1.0).unwrap_or(1.0),
    ];
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme() -> Theme {
        Theme::parse(
            "@theme {
                --shadow-md: 0 4px 6px -1px rgb(0 0 0 / 0.1), 0 2px 4px -2px rgb(0 0 0 / 0.1);
                --shadow-2xl: 0 25px 50px -12px rgb(0 0 0 / 0.25);
                --shadow-2xs: 0 1px rgb(0 0 0 / 0.05);
                --inset-shadow-sm: inset 0 2px 4px rgb(0 0 0 / 0.05);
            }",
        )
    }

    fn classes(input: &str) -> ClassList {
        let (list, _) = doc::class::parse(input, &theme());
        list
    }

    #[test]
    fn a_tailwind_token_parses_both_layers() {
        let list = shadows(&classes("shadow-md"), &theme());
        assert_eq!(
            list,
            [
                Shadow {
                    offset: [0.0, 4.0],
                    blur: 6.0,
                    spread: -1.0,
                    colour: [0.0, 0.0, 0.0, 0.1],
                },
                Shadow {
                    offset: [0.0, 2.0],
                    blur: 4.0,
                    spread: -2.0,
                    colour: [0.0, 0.0, 0.0, 0.1],
                },
            ],
        );
    }

    /// The two-length form: `0 1px <colour>` is offset only, blur zero.
    #[test]
    fn two_lengths_mean_no_blur() {
        let list = shadows(&classes("shadow-2xs"), &theme());
        assert_eq!(
            list,
            [Shadow {
                offset: [0.0, 1.0],
                blur: 0.0,
                spread: 0.0,
                colour: [0.0, 0.0, 0.0, 0.05],
            }],
        );
    }

    #[test]
    fn the_inset_family_reads_its_own_namespace_and_keyword() {
        let t = theme();
        let list = inset_shadows(&classes("inset-shadow-sm"), &t);
        assert_eq!(
            list,
            [Shadow {
                offset: [0.0, 2.0],
                blur: 4.0,
                spread: 0.0,
                colour: [0.0, 0.0, 0.0, 0.05],
            }],
        );
        // And the outer reader does not see it: `inset-` is not `shadow-`.
        assert!(shadows(&classes("inset-shadow-sm"), &t).is_empty());
    }

    #[test]
    fn none_clears_and_last_wins() {
        let t = theme();
        assert!(shadows(&classes("shadow-md shadow-none"), &t).is_empty());
        let last = shadows(&classes("shadow-md shadow-2xl"), &t);
        assert_eq!(last.len(), 1);
        assert_eq!(last[0].offset, [0.0, 25.0]);
    }

    /// A variant-prefixed shadow waits for its variant, like every utility:
    /// the reader sees the resolved list, and a `dark:shadow-md` in light
    /// mode is not in it.
    #[test]
    fn a_variant_prefixed_shadow_waits_for_its_variant() {
        let t = theme();
        let (list, _) = doc::class::parse("dark:shadow-md", &t);
        let light = doc::resolve::resolved_list(&list, &doc::resolve::Active::light());
        assert!(shadows(&light, &t).is_empty());
        let dark = doc::resolve::resolved_list(&list, &doc::resolve::Active::dark());
        assert_eq!(shadows(&dark, &t).len(), 2);
    }

    #[test]
    fn the_layer_cap_is_two_and_the_rest_drop() {
        let list = parse_list("0 1px 2px #000, 0 2px 4px #111, 0 3px 6px #222");
        assert_eq!(list.len(), MAX_LAYERS);
        assert_eq!(list[1].offset, [0.0, 2.0]);
    }

    #[test]
    fn every_colour_spelling_reads_the_same_black() {
        for css in [
            "0 4px 6px rgb(0 0 0 / 0.5)",
            "0 4px 6px rgba(0, 0, 0, 0.5)",
            "0 4px 6px rgb(0 0 0 / 50%)",
            "rgba(0,0,0,0.5) 0 4px 6px",
        ] {
            let list = parse_list(css);
            assert_eq!(list.len(), 1, "{css}");
            assert_eq!(list[0].colour, [0.0, 0.0, 0.0, 0.5], "{css}");
            assert_eq!(list[0].blur, 6.0, "{css}");
        }
        let hex = parse_list("0 4px 6px 2px #2563EB");
        assert_eq!(hex[0].spread, 2.0);
        assert!((hex[0].colour[2] - 235.0 / 255.0).abs() < 1e-6);
    }

    /// The shapes that are not a shadow: parsed as nothing, never guessed at.
    #[test]
    fn malformed_layers_parse_as_nothing() {
        for css in [
            "",
            "none",
            "4px rgb(0 0 0 / 0.1)",         // one length
            "0 1px 2px 3px 4px rgb(0 0 0)", // five lengths
            "0 1px 2px",                    // no colour (currentColor)
            "0 1px rgb(0 0 0) rgb(1 1 1)",  // two colours
            "0 1px notalength rgb(0 0 0)",  // not a length
        ] {
            assert!(parse_list(css).is_empty(), "{css}");
        }
    }
}

#[cfg(test)]
mod serialise_tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    /// Edit, serialise, resolve is a fixed point: what the controls write,
    /// the reader hands back unchanged.
    #[test]
    fn utility_round_trips_through_parse_list() {
        let layers = vec![
            Shadow {
                offset: [8.0, 12.0],
                blur: 32.0,
                spread: -4.0,
                colour: [0.0, 0.0, 0.0, 0.55],
            },
            Shadow {
                offset: [0.0, 2.0],
                blur: 4.0,
                spread: 0.0,
                colour: [0.1, 0.2, 0.3, 1.0],
            },
        ];
        let class = utility(&layers, false);
        assert!(class.starts_with("shadow-["), "{class}");
        let inner: String = class["shadow-[".len()..class.len() - 1]
            .chars()
            .map(|c| if c == '_' { ' ' } else { c })
            .collect();
        let back = parse_list(&inner);
        assert_eq!(back.len(), 2, "{back:?}");
        assert_eq!(back[0].offset, [8.0, 12.0]);
        assert_eq!(back[0].blur, 32.0);
        assert_eq!(back[0].spread, -4.0);
        assert!((back[0].colour[3] - 0.55).abs() < 0.01, "{back:?}");
        assert!(utility(&layers, true).starts_with("inset-shadow-["));
    }
}
