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

/// Rectangle tool. `editor/square`.
pub static SQUARE: Icon = Icon::svg(
    "square",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><g><rect x="2.5" y="2.5" width="11" height="11" rx="2"/></g></svg>"##,
);

/// Ellipse tool. `editor/circle`.
pub static CIRCLE: Icon = Icon::svg(
    "circle",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><g><circle cx="8" cy="8" r="6"/></g></svg>"##,
);

/// Component. `editor/component`.
pub static COMPONENT: Icon = Icon::svg(
    "component",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><g><path d="M8.424 2.174 L9.576 3.326 C9.81 3.56 9.81 3.94 9.576 4.174 L8.424 5.326 C8.19 5.56 7.81 5.56 7.576 5.326 L6.424 4.174 C6.19 3.94 6.19 3.56 6.424 3.326 L7.576 2.174 C7.81 1.94 8.19 1.94 8.424 2.174 Z"/><path d="M12.674 6.424 L13.826 7.576 C14.06 7.81 14.06 8.19 13.826 8.424 L12.674 9.576 C12.44 9.81 12.06 9.81 11.826 9.576 L10.674 8.424 C10.44 8.19 10.44 7.81 10.674 7.576 L11.826 6.424 C12.06 6.19 12.44 6.19 12.674 6.424 Z"/><path d="M8.424 10.674 L9.576 11.826 C9.81 12.06 9.81 12.44 9.576 12.674 L8.424 13.826 C8.19 14.06 7.81 14.06 7.576 13.826 L6.424 12.674 C6.19 12.44 6.19 12.06 6.424 11.826 L7.576 10.674 C7.81 10.44 8.19 10.44 8.424 10.674 Z"/><path d="M4.174 6.424 L5.326 7.576 C5.56 7.81 5.56 8.19 5.326 8.424 L4.174 9.576 C3.94 9.81 3.56 9.81 3.326 9.576 L2.174 8.424 C1.94 8.19 1.94 7.81 2.174 7.576 L3.326 6.424 C3.56 6.19 3.94 6.19 4.174 6.424 Z"/></g></svg>"##,
);

/// Component instance. `editor/component-instance`.
pub static INSTANCE: Icon = Icon::svg(
    "component-instance",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><g><path d="M8.707 2.707 L13.293 7.293 C13.683 7.683 13.683 8.317 13.293 8.707 L8.707 13.293 C8.317 13.683 7.683 13.683 7.293 13.293 L2.707 8.707 C2.317 8.317 2.317 7.683 2.707 7.293 L7.293 2.707 C7.683 2.317 8.317 2.317 8.707 2.707 Z"/><path d="M8.424 6.174 L9.826 7.576 C10.06 7.81 10.06 8.19 9.826 8.424 L8.424 9.826 C8.19 10.06 7.81 10.06 7.576 9.826 L6.174 8.424 C5.94 8.19 5.94 7.81 6.174 7.576 L7.576 6.174 C7.81 5.94 8.19 5.94 8.424 6.174 Z"/></g></svg>"##,
);

/// Text node. `editor/text-layer`.
pub static TEXT_LAYER: Icon = Icon::svg(
    "text-layer",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><g><path d="M8.381 2.206 L12.701 4.547 C13.26 4.849 13.26 5.651 12.701 5.953 L8.381 8.294 C8.143 8.422 7.857 8.422 7.619 8.294 L3.299 5.953 C2.74 5.651 2.74 4.849 3.299 4.547 L7.619 2.206 C7.857 2.078 8.143 2.078 8.381 2.206 Z"/><line x1="2" y1="8.5" x2="7.25" y2="11.344"/><line x1="9.5" y1="10" x2="14" y2="10"/><line x1="11.75" y1="10" x2="11.75" y2="14"/></g></svg>"##,
);

/// Group node. `editor/group`.
pub static GROUP: Icon = Icon::svg(
    "group",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><g><path d="M2.25 4.75 L2.25 3.25 C2.25 2.698 2.698 2.25 3.25 2.25 L4.75 2.25"/><path d="M11.25 2.25 L12.75 2.25 C13.302 2.25 13.75 2.698 13.75 3.25 L13.75 4.75"/><path d="M13.75 11.25 L13.75 12.75 C13.75 13.302 13.302 13.75 12.75 13.75 L11.25 13.75"/><path d="M4.75 13.75 L3.25 13.75 C2.698 13.75 2.25 13.302 2.25 12.75 L2.25 11.25"/><path d="M7.25 8.75 L5.55 8.75 C5.108 8.75 4.75 8.392 4.75 7.95 L4.75 5.55 C4.75 5.108 5.108 4.75 5.55 4.75 L7.95 4.75 C8.392 4.75 8.75 5.108 8.75 5.55 L8.75 7.25"/><rect x="7.25" y="7.25" width="4" height="4" rx="0.8"/></g></svg>"##,
);

/// Page / artboard. `editor/artboard`.
pub static ARTBOARD: Icon = Icon::svg(
    "artboard",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><g><rect x="2.25" y="4.75" width="11.5" height="9" rx="2"/><line x1="2.25" y1="2.25" x2="6.5" y2="2.25"/></g></svg>"##,
);

/// Move. `editor/move`.
pub static MOVE: Icon = Icon::svg(
    "move",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><g><line x1="8" y1="1.75" x2="8" y2="14.25"/><line x1="1.75" y1="8" x2="14.25" y2="8"/><path d="M6 3.75 L8 1.75 L10 3.75"/><path d="M6 12.25 L8 14.25 L10 12.25"/><path d="M3.75 6 L1.75 8 L3.75 10"/><path d="M12.25 6 L14.25 8 L12.25 10"/></g></svg>"##,
);

/// Align left. `editor/align-objects-left`.
pub static ALIGN_LEFT: Icon = Icon::svg(
    "align-objects-left",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><g><line x1="2.25" y1="2.25" x2="2.25" y2="13.75"/><rect x="4.75" y="3.5" width="9" height="3" rx="1"/><rect x="4.75" y="9.5" width="5.5" height="3" rx="1"/></g></svg>"##,
);

/// Align centre. `editor/align-objects-center`.
pub static ALIGN_CENTER: Icon = Icon::svg(
    "align-objects-center",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><g><rect x="2.5" y="3.5" width="11" height="3" rx="1"/><rect x="4.75" y="9.5" width="6.5" height="3" rx="1"/><line x1="8" y1="1.75" x2="8" y2="14.25"/></g></svg>"##,
);

/// Align right. `editor/align-objects-right`.
pub static ALIGN_RIGHT: Icon = Icon::svg(
    "align-objects-right",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><g><line x1="13.75" y1="2.25" x2="13.75" y2="13.75"/><rect x="2.25" y="3.5" width="9" height="3" rx="1"/><rect x="5.75" y="9.5" width="5.5" height="3" rx="1"/></g></svg>"##,
);

/// Distribute horizontally. `editor/distribute-horizontal`.
pub static DISTRIBUTE_H: Icon = Icon::svg(
    "distribute-horizontal",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><g><line x1="2" y1="1.75" x2="2" y2="14.25"/><line x1="14" y1="1.75" x2="14" y2="14.25"/><line x1="6" y1="4.5" x2="6" y2="11.5"/><line x1="10" y1="4.5" x2="10" y2="11.5"/></g></svg>"##,
);

/// Mask / subtract. `editor/boolean-subtract`.
pub static MASK: Icon = Icon::svg(
    "boolean-subtract",
    r##"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><g><path d="M4.25 2.25 L7.75 2.25 C8.855 2.25 9.75 3.145 9.75 4.25 L9.75 6.25 L8 6.25 C7.034 6.25 6.25 7.034 6.25 8 L6.25 9.75 L4.25 9.75 C3.145 9.75 2.25 8.855 2.25 7.75 L2.25 4.25 C2.25 3.145 3.145 2.25 4.25 2.25 Z"/><path d="M11.5 6.25 H11.75 A2 2 0 0 1 13.75 8.25 V8.5"/><path d="M13.75 11 V11.75 A2 2 0 0 1 11.75 13.75 H11"/><path d="M8.5 13.75 H8.25 A2 2 0 0 1 6.25 11.75 V11.5"/></g></svg>"##,
);

/// Every icon ported so far, for the gallery and for the coverage test.
pub static ALL: &[&Icon] = &[
    &SELECT,
    &FRAME,
    &CLOSE,
    &SQUARE,
    &CIRCLE,
    &COMPONENT,
    &INSTANCE,
    &TEXT_LAYER,
    &GROUP,
    &ARTBOARD,
    &MOVE,
    &ALIGN_LEFT,
    &ALIGN_CENTER,
    &ALIGN_RIGHT,
    &DISTRIBUTE_H,
    &MASK,
];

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
