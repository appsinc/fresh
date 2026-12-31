//! A node's blurs, resolved through the theme and the mode in force.
//!
//! The same shape as [`crate::paint`] and [`crate::shadow`]: both shells draw
//! the same document, so the one answer to "how blurred is this" lives here
//! rather than in either of them.
//!
//! Two families, two readers. `blur-*` is the layer blur (CSS
//! `filter: blur()`), `backdrop-blur-*` is the backdrop one (CSS
//! `backdrop-filter: blur()`). Both resolve through the theme's `--blur-*`
//! scale, the one `Namespace::Blur` the subset gives them.
//!
//! **The value is CSS's own parameter, which is already a standard
//! deviation.** Filter Effects defines `blur(<length>)` as "a Gaussian blur
//! with the given standard deviation", so unlike `box-shadow` (whose blur
//! radius is *twice* the deviation, `canvas::shadow::sigma`), the number that
//! comes out of these readers goes to the renderer unhalved.

use doc::class::ClassList;
use doc::resolve::Active;
use doc::theme::{Namespace, Theme};

use crdt::NodeId;

use crate::editor::Editor;

/// The `blur-*` radius in an already-resolved class list, in canvas units
/// (px). `None` is no blur, which is almost every node.
#[must_use]
pub fn layer(classes: &ClassList, theme: &Theme) -> Option<f32> {
    family(classes, theme, "blur-")
}

/// The `backdrop-blur-*` radius, resolved the same way.
#[must_use]
pub fn backdrop(classes: &ClassList, theme: &Theme) -> Option<f32> {
    family(classes, theme, "backdrop-blur-")
}

/// [`layer`], from a node in the mode in force, resolving an instance
/// against a library.
#[must_use]
pub fn layer_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Option<f32> {
    layer(
        &crate::layout::classes_with(editor, node, active, library, theme),
        theme,
    )
}

/// [`backdrop`], from a node in the mode in force.
#[must_use]
pub fn backdrop_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Option<f32> {
    backdrop(
        &crate::layout::classes_with(editor, node, active, library, theme),
        theme,
    )
}

/// One family's resolution: last wins, `-none` clears, a token resolves
/// through `--blur-*` and an arbitrary value parses as a length.
///
/// The layer reader never sees the backdrop family: `backdrop-blur-sm`
/// starts with `backdrop-`, not `blur-`, so the prefixes cannot collide.
fn family(classes: &ClassList, theme: &Theme, prefix: &str) -> Option<f32> {
    let mut chosen: Option<f32> = None;
    for class in classes.accepted() {
        let Some(value) = class.utility.strip_prefix(prefix) else {
            continue;
        };
        if value == "none" {
            chosen = None;
            continue;
        }
        let parsed = if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']'))
        {
            doc::layout::px(inner)
        } else {
            theme
                .get(Namespace::Blur, value)
                .and_then(doc::layout::px)
        };
        // An unparseable value keeps whatever stood, rather than clearing:
        // **better unchanged than wrong**, the same stance `paint::rgba`
        // takes with a colour it cannot read.
        if let Some(px) = parsed {
            // A negative blur is not a sharpener; CSS clamps it to none.
            chosen = Some(px.max(0.0));
        }
    }
    // A zero blur draws nothing different from no blur, and emitting it
    // would send the renderer through the offscreen passes for an identity.
    chosen.filter(|px| *px > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Tailwind v4 `--blur-*` scale, as the seed themes carry it.
    fn theme() -> Theme {
        let mut theme = Theme::default();
        for (name, value) in [
            ("xs", "4px"),
            ("sm", "8px"),
            ("md", "12px"),
            ("lg", "16px"),
            ("xl", "24px"),
            ("2xl", "40px"),
            ("3xl", "64px"),
        ] {
            theme.set(Namespace::Blur, name, value);
        }
        theme
    }

    fn classes(input: &str) -> ClassList {
        let (list, _) = doc::class::parse(input, &theme());
        list
    }

    #[test]
    fn a_token_resolves_through_the_blur_scale() {
        let theme = theme();
        assert_eq!(layer(&classes("blur-xs"), &theme), Some(4.0));
        assert_eq!(layer(&classes("flex blur-md"), &theme), Some(12.0));
        assert_eq!(layer(&classes("blur-3xl"), &theme), Some(64.0));
    }

    #[test]
    fn backdrop_resolves_through_the_same_scale() {
        let theme = theme();
        assert_eq!(backdrop(&classes("backdrop-blur-sm"), &theme), Some(8.0));
        assert_eq!(backdrop(&classes("backdrop-blur-2xl"), &theme), Some(40.0));
    }

    /// The two families never read each other: a backdrop blur is not a
    /// layer blur, and vice versa.
    #[test]
    fn the_families_do_not_collide() {
        let theme = theme();
        assert_eq!(layer(&classes("backdrop-blur-sm"), &theme), None);
        assert_eq!(backdrop(&classes("blur-sm"), &theme), None);
    }

    #[test]
    fn an_arbitrary_length_parses() {
        let theme = theme();
        assert_eq!(layer(&classes("blur-[10px]"), &theme), Some(10.0));
        assert_eq!(backdrop(&classes("backdrop-blur-[3px]"), &theme), Some(3.0));
    }

    #[test]
    fn none_clears_and_last_wins() {
        let theme = theme();
        assert_eq!(layer(&classes("blur-md blur-none"), &theme), None);
        assert_eq!(layer(&classes("blur-none blur-md"), &theme), Some(12.0));
        assert_eq!(layer(&classes("blur-sm blur-lg"), &theme), Some(16.0));
    }

    #[test]
    fn no_class_is_no_blur() {
        let theme = theme();
        assert_eq!(layer(&classes("flex w-full"), &theme), None);
        assert_eq!(backdrop(&classes(""), &theme), None);
    }

    /// A zero or negative length is CSS's "no visible blur", and the reader
    /// says so rather than sending the renderer through an identity pass.
    #[test]
    fn zero_and_negative_lengths_are_no_blur() {
        let theme = theme();
        assert_eq!(layer(&classes("blur-[0px]"), &theme), None);
        assert_eq!(layer(&classes("blur-[-4px]"), &theme), None);
    }

    /// An unresolvable token keeps what stood: better unchanged than wrong.
    #[test]
    fn an_unknown_token_keeps_the_standing_value() {
        let theme = theme();
        assert_eq!(layer(&classes("blur-md blur-mystery"), &theme), Some(12.0));
    }
}
