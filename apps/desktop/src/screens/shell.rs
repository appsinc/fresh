//! The two frames the overlay screens are drawn in.
//!
//! `editor_with` and `modal` are shared by the collaboration and the
//! command screens, so they live here rather than in whichever module
//! happened to need them first.

use rune::{El, col, row, text};
use ui::c;
use ui::chrome::{TabKind, tab, tab_bar};
use ui::control::title_style;
use ui::tokens::{Palette, radius, space};

use super::editor::{canvas, right_inspector, status_bar};
use super::rail::left_rail;

/// The editor, with an overlay laid over it and a status line of its own.
pub(super) fn editor_with(p: Palette, key: &'static str, overlay: Option<El>, status: &str) -> El {
    let mut s = col()
        .key(key)
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(tab_bar(
            p,
            vec![tab("t", "Checkout flow", TabKind::File, true, p)],
        ))
        .child(
            row()
                .key("b")
                .w_full()
                .grow(1.0)
                .child(left_rail(
                    p,
                    &client::tree::rows(&crate::document::seeded()),
                    &std::collections::HashSet::new(),
                    &std::collections::HashSet::new(),
                    "Checkout flow",
                ))
                .child(canvas(p, true))
                .child(right_inspector(p, Some("Button · Primary"))),
        )
        .child(status_bar(p, status));
    if let Some(o) = overlay {
        s = s.child(o);
    }
    s
}

/// A centred modal card on a dimmed ground.
pub(super) fn modal(p: Palette, key: &'static str, title: &'static str, rows_: Vec<El>) -> El {
    let card = col()
        .key("card")
        .w(440.0)
        .gap(space::S5)
        .padding(space::S7)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .child(text(title).font(title_style()).color(c(p.text)))
        .children(rows_);
    col()
        .key(key)
        .w_full()
        .h_full()
        .center()
        .fill(c(p.canvas))
        .child(card)
}
