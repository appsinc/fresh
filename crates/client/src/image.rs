//! A node's image fill and flips, resolved from its classes.
//!
//! The same shape as [`crate::blur`] and [`crate::shadow`]: both shells draw
//! the same document, so the one answer to "what image fills this box" lives
//! here rather than in either of them.
//!
//! The authoring form (0045) is `bg-[url(assets/<name>)]`, the one `url()`
//! the subset carries, steered by the `object-*` fit and position keywords
//! and `bg-repeat`/`bg-no-repeat`. The fit math itself is CSS background
//! semantics (`background-size` and `background-position`), which is what
//! the renderer computes; this reader only names the mode.
//!
//! Flips are the two serialisations the subset accepts: `-scale-x-100`
//! (Tailwind's negative utility, a percentage) and `scale-x-[-1]` (the
//! arbitrary factor). Either resolves to the same answer, "mirrored", so
//! the reader reduces both to a boolean per axis.

use alloc::string::{String, ToString};

use doc::class::ClassList;
use doc::resolve::Active;
use doc::theme::Theme;

use crdt::NodeId;

use crate::editor::Editor;

/// How the image is sized into its box, CSS `background-size` semantics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Fit {
    /// `object-fill`, and the absence of any fit keyword: the image is
    /// stretched to the box, CSS `background-size: 100% 100%`.
    #[default]
    Fill,
    /// `object-contain`: the largest size that fits entirely, letterboxed.
    Contain,
    /// `object-cover`: the smallest size that covers the box, cropped.
    Cover,
    /// `object-none`: the image's natural size, cropped or letterboxed.
    None,
    /// `object-scale-down`: natural size, shrunk to fit when it would not.
    ScaleDown,
}

/// One image fill: the asset it references and how it sits in its box.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageFill {
    /// The `<name>` inside `url(assets/<name>)`: one plain file name in the
    /// document's own assets directory. The renderer keys its uploads on it.
    pub asset: String,
    pub fit: Fit,
    /// Where the image sits when it does not fill the box, as the CSS
    /// `background-position` fractions: `[0.5, 0.5]` is center, `[1.0, 0.0]`
    /// is top right. The offset is `(box - image) * fraction` per axis.
    pub position: [f32; 2],
    /// `bg-repeat` tiles the scaled image across the box; the default is
    /// `bg-no-repeat`, one copy.
    pub tile: bool,
}

/// The image fill in an already-resolved class list. `None` is no image,
/// which is almost every node.
///
/// Fit, position and tile are read even when they precede the url in the
/// list: they are separate utilities and the class order is canonical, not
/// meaningful. Last wins within each family, the way every reader here reads.
#[must_use]
pub fn fill(classes: &ClassList) -> Option<ImageFill> {
    let mut asset: Option<String> = None;
    let mut fit = Fit::default();
    let mut position = [0.5, 0.5];
    let mut tile = false;
    for class in classes.accepted() {
        let utility = class.utility.as_str();
        if let Some(name) = utility
            .strip_prefix("bg-[url(assets/")
            .and_then(|v| v.strip_suffix(")]"))
        {
            asset = Some(name.to_string());
        } else if let Some(keyword) = utility.strip_prefix("object-") {
            match keyword {
                "fill" => fit = Fit::Fill,
                "contain" => fit = Fit::Contain,
                "cover" => fit = Fit::Cover,
                "none" => fit = Fit::None,
                "scale-down" => fit = Fit::ScaleDown,
                other => {
                    if let Some(at) = position_of(other) {
                        position = at;
                    }
                }
            }
        } else if utility == "bg-repeat" {
            tile = true;
        } else if utility == "bg-no-repeat" {
            tile = false;
        } else if utility == "bg-cover" {
            // The background-shorthand spellings the subset also carries:
            // `place_image` writes `bg-cover` and the Image tool follows it,
            // so the reader treats them as the fit they mean. A document
            // carrying one must draw the same as one carrying `object-cover`,
            // or the MCP write and the control write would disagree on
            // screen.
            fit = Fit::Cover;
        } else if utility == "bg-contain" {
            fit = Fit::Contain;
        } else if utility == "bg-center" {
            position = [0.5, 0.5];
        }
    }
    Some(ImageFill {
        asset: asset?,
        fit,
        position,
        tile,
    })
}

/// The nine `object-{position}` keywords as CSS `background-position`
/// fractions. Tailwind v4 spells the corners vertical-first
/// (`top-left`, never v3's `left-top`), and the subset follows it.
fn position_of(keyword: &str) -> Option<[f32; 2]> {
    Some(match keyword {
        "center" => [0.5, 0.5],
        "top" => [0.5, 0.0],
        "bottom" => [0.5, 1.0],
        "left" => [0.0, 0.5],
        "right" => [1.0, 0.5],
        "top-left" => [0.0, 0.0],
        "top-right" => [1.0, 0.0],
        "bottom-left" => [0.0, 1.0],
        "bottom-right" => [1.0, 1.0],
        _ => return None,
    })
}

/// The node's flips, `(flip_x, flip_y)`, from its `scale-x`/`scale-y`
/// classes: a resolved scale below zero is a mirror, anything else is not.
/// Last wins per axis, so `scale-x-100` after `-scale-x-100` un-flips.
#[must_use]
pub fn flips(classes: &ClassList) -> (bool, bool) {
    let mut x = false;
    let mut y = false;
    for class in classes.accepted() {
        let utility = class.utility.as_str();
        let (negated, body) = match utility.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, utility),
        };
        if let Some(value) = body.strip_prefix("scale-x-") {
            if let Some(mirrored) = mirrors(negated, value) {
                x = mirrored;
            }
        } else if let Some(value) = body.strip_prefix("scale-y-")
            && let Some(mirrored) = mirrors(negated, value)
        {
            y = mirrored;
        }
    }
    (x, y)
}

/// Whether one `scale-*` value mirrors its axis. `negated` is the leading
/// dash of the negative utility form; the value itself may also carry the
/// sign in its arbitrary form (`[-1]`). The two compose: a doubled negative
/// is the identity, exactly as the CSS it serialises to. An unreadable
/// value is `None`, keeping whatever stood: better unchanged than wrong,
/// the same stance `blur::family` takes.
fn mirrors(negated: bool, value: &str) -> Option<bool> {
    let factor: f32 = if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']'))
    {
        inner.strip_suffix('%').unwrap_or(inner).parse().ok()?
    } else {
        value.parse().ok()?
    };
    Some((factor < 0.0) != negated && factor != 0.0)
}

/// [`fill`], from a node in the mode in force, resolving an instance
/// against a library.
#[must_use]
pub fn fill_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Option<ImageFill> {
    fill(&crate::layout::classes_with(
        editor, node, active, library, theme,
    ))
}

/// [`flips`], from a node in the mode in force.
#[must_use]
pub fn flips_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> (bool, bool) {
    flips(&crate::layout::classes_with(
        editor, node, active, library, theme,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes(input: &str) -> ClassList {
        let (list, report) = doc::class::parse(input, &Theme::default());
        assert!(
            report.rejects().is_empty(),
            "{input}: {:?}",
            report.rejects()
        );
        list
    }

    #[test]
    fn an_asset_url_names_the_image() {
        let fill = fill(&classes("bg-[url(assets/logo.png)]")).expect("an image");
        assert_eq!(fill.asset, "logo.png");
    }

    #[test]
    fn no_url_is_no_image_whatever_else_stands() {
        assert_eq!(fill(&classes("object-cover bg-repeat")), None);
        assert_eq!(fill(&classes("flex w-full rounded-full")), None);
    }

    /// The default is CSS background's own: stretched to the box, one copy,
    /// centred when a position ever matters.
    #[test]
    fn the_defaults_are_fill_center_no_repeat() {
        let fill = fill(&classes("bg-[url(assets/a.png)]")).expect("an image");
        assert_eq!(fill.fit, Fit::Fill);
        assert_eq!(fill.position, [0.5, 0.5]);
        assert!(!fill.tile);
    }

    #[test]
    fn each_fit_keyword_resolves() {
        for (keyword, want) in [
            ("object-fill", Fit::Fill),
            ("object-contain", Fit::Contain),
            ("object-cover", Fit::Cover),
            ("object-none", Fit::None),
            ("object-scale-down", Fit::ScaleDown),
        ] {
            let list = classes(&alloc::format!("bg-[url(assets/a.png)] {keyword}"));
            assert_eq!(fill(&list).expect("an image").fit, want, "{keyword}");
        }
    }

    #[test]
    fn each_position_keyword_resolves_to_its_fractions() {
        for (keyword, want) in [
            ("object-center", [0.5, 0.5]),
            ("object-top", [0.5, 0.0]),
            ("object-right", [1.0, 0.5]),
            ("object-bottom", [0.5, 1.0]),
            ("object-left", [0.0, 0.5]),
            ("object-top-left", [0.0, 0.0]),
            ("object-top-right", [1.0, 0.0]),
            ("object-bottom-left", [0.0, 1.0]),
            ("object-bottom-right", [1.0, 1.0]),
        ] {
            let list = classes(&alloc::format!("bg-[url(assets/a.png)] {keyword}"));
            assert_eq!(fill(&list).expect("an image").position, want, "{keyword}",);
        }
    }

    /// The two repeat keywords are one conflict group, so an edit replaces
    /// the standing one and a list never carries both for long. When a
    /// hand-written list does carry both, canonical order decides (the
    /// serialisation is order-fixed, so input order cannot), and
    /// `bg-repeat` canonicalises after `bg-no-repeat`.
    #[test]
    fn repeat_tiles_and_an_edit_replaces_it() {
        let on = fill(&classes("bg-[url(assets/a.png)] bg-repeat")).expect("an image");
        assert!(on.tile);
        let (list, _) = doc::class::parse("bg-[url(assets/a.png)] bg-repeat", &Theme::default());
        let merged = doc::layout::apply(&list, &["bg-no-repeat"], &Theme::default());
        let off = fill(&merged).expect("an image");
        assert!(!off.tile, "{}", merged.text());
    }

    /// The background-shorthand spellings resolve to the fit they mean:
    /// `bg-cover` is what `place_image` writes, and a canvas that ignored it
    /// would draw an agent's image stretched while calling it covered.
    #[test]
    fn the_bg_shorthand_spellings_resolve() {
        let covered = fill(&classes("bg-[url(assets/a.png)] bg-cover")).expect("an image");
        assert_eq!(covered.fit, Fit::Cover);
        let contained = fill(&classes("bg-[url(assets/a.png)] bg-contain")).expect("an image");
        assert_eq!(contained.fit, Fit::Contain);
        let centred = fill(&classes("bg-[url(assets/a.png)] bg-center")).expect("an image");
        assert_eq!(centred.position, [0.5, 0.5]);
    }

    /// A fit and a position are separate families: one never clears the other.
    #[test]
    fn fit_and_position_do_not_collide() {
        let both = fill(&classes(
            "bg-[url(assets/a.png)] object-cover object-top-right",
        ))
        .expect("an image");
        assert_eq!(both.fit, Fit::Cover);
        assert_eq!(both.position, [1.0, 0.0]);
    }

    /// Both serialisations of a flip resolve to the same mirror: the
    /// negative percentage utility and the arbitrary factor.
    #[test]
    fn both_flip_spellings_mirror() {
        assert_eq!(flips(&classes("-scale-x-100")), (true, false));
        assert_eq!(flips(&classes("scale-x-[-1]")), (true, false));
        assert_eq!(flips(&classes("-scale-y-100")), (false, true));
        assert_eq!(flips(&classes("scale-y-[-1]")), (false, true));
        assert_eq!(flips(&classes("-scale-x-100 -scale-y-100")), (true, true));
    }

    #[test]
    fn a_positive_scale_is_not_a_flip_and_last_wins() {
        assert_eq!(flips(&classes("scale-x-100")), (false, false));
        assert_eq!(flips(&classes("-scale-x-100 scale-x-100")), (false, false));
        assert_eq!(flips(&classes("scale-x-100 -scale-x-100")), (true, false));
        assert_eq!(flips(&classes("")), (false, false));
    }

    /// The axes never read each other.
    #[test]
    fn the_axes_do_not_collide() {
        assert_eq!(flips(&classes("-scale-x-100 scale-y-100")), (true, false));
        assert_eq!(flips(&classes("scale-x-100 -scale-y-100")), (false, true));
    }
}
