//! An svg node's paints, resolved from its classes.
//!
//! The same shape as [`crate::image`] and [`crate::blur`]: both shells
//! rasterise the same document, so the one answer to "what colour does this
//! vector take" lives here. The authoring form (0045) is the `fill-*` and
//! `stroke-*` colour stems: a theme token (`fill-accent`), an arbitrary
//! colour (`fill-[#17C964]`), or the keywords `none` and `current`.
//!
//! What the answer *means* is the rasteriser's business: a resolved fill
//! becomes `currentColor` for sources that use it, and a root-attribute
//! override for sources that do not (`doc::jsx::svg::assemble`). This
//! reader only resolves classes to colours.

use doc::class::ClassList;
use doc::resolve::Active;
use doc::theme::{Namespace, Theme};

use crdt::NodeId;

use crate::editor::Editor;
use crate::paint::{Rgba, rgba};

/// An svg node's two paints. `None` per side means "the classes say
/// nothing": the rasteriser falls back to its default ink rather than to
/// transparent, because an icon pasted with no recolour must still be
/// visible.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Paints {
    pub fill: Option<Rgba>,
    pub stroke: Option<Rgba>,
}

/// The `fill-*` and `stroke-*` colours in an already-resolved class list.
/// Last wins per stem, the way every reader here reads. `fill-none` and
/// `fill-current` resolve to `None`: neither names a colour of its own.
#[must_use]
pub fn paints(classes: &ClassList, theme: &Theme) -> Paints {
    let mut out = Paints::default();
    for class in classes.accepted() {
        let utility = class.utility.as_str();
        if let Some(value) = utility.strip_prefix("fill-") {
            out.fill = colour(value, theme);
        } else if let Some(value) = utility.strip_prefix("stroke-") {
            out.stroke = colour(value, theme);
        }
    }
    out
}

/// One stem value as a colour: a theme token, or an arbitrary `[#hex]`.
fn colour(value: &str, theme: &Theme) -> Option<Rgba> {
    if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        return rgba(inner);
    }
    theme.get(Namespace::Color, value).and_then(rgba)
}

/// [`paints`], from a node in the mode in force, resolving an instance
/// against a library.
#[must_use]
pub fn paints_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Paints {
    paints(
        &crate::layout::classes_with(editor, node, active, library, theme),
        theme,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes(input: &str) -> ClassList {
        let (list, report) = doc::class::parse(input, &theme());
        assert!(
            report.rejects().is_empty(),
            "{input}: {:?}",
            report.rejects()
        );
        list
    }

    fn theme() -> Theme {
        Theme::parse(
            r"@theme {
  --color-accent: #006FEE;
  --color-ink: #11181C;
}",
        )
    }

    #[test]
    fn a_token_resolves_through_the_theme() {
        let paints = paints(&classes("fill-accent"), &theme());
        assert_eq!(paints.fill, rgba("#006FEE"));
        assert_eq!(paints.stroke, None);
    }

    #[test]
    fn an_arbitrary_colour_resolves_by_its_hex() {
        let paints = paints(&classes("stroke-[#17C964] fill-[#F00]"), &theme());
        assert_eq!(paints.stroke, rgba("#17C964"));
        assert_eq!(paints.fill, rgba("#FF0000"));
    }

    /// `none` and `current` name no colour, so they resolve to the default:
    /// better the rasteriser's ink than a guessed value.
    #[test]
    fn keywords_and_absence_resolve_to_none() {
        assert_eq!(paints(&classes("fill-none"), &theme()), Paints::default());
        assert_eq!(
            paints(&classes("stroke-current"), &theme()),
            Paints::default()
        );
        assert_eq!(paints(&classes("flex"), &theme()), Paints::default());
    }

    #[test]
    fn the_stems_do_not_read_each_other() {
        let paints = paints(&classes("fill-accent stroke-ink"), &theme());
        assert_eq!(paints.fill, rgba("#006FEE"));
        assert_eq!(paints.stroke, rgba("#11181C"));
    }
}
