//! A node's colour, resolved through the theme and the mode in force.
//!
//! `0036-variables-and-modes.md`. This is the step that makes a variable
//! *visible*: `bg-page` is a token name, the theme turns it into a value, and
//! the mode decides which class won on the way in.
//!
//! It lives here rather than in `apps/desktop` because both shells paint the
//! same document, and a second copy would be a second answer to "what colour is
//! this" — which is the whole class of bug `0036` exists to prevent.
//!
//! **Not the full Fill section.** Parity §5 has gradients, images, multiple
//! fills and blend modes, and none of them are here. What is here is the one
//! utility family a document needs before any of that is worth having.

use doc::class::ClassList;
use doc::resolve::Active;
use doc::theme::{Namespace, Theme};

use crdt::NodeId;

use crate::editor::Editor;
use crate::layout::classes_of;

/// Straight (non-premultiplied) RGBA, 0..=1, in **sRGB** — the space
/// `canvas::Node::fill` takes (D-065).
pub type Rgba = [f32; 4];

/// Fully transparent: what a node with no fill paints.
pub const NONE: Rgba = [0.0, 0.0, 0.0, 0.0];

/// A node's background colour in the mode in force.
#[must_use]
pub fn fill(editor: &Editor, node: NodeId, active: Active, theme: &Theme) -> Rgba {
    from_classes(&classes_of(editor, node, active, theme), theme)
}

/// The same, resolving an instance against a library.
#[must_use]
pub fn fill_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Rgba {
    from_classes(
        &crate::layout::classes_with(editor, node, active, library, theme),
        theme,
    )
}

/// Resolve a colour token (`brand`, `surface`) or arbitrary hex (`[#2563EB]`).
fn resolve_colour(token: &str, theme: &Theme) -> Option<Rgba> {
    if let Some(hex) = token.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        return rgba(hex);
    }
    theme.get(Namespace::Color, token).and_then(rgba)
}

/// The `bg-*` colour in an already-resolved class list.
#[must_use]
pub fn from_classes(classes: &ClassList, theme: &Theme) -> Rgba {
    classes
        .accepted()
        .iter()
        // Last wins. The list is canonically ordered and `conflict::merge` has
        // already removed anything overridden, so there is normally one — but
        // an inert class cannot be ruled out of the file and taking the last
        // keeps this agreeing with CSS if one ever survives.
        .filter_map(|class| class.utility.strip_prefix("bg-"))
        .filter_map(|token| resolve_colour(token, theme))
        .next_back()
        .unwrap_or(NONE)
}

/// `#RRGGBB` or `#RGB` to straight RGBA.
///
/// Deliberately only hex. `0004-tailwind-subset.md` allows a colour token or an
/// arbitrary colour, and a document whose tokens are `oklch()` is a document we
/// cannot paint yet — **better transparent than wrong**, because a guessed
/// colour on the canvas is a design decision we made for the user.
#[must_use]
pub fn rgba(hex: &str) -> Option<Rgba> {
    let hex = hex.trim().strip_prefix('#')?;
    let expand = |c: u8| f32::from(c) / 255.0;
    match hex.len() {
        3 => {
            let mut out = [0.0; 4];
            for (index, byte) in hex.as_bytes().iter().enumerate() {
                let value = u8::from_str_radix(core::str::from_utf8(&[*byte]).ok()?, 16).ok()?;
                // `#abc` is `#aabbcc`, so each nibble doubles.
                out[index] = expand(value * 17);
            }
            out[3] = 1.0;
            Some(out)
        }
        6 => {
            let channel = |at: usize| {
                u8::from_str_radix(hex.get(at..at + 2)?, 16)
                    .ok()
                    .map(expand)
            };
            Some([channel(0)?, channel(2)?, channel(4)?, 1.0])
        }
        _ => None,
    }
}

/// A node's text colour, from its `text-*` class.
///
/// **A different prefix from the fill**, and worth its own function: reading
/// `bg-` for text paints every word in the colour of the box behind it, which
/// is invisible by construction.
#[must_use]
pub fn text_colour(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Rgba {
    let classes = crate::layout::classes_with(editor, node, active, library, theme);
    classes
        .accepted()
        .iter()
        .filter_map(|class| class.utility.strip_prefix("text-"))
        .filter_map(|token| resolve_colour(token, theme))
        .next_back()
        // **Ink, not nothing.** A text node whose class names no colour still
        // has to be readable: falling back to transparent would make the
        // commonest case invisible.
        .or_else(|| theme.get(Namespace::Color, "ink").and_then(rgba))
        .unwrap_or([0.1, 0.1, 0.11, 1.0])
}

/// A node's stroke: `(colour, width)` from its border classes, or nothing.
///
/// **What the subset carries today**: the bare `border` (one pixel) and a
/// `border-{token}` colour. Width steps (`border-2`) are not in the stem
/// table yet, so this reads what can actually be written. A border with no
/// colour takes the resolved text colour, which is CSS's own `currentColor`
/// default rather than an invention of ours.
#[must_use]
pub fn stroke_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Option<(Rgba, [f32; 4])> {
    let classes = crate::layout::classes_with(editor, node, active, library, theme);
    let mut present = false;
    let mut colour: Option<Rgba> = None;
    // CSS order: top, right, bottom, left. `border` alone is the 1px
    // shorthand; a side class refines exactly its side, last wins.
    let mut widths: Option<[f32; 4]> = None;
    for class in classes.accepted() {
        if class.utility == "border" {
            present = true;
            widths.get_or_insert([1.0; 4]);
        } else if let Some(value) = class.utility.strip_prefix("border-t-") {
            // Bare integers are pixels, Tailwind's own border scale; never
            // the spacing tokens, which would turn border-t-2 into 4px.
            if let Some(px) = side_width(value) {
                present = true;
                widths.get_or_insert([0.0; 4])[0] = px;
            }
        } else if let Some(value) = class.utility.strip_prefix("border-r-") {
            // Bare integers are pixels, Tailwind's own border scale; never
            // the spacing tokens, which would turn border-t-2 into 4px.
            if let Some(px) = side_width(value) {
                present = true;
                widths.get_or_insert([0.0; 4])[1] = px;
            }
        } else if let Some(value) = class.utility.strip_prefix("border-b-") {
            // Bare integers are pixels, Tailwind's own border scale; never
            // the spacing tokens, which would turn border-t-2 into 4px.
            if let Some(px) = side_width(value) {
                present = true;
                widths.get_or_insert([0.0; 4])[2] = px;
            }
        } else if let Some(value) = class.utility.strip_prefix("border-l-") {
            // Bare integers are pixels, Tailwind's own border scale; never
            // the spacing tokens, which would turn border-t-2 into 4px.
            if let Some(px) = side_width(value) {
                present = true;
                widths.get_or_insert([0.0; 4])[3] = px;
            }
        } else if let Some(token) = class.utility.strip_prefix("border-") {
            // One stem, two families (BorderStem): a colour token, or a
            // uniform width as Tailwind's bare-integer pixels or an
            // arbitrary length. The style variants (border-dashed) are in
            // the subset but not in this renderer yet.
            if let Some(found) = theme.get(Namespace::Color, token).and_then(rgba) {
                present = true;
                colour = Some(found);
                widths.get_or_insert([1.0; 4]);
            } else if let Ok(px) = token.parse::<u32>() {
                present = true;
                widths = Some([px as f32; 4]);
            } else if let Some(inner) = token.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
                if inner.starts_with('#') || inner.starts_with("rgb") {
                    if let Some(found) = rgba(inner) {
                        present = true;
                        colour = Some(found);
                        widths.get_or_insert([1.0; 4]);
                    }
                } else if let Some(px) = doc::layout::px(inner) {
                    present = true;
                    widths = Some([px; 4]);
                }
            }
        }
    }
    if !present {
        return None;
    }
    let colour = colour.unwrap_or_else(|| text_colour(editor, node, active, library, theme));
    Some((colour, widths.unwrap_or([1.0; 4])))
}

/// How a border's line is drawn: the subset's three `border-*` style
/// keywords. Its own type rather than `canvas`'s because this crate does
/// not depend on `canvas`; the desktop's flatten maps one onto the other.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StrokeStyle {
    /// The default, and what `border-solid` writes back.
    #[default]
    Solid,
    /// `border-dashed`.
    Dashed,
    /// `border-dotted`.
    Dotted,
}

/// A node's border style, from the `border-solid` / `border-dashed` /
/// `border-dotted` keywords. Last wins, like the fill; no keyword is solid,
/// which is CSS's own initial value for a border that has a width.
#[must_use]
pub fn stroke_style(classes: &ClassList) -> StrokeStyle {
    classes
        .accepted()
        .iter()
        .filter_map(|class| match class.utility.as_str() {
            "border-solid" => Some(StrokeStyle::Solid),
            "border-dashed" => Some(StrokeStyle::Dashed),
            "border-dotted" => Some(StrokeStyle::Dotted),
            _ => None,
        })
        .next_back()
        .unwrap_or_default()
}

/// [`stroke_style`], from a node in the mode in force.
#[must_use]
pub fn stroke_style_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> StrokeStyle {
    stroke_style(&crate::layout::classes_with(
        editor, node, active, library, theme,
    ))
}

/// A border side's width value: a bare integer in pixels, or an arbitrary
/// length.
fn side_width(value: &str) -> Option<f32> {
    if let Ok(px) = value.parse::<u32>() {
        return Some(px as f32);
    }
    value
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .and_then(doc::layout::px)
}

/// Whether a node cuts its content to its own box.
///
/// `overflow-hidden`, and `overflow-clip` with it: the difference between the
/// two is scrolling, which a canvas node does not do, so they paint the same.
/// The axis forms (`overflow-x-*`) are in the subset but not here: a one-axis
/// clip is not a rectangle, and drawing it as one would clip the axis the
/// class left alone.
#[must_use]
pub fn clips_content(classes: &ClassList) -> bool {
    classes
        .accepted()
        .iter()
        .any(|class| matches!(class.utility.as_str(), "overflow-hidden" | "overflow-clip"))
}

/// [`clips_content`], from a node in the mode in force.
#[must_use]
pub fn clips_content_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> bool {
    clips_content(&crate::layout::classes_with(
        editor, node, active, library, theme,
    ))
}

/// A node's own opacity, 0..=1, from its `opacity-*` class. 1 is the absence.
///
/// `opacity-50` is the scale (a bounded integer over 100); `opacity-[37%]`
/// and `opacity-[0.37]` are the two arbitrary spellings CSS itself accepts.
/// Clamped because CSS clamps: an `opacity-[1.5]` is 1, not a brightener.
#[must_use]
pub fn opacity(classes: &ClassList) -> f32 {
    classes
        .accepted()
        .iter()
        .filter_map(|class| class.utility.strip_prefix("opacity-"))
        // Last wins, same as the fill above.
        .next_back()
        .and_then(opacity_value)
        .unwrap_or(1.0)
}

/// [`opacity`], from a node in the mode in force.
#[must_use]
pub fn opacity_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> f32 {
    opacity(&crate::layout::classes_with(
        editor, node, active, library, theme,
    ))
}

/// The blend modes the GPU canvas can actually composite.
///
/// A deliberate subset of the `mix-blend-*` family: these three (plus the
/// absence, [`Blend::Normal`]) are expressible as fixed-function blend states,
/// and the rest of the CSS modes need a destination read the canvas pass does
/// not have. Its own type rather than `canvas::Blend` because this crate does
/// not depend on `canvas`; the desktop's flatten maps one onto the other.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Blend {
    /// Source-over: no `mix-blend-*` class, or `mix-blend-normal`.
    #[default]
    Normal,
    /// `mix-blend-multiply`.
    Multiply,
    /// `mix-blend-screen`.
    Screen,
    /// `mix-blend-plus-lighter`.
    Plus,
}

/// A node's blend mode, from its `mix-blend-*` class.
///
/// **Every other `mix-blend-*` value resolves to [`Blend::Normal`].** The
/// subset accepts the full CSS family, but overlay, darken and the rest need
/// the destination in hand (`B(Cb, Cs)` with both colours) and the pass never
/// reads its target back. Rendering them as the nearest fixed-function state
/// would be a picture of a different design, so an unrenderable mode draws as
/// normal, honestly, until the renderer grows a destination read.
#[must_use]
pub fn blend(classes: &ClassList) -> Blend {
    classes
        .accepted()
        .iter()
        .filter_map(|class| class.utility.strip_prefix("mix-blend-"))
        // Last wins, same as the fill above.
        .next_back()
        .map_or(Blend::Normal, |mode| match mode {
            "multiply" => Blend::Multiply,
            "screen" => Blend::Screen,
            "plus-lighter" => Blend::Plus,
            _ => Blend::Normal,
        })
}

/// [`blend`], from a node in the mode in force.
#[must_use]
pub fn blend_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Blend {
    blend(&crate::layout::classes_with(
        editor, node, active, library, theme,
    ))
}

/// A node's `z-*` value, for paint order among absolute siblings.
///
/// `None` when the class is absent or `z-auto`: the node paints in document
/// order. Only an absolutely positioned node honours it, like CSS, which is
/// why the caller gates on the resolved layout rather than this reader.
#[must_use]
pub fn z_index(classes: &ClassList) -> Option<i32> {
    classes
        .accepted()
        .iter()
        .filter_map(|class| class.utility.strip_prefix("z-"))
        .next_back()
        .and_then(|value| value.parse().ok())
}

/// [`z_index`], resolving an instance against a library.
#[must_use]
pub fn z_index_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Option<i32> {
    z_index(&crate::layout::classes_with(
        editor, node, active, library, theme,
    ))
}

fn opacity_value(value: &str) -> Option<f32> {
    let fraction = if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        match inner.strip_suffix('%') {
            Some(percent) => percent.trim().parse::<f32>().ok()? / 100.0,
            None => inner.trim().parse::<f32>().ok()?,
        }
    } else {
        value.parse::<f32>().ok()? / 100.0
    };
    Some(fraction.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes(input: &str) -> ClassList {
        let (list, _) = doc::class::parse(input, &Theme::default());
        list
    }

    #[test]
    fn opacity_reads_the_scale_and_both_arbitrary_spellings() {
        assert_eq!(opacity(&classes("opacity-0")), 0.0);
        assert_eq!(opacity(&classes("opacity-35")), 0.35);
        assert_eq!(opacity(&classes("flex opacity-50")), 0.5);
        assert_eq!(opacity(&classes("opacity-100")), 1.0);
        assert_eq!(opacity(&classes("opacity-[37%]")), 0.37);
        assert_eq!(opacity(&classes("opacity-[0.37]")), 0.37);
    }

    #[test]
    fn no_opacity_class_is_fully_opaque() {
        assert_eq!(opacity(&classes("flex w-full")), 1.0);
        assert_eq!(opacity(&classes("")), 1.0);
    }

    #[test]
    fn opacity_clamps_the_way_css_does() {
        assert_eq!(opacity(&classes("opacity-[1.5]")), 1.0);
        assert_eq!(opacity(&classes("opacity-[150%]")), 1.0);
    }

    /// The acceptance test the dash work leans on: the three style
    /// keywords must survive the subset's parse, or the reader below never
    /// sees them. `classes()` parses with the real tables, so a keyword
    /// dropped from `bare.rs` fails here, not in a render.
    #[test]
    fn the_border_style_keywords_are_accepted_and_read() {
        assert_eq!(stroke_style(&classes("border")), StrokeStyle::Solid);
        assert_eq!(
            stroke_style(&classes("border border-solid")),
            StrokeStyle::Solid
        );
        assert_eq!(
            stroke_style(&classes("border border-dashed")),
            StrokeStyle::Dashed
        );
        assert_eq!(
            stroke_style(&classes("border-2 border-dotted")),
            StrokeStyle::Dotted
        );
    }

    /// Two style keywords on one node resolve the way CSS resolves them:
    /// by stylesheet order, not attribute order. The utilities share a
    /// specificity, so the later *rule* wins, and the canonical list the
    /// reader walks is sorted into exactly that order; `border-dotted`
    /// therefore beats `border-solid` wherever each sits in the string.
    /// (The write path never produces the pair: `border:style` is one
    /// conflict group in `doc::conflict`, so a style write replaces the
    /// old keyword.)
    #[test]
    fn a_keyword_pair_resolves_by_stylesheet_order_like_css() {
        assert_eq!(
            stroke_style(&classes("border-dashed border-dotted")),
            StrokeStyle::Dotted
        );
        assert_eq!(
            stroke_style(&classes("border-dotted border-solid")),
            StrokeStyle::Dotted
        );
        assert_eq!(
            stroke_style(&classes("border-solid border-dotted")),
            StrokeStyle::Dotted
        );
    }

    /// A colour or width in the same family must not read as a style: the
    /// prefixes share a stem and a sloppy match would turn `border-dashed`
    /// handling into a trap for `border-double` style typos too.
    #[test]
    fn other_border_classes_are_not_styles() {
        assert_eq!(stroke_style(&classes("border-2")), StrokeStyle::Solid);
        assert_eq!(stroke_style(&classes("flex w-full")), StrokeStyle::Solid);
    }

    #[test]
    fn overflow_hidden_and_clip_both_cut_content() {
        assert!(clips_content(&classes("flex overflow-hidden")));
        assert!(clips_content(&classes("overflow-clip")));
    }

    #[test]
    fn blend_reads_the_four_renderable_modes() {
        assert_eq!(blend(&classes("mix-blend-normal")), Blend::Normal);
        assert_eq!(blend(&classes("flex mix-blend-multiply")), Blend::Multiply);
        assert_eq!(blend(&classes("mix-blend-screen")), Blend::Screen);
        assert_eq!(blend(&classes("mix-blend-plus-lighter")), Blend::Plus);
    }

    #[test]
    fn no_blend_class_is_normal() {
        assert_eq!(blend(&classes("flex w-full")), Blend::Normal);
        assert_eq!(blend(&classes("")), Blend::Normal);
    }

    /// The modes the pass cannot render resolve to normal, not to the nearest
    /// thing that compiles: overlay needs the destination in hand, and a wrong
    /// blend is a design decision made for the user.
    #[test]
    fn unrenderable_modes_resolve_to_normal() {
        for class in [
            "mix-blend-overlay",
            "mix-blend-darken",
            "mix-blend-lighten",
            "mix-blend-color-dodge",
            "mix-blend-difference",
            "mix-blend-luminosity",
        ] {
            assert_eq!(blend(&classes(class)), Blend::Normal, "{class}");
        }
    }

    #[test]
    fn the_last_blend_class_wins() {
        assert_eq!(
            blend(&classes("mix-blend-multiply mix-blend-screen")),
            Blend::Screen,
        );
    }

    /// A variant-prefixed blend only applies in its variant's state, exactly
    /// like every other utility: the reader sees the *resolved* list, and a
    /// `dark:mix-blend-multiply` in light mode is not in it.
    #[test]
    fn a_variant_prefixed_blend_waits_for_its_variant() {
        let theme = Theme::default();
        let (list, _) = doc::class::parse("dark:mix-blend-multiply", &theme);
        let light = doc::resolve::resolved_list(&list, &doc::resolve::Active::light());
        assert_eq!(blend(&light), Blend::Normal);
        let dark = doc::resolve::resolved_list(&list, &doc::resolve::Active::dark());
        assert_eq!(blend(&dark), Blend::Multiply);
    }

    #[test]
    fn other_overflows_do_not() {
        assert!(!clips_content(&classes("flex w-full")));
        assert!(!clips_content(&classes("overflow-visible")));
        assert!(!clips_content(&classes("overflow-scroll")));
        // One axis is not a rectangle; see `clips_content`.
        assert!(!clips_content(&classes("overflow-x-hidden")));
    }
}
