//! Artwork chrome: the ink a mock is drawn in, the plate it sits on, and the
//! labelled frame around it.
//!
//! Split from `chrome.rs` at the 800-line cap, and the seam is a real one:
//! **artwork does not follow the app theme** (`0013-design-conventions.md`),
//! so everything here is the one place a literal colour is correct. The edge
//! still comes from the palette, because an edge is chrome.

use rune::{El, col, el, text};

use crate::c;
use crate::control::body_style;
use crate::tokens::{Palette, radius, space};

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
