//! The editor shell: tab bar, rail, canvas, inspector, toolbar dock.
//!
//! Every editor screen in `docs/specs/0013-v1-screens.md` is this shell plus one
//! difference, so the shell is built once and the screens configure it. Widths
//! come from the `container` tokens, not from numbers typed here.
//!
//! Like everything in this crate these **draw and do not decide** — what is
//! selected, which panel is open and what the canvas holds are all the caller's.

use rune::{El, col, el, row, text};

use crate::control::{body_style, label_style, ui_style};
use crate::tokens::{Palette, container, radius, space};
use crate::{c, clear};

/// The macOS traffic lights. Decorative here: the real ones are the window's.
#[must_use]
pub fn traffic_lights() -> El {
    let dot = |k: &str, rgb: (u8, u8, u8)| {
        el().key(k)
            .size(12.0, 12.0)
            .radius(6.0)
            .fill(rune::Color::srgba_u8(rgb.0, rgb.1, rgb.2, 255))
    };
    row()
        .key("traffic")
        .gap(space::S4)
        .center_y()
        .child(dot("close", (255, 95, 87)))
        .child(dot("min", (255, 189, 46)))
        .child(dot("max", (40, 200, 64)))
}

/// A document tab. `active` is the caller's state.
#[must_use]
pub fn tab(key: &str, label: &str, active: bool, p: Palette) -> El {
    let fg = if active { p.text } else { p.text_faint };
    row()
        .key(key)
        .center_y()
        .gap(space::S3)
        .h(28.0)
        .px(space::S4)
        .radius(radius::CONTROL)
        .fill(if active { c(p.raised) } else { clear() })
        .child(rune::icon(&crate::icon::FRAME, 14.0).color(c(fg)))
        .child(text(label).font(body_style()).color(c(fg)))
}

/// The window's top strip: traffic lights, then open documents.
#[must_use]
pub fn tab_bar(p: Palette, tabs: Vec<El>) -> El {
    bar(p, tabs, true)
}

/// The same bar for a **real window**, which already has real buttons.
///
/// The artboards draw traffic lights inside the tab bar because an artboard
/// depicts a whole window — it has no title bar of its own to borrow. A live
/// screen does: macOS draws the real three at (7, 6), and drawing ours as well
/// put **two sets on screen**, one under the other. The gallery keeps the
/// drawn ones so it still matches what was designed; the app does not.
#[must_use]
pub fn window_tab_bar(p: Palette, tabs: Vec<El>) -> El {
    bar(p, tabs, false)
}

fn bar(p: Palette, tabs: Vec<El>, lights: bool) -> El {
    let mut b = row()
        .key("tab-bar")
        .w_full()
        .h(container::TOPBAR * 0.75)
        .center_y()
        .gap(space::S5)
        .px(space::S5)
        .fill(c(p.bg));
    if lights {
        b = b.child(traffic_lights());
    } else {
        // The real buttons sit over this space, so it is reserved rather than
        // reclaimed — without it the first tab slides under them.
        b = b.child(el().key("tl-inset").size(60.0, 12.0));
    }
    b.children(tabs)
}

/// The left rail: pages, then layers. 240pt, from `container::RAIL`.
#[must_use]
pub fn rail(p: Palette, sections: Vec<El>) -> El {
    // Ported from the artboard, which gives the rail a right edge, its own
    // padding and a 2px rhythm between rows. Without them every row sat flush
    // against the window edge and the panel had no boundary at all.
    col()
        .key("rail")
        .w(container::RAIL)
        .h_full()
        .fill(c(p.panel))
        // The artboard's right edge is drawn by the caller as a 1px divider:
        // Rune has a uniform `border` and no per-side one, and a box border
        // would draw three edges nobody asked for.
        .pt(space::S4)
        .pb(10.0)
        .px(space::S4)
        .gap(space::S1)
        .children(sections)
}

/// The rail, with a foot that is pinned rather than laid out after the rest.
///
/// # Why this is not [`rail`] with a spacer in it
///
/// It was, and the foot fell off the bottom of the window. A spacer only
/// pushes the account block down while the column fits; the moment anything
/// makes the body taller than the viewport — a long file list beside it, a
/// short window, twenty projects — the column grows past the window edge and
/// takes signing out with it, silently, because an overflowing flex column
/// draws exactly as if nothing were wrong.
///
/// So the two regions are separated structurally. `body` is the only thing
/// that may shrink (`min_h(0.0)`) and the only thing that scrolls; `foot` is
/// laid out after it at its natural height and therefore always on screen.
/// `container::RAIL_DOCK` is what the foot needs, and the window's minimum
/// height is built from it so the body can never be squeezed to nothing.
#[must_use]
pub fn rail_docked(p: Palette, sections: Vec<El>, foot: Vec<El>) -> El {
    col()
        .key("rail")
        .w(container::RAIL)
        .h_full()
        .min_h(0.0)
        .fill(c(p.panel))
        .pt(space::S4)
        .pb(10.0)
        .px(space::S4)
        .child(
            col()
                .key("rail-body")
                .w_full()
                .grow(1.0)
                // Both are required. Without `min_h` the column is sized to
                // its content and `scroll` has nothing to clip against, which
                // is the bug this function exists to make unrepresentable.
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                // One child, not `children(sections)`: a Rune scroll
                // viewport is a box around a single content element, and a
                // viewport with four siblings in it took the gesture and
                // moved nothing.
                .child(
                    col()
                        .key("rail-stack")
                        .w_full()
                        .gap(space::S1)
                        .children(sections),
                ),
        )
        .child(
            col()
                .key("rail-foot")
                .w_full()
                .gap(space::S1)
                .children(foot),
        )
}

/// The right inspector. 264pt, from `container::INSPECTOR`.
#[must_use]
pub fn inspector(p: Palette, sections: Vec<El>) -> El {
    col()
        .key("inspector")
        .w(container::INSPECTOR)
        .h_full()
        .fill(c(p.panel))
        .children(sections)
}

/// A collapsible heading inside a panel. Uppercase, tracked, faint — the
/// vocabulary F-5 sets for panel chrome.
#[must_use]
pub fn section_header(key: &str, title: &str, p: Palette) -> El {
    row()
        .key(key)
        .w_full()
        .h(28.0)
        .center_y()
        .px(space::S5)
        .child(text(title).font(label_style()).color(c(p.text_faint)))
}

/// The floating tool dock. One row of icon buttons over the canvas.
#[must_use]
pub fn toolbar(p: Palette, active: usize) -> El {
    let tools: [(&str, &rune::Icon); 6] = [
        ("t-select", &crate::icon::SELECT),
        ("t-pan", &crate::icon::PAN),
        ("t-frame", &crate::icon::FRAME),
        ("t-rect", &crate::icon::SQUARE),
        ("t-text", &crate::icon::TYPE),
        ("t-ellipse", &crate::icon::CIRCLE),
    ];

    let mut dock = row()
        .key("toolbar")
        .center_y()
        .gap(space::S2)
        .h(40.0)
        .px(space::S3)
        .radius(radius::PILL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong));

    for (i, (key, glyph)) in tools.into_iter().enumerate() {
        let on = i == active;
        dock = dock.child(
            row()
                .key(key)
                .center()
                .size(30.0, 30.0)
                .radius(radius::CONTROL)
                .fill(if on { c(p.accent) } else { clear() })
                .child(rune::icon(glyph, 16.0).color(c(if on { p.on_accent } else { p.text_dim }))),
        );
    }
    dock
}

/// The ink the user's artwork is drawn in.
///
/// Literal, not a token: artwork does not follow the app theme (D-022). What
/// the designer drew stays as they drew it when the editor flips.
#[must_use]
pub fn artwork_ink() -> rune::Color {
    rune::Color::srgba_u8(0x16, 0x16, 0x18, 255)
}

/// A plate of artwork ink carrying the hairline that keeps it visible.
///
/// [`artwork_ink`] is `#161618`, which on the dark canvas is within a shade of
/// the ground — an unbordered plate has no edge there, and the page reads as
/// loose bars floating on nothing. D-64 and D-65 shipped exactly that until
/// they were looked at in both themes. The fill is literal because artwork
/// does not flip; the *edge* comes from the palette because it is chrome.
///
/// Size it at the call site; it is a `col`, so children stack.
#[must_use]
pub fn artwork_plate(key: &str, p: Palette) -> El {
    col()
        .key(key)
        .radius(radius::CARD)
        .fill(artwork_ink())
        .border(1.0, c(p.line_strong))
}

/// A frame drawn on the canvas — the user's artwork.
///
/// **Artwork does not follow the app theme.** What the designer drew stays as
/// they drew it when the editor switches between light and dark, so these fills
/// are deliberately literal and do not come from the palette.
///
/// The *edge* is the exception, and it is not decoration. The artwork ink is
/// `#161618`, which on the dark canvas is all but the canvas colour — without a
/// hairline the frame has no boundary and the user's page reads as loose bars
/// floating on nothing. The edge is chrome, so it comes from the palette and
/// flips with the theme; everything inside it does not.
#[must_use]
pub fn artwork_frame(key: &str, label: &str, w: f32, h: f32, p: Palette, selected: bool) -> El {
    let ink = |r: u8, g: u8, b: u8| rune::Color::srgba_u8(r, g, b, 255);

    let mut card = artwork_plate("art", p)
        .w(w)
        .h(h)
        .gap(space::S5)
        .padding(space::S7);

    for (bar_w, bar_h, shade) in [
        (w * 0.45, 14.0, (0x2E, 0x2E, 0x33)),
        (w * 0.70, 8.0, (0x23, 0x23, 0x27)),
        (w * 0.60, 8.0, (0x23, 0x23, 0x27)),
    ] {
        card = card.child(
            el().key("bar")
                .size(bar_w, bar_h)
                .radius(3.0)
                .fill(ink(shade.0, shade.1, shade.2)),
        );
    }
    card = card.child(
        el().key("cta")
            .size(w * 0.5, 28.0)
            .radius(radius::CONTROL)
            .fill(ink(0x1C, 0x3A, 0x66)),
    );

    let mut wrap = col()
        .key(key)
        .gap(space::S2)
        .child(text(label).font(body_style()).color(c(p.text_faint)))
        .child(card);

    if selected {
        wrap = wrap.border(1.0, c(crate::tokens::fixed::SELECT));
    }
    wrap
}

/// One `Label  value` pair in the inspector. Figma's vocabulary, never
/// Tailwind's (D-022) — a designer reads `16`, not `p-4`.
#[must_use]
pub fn field_row(key: &str, label: &str, value: &str, p: Palette) -> El {
    focusable_row(key, label, value, false, p)
}

/// The same row, told whether the inspector's focus is on it.
///
/// Separate from [`field_row`] rather than a new parameter because 63 designed
/// screens call that one and none of them have a focus to pass. The focused
/// state is an accent ring on the value well — the control is still the same
/// control, which is the point.
#[must_use]
pub fn focusable_row(key: &str, label: &str, value: &str, focused: bool, p: Palette) -> El {
    row()
        .key(key)
        .w_full()
        .center_y()
        .gap(space::S4)
        .h(26.0)
        .child(
            text(label)
                .font(body_style())
                .color(c(p.text_faint))
                .w(52.0),
        )
        .child(
            row()
                .key("v")
                .center_y()
                .grow(1.0)
                .h(24.0)
                .px(space::S3)
                .radius(radius::CONTROL)
                .fill(c(p.well))
                .border(1.0, if focused { c(p.accent) } else { crate::clear() })
                .child(text(value).font(ui_style()).color(c(p.text))),
        )
}
