//! A node's corner radii, resolved from the `rounded-*` family.
//!
//! The same shape as [`crate::paint`]: both shells draw the same document, so
//! the one answer to "how round is this corner" lives here rather than in
//! either of them. The output order is top-left, top-right, bottom-right,
//! bottom-left, which is CSS's `border-radius` shorthand order and the order
//! `canvas::Node::radii` carries to the shader.
//!
//! **Precedence is by scope, then by position.** A corner class outranks a
//! side class outranks the uniform `rounded-*`, wherever each sits in the
//! string; among classes of the same scope the later one wins. That is the
//! order Tailwind's own stylesheet applies them in (corners are emitted after
//! sides, sides after the shorthand), so a class list that survived
//! `doc::conflict::merge` and one typed raw resolve alike.

use doc::class::ClassList;
use doc::resolve::Active;
use doc::theme::{Namespace, Theme};

use crdt::NodeId;

use crate::editor::Editor;

/// Corner radii in canvas units: top-left, top-right, bottom-right, bottom-left.
pub type Radii = [f32; 4];

/// What `rounded-full` resolves to.
///
/// Tailwind's own value is `calc(infinity * 1px)`; the shader clamps every
/// radius to half the node's shorter side, so any value past that clamp is
/// exact. A finite number rather than `f32::INFINITY` so the GPU word never
/// carries a non-finite float.
pub const FULL: f32 = 1.0e6;

/// A node's corner radii in the mode in force, resolving an instance against
/// a library.
#[must_use]
pub fn radii_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Radii {
    from_classes(
        &crate::layout::classes_with(editor, node, active, library, theme),
        theme,
    )
}

/// The `rounded-*` radii in an already-resolved class list.
#[must_use]
pub fn from_classes(classes: &ClassList, theme: &Theme) -> Radii {
    let mut out: Radii = [0.0; 4];
    // The scope each corner was last set at, so a side class cannot undo a
    // corner class that happens to sit earlier in the string.
    let mut scope = [Scope::Uniform; 4];
    for class in classes.accepted() {
        let Some((corners, at)) = target(&class.utility) else {
            continue;
        };
        let Some(value) = class
            .utility
            .get(at.stem_len()..)
            .and_then(|rest| rest.strip_prefix('-'))
        else {
            continue;
        };
        let Some(px) = radius_value(value, theme) else {
            continue;
        };
        for corner in corners {
            if at >= scope[*corner] {
                scope[*corner] = at;
                out[*corner] = px;
            }
        }
    }
    out
}

/// How specifically a class names its corners. Order matters: `derive(Ord)` on
/// the declaration order is the precedence rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Scope {
    Uniform,
    Side,
    Corner,
}

impl Scope {
    /// How long this scope's stem is (`rounded`, `rounded-t`, `rounded-tl`),
    /// so the value starts one dash later.
    const fn stem_len(self) -> usize {
        match self {
            Self::Uniform => "rounded".len(),
            Self::Side => "rounded-t".len(),
            Self::Corner => "rounded-tl".len(),
        }
    }
}

/// Corner indices: top-left, top-right, bottom-right, bottom-left.
const TL: usize = 0;
const TR: usize = 1;
const BR: usize = 2;
const BL: usize = 3;

/// Which corners a `rounded` utility names, and at what scope.
///
/// Longest stem first, for the same reason `doc::layout` matches its valued
/// stems that way: `rounded-tl-sm` begins with `rounded-t`, and splitting at
/// the shorter stem would read the corner as the side value `l-sm`.
fn target(utility: &str) -> Option<(&'static [usize], Scope)> {
    const TABLE: &[(&str, &[usize], Scope)] = &[
        ("rounded-tl-", &[TL], Scope::Corner),
        ("rounded-tr-", &[TR], Scope::Corner),
        ("rounded-br-", &[BR], Scope::Corner),
        ("rounded-bl-", &[BL], Scope::Corner),
        ("rounded-t-", &[TL, TR], Scope::Side),
        ("rounded-r-", &[TR, BR], Scope::Side),
        ("rounded-b-", &[BR, BL], Scope::Side),
        ("rounded-l-", &[BL, TL], Scope::Side),
        ("rounded-", &[TL, TR, BR, BL], Scope::Uniform),
    ];
    TABLE
        .iter()
        .find(|(stem, _, _)| utility.starts_with(stem))
        .map(|(_, corners, scope)| (*corners, *scope))
}

/// One radius value in pixels: a keyword, a `--radius-*` token, or an
/// arbitrary length.
fn radius_value(value: &str, theme: &Theme) -> Option<f32> {
    if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        return px(inner);
    }
    match value {
        "none" => Some(0.0),
        "full" => Some(FULL),
        token => theme.get(Namespace::Radius, token).and_then(px),
    }
}

/// A CSS length in pixels. `rem` at the CSS default of 16px, the same reading
/// `doc::layout` gives a spacing value.
fn px(raw: &str) -> Option<f32> {
    let raw = raw.trim();
    if let Some(n) = raw.strip_suffix("px") {
        return n.parse().ok();
    }
    if let Some(n) = raw.strip_suffix("rem") {
        return n.parse::<f32>().ok().map(|n| n * 16.0);
    }
    raw.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme() -> Theme {
        Theme::parse(
            r"
@theme {
  --radius-sm: 0.25rem;
  --radius-md: 0.375rem;
  --radius-lg: 0.5rem;
  --radius-xl: 0.75rem;
}
",
        )
    }

    // `md`/`lg`/`xl` throughout rather than `sm`: the parser applies the v3
    // to v4 renames, and v3 `rounded-sm` arrives here as `rounded-xs`, which
    // would make these tests about the rename table.
    fn radii(classes: &str) -> Radii {
        let theme = theme();
        let (list, _) = doc::class::parse(classes, &theme);
        from_classes(&list, &theme)
    }

    #[test]
    fn no_rounded_class_means_square() {
        assert_eq!(radii("flex w-full"), [0.0; 4]);
    }

    #[test]
    fn uniform_rounds_all_four() {
        assert_eq!(radii("rounded-lg"), [8.0; 4]);
        assert_eq!(radii("rounded-none"), [0.0; 4]);
        assert_eq!(radii("rounded-full"), [FULL; 4]);
    }

    #[test]
    fn each_side_names_its_two_corners() {
        assert_eq!(radii("rounded-t-lg"), [8.0, 8.0, 0.0, 0.0]);
        assert_eq!(radii("rounded-r-lg"), [0.0, 8.0, 8.0, 0.0]);
        assert_eq!(radii("rounded-b-lg"), [0.0, 0.0, 8.0, 8.0]);
        assert_eq!(radii("rounded-l-lg"), [8.0, 0.0, 0.0, 8.0]);
    }

    #[test]
    fn each_corner_names_itself() {
        assert_eq!(radii("rounded-tl-lg"), [8.0, 0.0, 0.0, 0.0]);
        assert_eq!(radii("rounded-tr-lg"), [0.0, 8.0, 0.0, 0.0]);
        assert_eq!(radii("rounded-br-lg"), [0.0, 0.0, 8.0, 0.0]);
        assert_eq!(radii("rounded-bl-lg"), [0.0, 0.0, 0.0, 8.0]);
    }

    #[test]
    fn a_side_refines_the_uniform_whichever_is_written_first() {
        assert_eq!(radii("rounded-lg rounded-t-md"), [6.0, 6.0, 8.0, 8.0]);
        assert_eq!(radii("rounded-t-md rounded-lg"), [6.0, 6.0, 8.0, 8.0]);
    }

    #[test]
    fn a_corner_refines_a_side_whichever_is_written_first() {
        assert_eq!(radii("rounded-t-lg rounded-tl-md"), [6.0, 8.0, 0.0, 0.0]);
        assert_eq!(radii("rounded-tl-md rounded-t-lg"), [6.0, 8.0, 0.0, 0.0]);
    }

    #[test]
    fn all_three_scopes_layer() {
        assert_eq!(
            radii("rounded-md rounded-b-lg rounded-br-xl"),
            [6.0, 6.0, 12.0, 8.0],
        );
    }

    #[test]
    fn within_a_scope_the_later_class_wins() {
        assert_eq!(radii("rounded-md rounded-lg"), [8.0; 4]);
        assert_eq!(radii("rounded-t-md rounded-t-lg"), [8.0, 8.0, 0.0, 0.0]);
        assert_eq!(radii("rounded-tl-xl rounded-tl-md"), [6.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn overlapping_sides_leave_the_later_one_on_the_shared_corner() {
        // `rounded-t-*` and `rounded-l-*` both name the top-left.
        assert_eq!(radii("rounded-t-md rounded-l-lg"), [8.0, 6.0, 0.0, 8.0]);
    }

    #[test]
    fn corner_none_cuts_one_corner_out_of_a_rounded_box() {
        assert_eq!(radii("rounded-lg rounded-tl-none"), [0.0, 8.0, 8.0, 8.0]);
    }

    #[test]
    fn arbitrary_values_resolve_at_every_scope() {
        assert_eq!(radii("rounded-[10px]"), [10.0; 4]);
        assert_eq!(radii("rounded-t-[3px]"), [3.0, 3.0, 0.0, 0.0]);
        assert_eq!(radii("rounded-tl-[1.5px]"), [1.5, 0.0, 0.0, 0.0]);
        assert_eq!(radii("rounded-[0.5rem]"), [8.0; 4]);
    }

    #[test]
    fn an_unknown_token_sets_nothing() {
        // The parser already rejected it, so it arrives inert and resolution
        // never sees it; this holds the pipeline's end-to-end answer.
        assert_eq!(radii("rounded-enormous"), [0.0; 4]);
    }
}
