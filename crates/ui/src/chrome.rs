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
    row()
        .key("tab-bar")
        .w_full()
        .h(container::TOPBAR * 0.75)
        .center_y()
        .gap(space::S5)
        .px(space::S5)
        .fill(c(p.bg))
        .child(traffic_lights())
        .children(tabs)
}

/// The left rail: pages, then layers. 240pt, from `container::RAIL`.
#[must_use]
pub fn rail(p: Palette, sections: Vec<El>) -> El {
    col()
        .key("rail")
        .w(container::RAIL)
        .h_full()
        .fill(c(p.panel))
        .children(sections)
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
    let tools: [(&str, &rune::Icon); 5] = [
        ("t-select", &crate::icon::SELECT),
        ("t-move", &crate::icon::MOVE),
        ("t-frame", &crate::icon::FRAME),
        ("t-rect", &crate::icon::SQUARE),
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
                .child(rune::icon(glyph, 16.0).color(c(if on {
                    crate::tokens::fixed::ON_ACCENT
                } else {
                    p.text_dim
                }))),
        );
    }
    dock
}

/// A frame drawn on the canvas — the user's artwork.
///
/// **Artwork does not follow the app theme.** What the designer drew stays as
/// they drew it when the editor switches between light and dark, so these fills
/// are deliberately literal and do not come from the palette.
#[must_use]
pub fn artwork_frame(key: &str, label: &str, w: f32, h: f32, p: Palette, selected: bool) -> El {
    let ink = |r: u8, g: u8, b: u8| rune::Color::srgba_u8(r, g, b, 255);

    let mut card = col()
        .key("art")
        .w(w)
        .h(h)
        .gap(space::S5)
        .padding(space::S7)
        .radius(radius::CARD)
        .fill(ink(0x16, 0x16, 0x18));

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
                .child(text(value).font(ui_style()).color(c(p.text))),
        )
}
