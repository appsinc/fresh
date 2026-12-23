//! Icons, fetched from IconMCP and embedded verbatim.
//!
//! **Never hand-draw an SVG, use another icon library, or use emoji.** One icon
//! per meaning, and the meanings are fixed by the F-3 registry in
//! `docs/shipped/0013-design-foundations.md` — 45 IDs resolved once so the whole
//! system uses one glyph per concept.
//!
//! Each body is IconMCP's output unmodified, on a 16-unit grid with
//! `stroke="currentColor"`. Rune resolves `currentColor` against the colour the
//! caller sets, so unlike Paper there is no risk of it baking to black.
//!
//! # Adding one
//!
//! Look the meaning up in the F-3 registry, fetch that exact ID with IconMCP, and
//! paste the body. Do not substitute a similar-looking glyph, and do not invent a
//! meaning the registry does not have — add it to the registry first.

use rune::Icon;

/// Selection tool. `editor/select-pointer`.
pub static SELECT: Icon = Icon::svg(
    "select-pointer",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="0.833" stroke-linecap="round" stroke-linejoin="round"><g><path d="M2.25 4.75 L2.25 3.05 C2.25 2.608 2.608 2.25 3.05 2.25 L4.75 2.25"/><line x1="7.25" y1="2.25" x2="9.25" y2="2.25"/><path d="M11.75 2.25 L12 2.25 C12.138 2.25 12.25 2.362 12.25 2.5 L12.25 4.75"/><line x1="2.25" y1="7.25" x2="2.25" y2="9.25"/><path d="M2.25 11.75 L2.25 12 C2.25 12.138 2.362 12.25 2.5 12.25 L4.75 12.25"/><path d="M7.04 7.823 L8.822 12.185 C9.028 12.69 9.747 12.681 9.939 12.17 L10.454 10.804 C10.515 10.643 10.643 10.515 10.804 10.454 L12.17 9.939 C12.681 9.747 12.69 9.028 12.185 8.822 L7.823 7.04 C7.33 6.839 6.839 7.33 7.04 7.823 Z"/></g></svg>"##,
);

/// Frame. `editor/frame`.
pub static FRAME: Icon = Icon::svg(
    "frame",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="0.833" stroke-linecap="round" stroke-linejoin="round"><g><line x1="4.5" y1="1.75" x2="4.5" y2="14.25"/><line x1="11.5" y1="1.75" x2="11.5" y2="14.25"/><line x1="1.75" y1="4.5" x2="14.25" y2="4.5"/><line x1="1.75" y1="11.5" x2="14.25" y2="11.5"/></g></svg>"##,
);

/// Close / dismiss. `generic/close`.
pub static CLOSE: Icon = Icon::svg(
    "close",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="0.833" stroke-linecap="round" stroke-linejoin="round"><g><line x1="3.75" y1="3.75" x2="12.25" y2="12.25"/><line x1="12.25" y1="3.75" x2="3.75" y2="12.25"/></g></svg>"##,
);

/// Every icon ported so far, for the gallery and for the coverage test.
pub static ALL: &[&Icon] = &[&SELECT, &FRAME, &CLOSE];

#[cfg(test)]
mod tests {
    use super::*;

    /// A body that is not a parseable `<svg viewBox>` renders as nothing, and
    /// "nothing" is indistinguishable from "this icon is subtle" until someone
    /// looks at it at 2x. Check it here instead.
    #[test]
    fn every_icon_has_a_resolvable_viewbox() {
        for ic in ALL {
            assert!(ic.view_box().is_some(), "{} has no usable viewBox", ic.name);
        }
    }

    /// One icon per meaning (F-3). A duplicate name means two meanings resolved
    /// to the same glyph, which is the thing the registry exists to prevent.
    #[test]
    fn names_are_unique() {
        let mut seen: Vec<&str> = ALL.iter().map(|i| i.name).collect();
        let before = seen.len();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), before, "two icons share a name");
    }

    /// IconMCP draws on a 16-unit grid and our tokens assume it. An icon on a
    /// different grid reads at the wrong optical weight beside the others.
    #[test]
    fn all_icons_share_the_sixteen_unit_grid() {
        for ic in ALL {
            let vb = ic.view_box().expect("viewBox");
            assert_eq!(
                [vb[2], vb[3]],
                [16.0, 16.0],
                "{} is not on a 16-unit grid",
                ic.name
            );
        }
    }
}
