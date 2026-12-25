//! What the shell draws.
//!
//! Every component here is `ui`'s and every row comes from `client::tree`, so
//! this file decides layout and nothing else. If it ever decides what a layer
//! *is*, or how one is drawn, that is the fork this crate exists not to be.

use client::tree::{self, Kind};
use rune::{Cx, El, col, row, text};
use ui::c;
use ui::control::{LayerKind, body_style, label_style, layer_row};
use ui::tokens::{Palette, space};

use crate::State;

/// The rail's width, from the design conventions' chrome table.
const RAIL: f32 = 240.0;
const CAPTION_H: f32 = 22.0;

/// `client::tree`'s kind to the one `ui` draws.
///
/// Two enums rather than one shared type because `client` must not depend on a
/// UI crate — the engine has no business knowing what an icon is. The mapping
/// is total, so a new kind on either side fails to compile here rather than
/// rendering as the wrong glyph.
const fn kind(kind: Kind) -> LayerKind {
    match kind {
        Kind::Frame => LayerKind::Frame,
        Kind::Text => LayerKind::Text,
        Kind::Instance => LayerKind::Instance,
    }
}

pub(crate) fn view(s: &State, cx: &mut Cx<State>) -> El {
    // The browser decides, not us. A share link opened in a dark-mode OS should
    // look like the rest of that machine.
    let p = Palette::new(cx.system_dark());

    col()
        .key("shell")
        .w_full()
        .h_full()
        .fill(c(p.canvas))
        .child(caption(s, p))
        .child(
            row()
                .key("stage")
                .w_full()
                .grow(1.0)
                .child(layers(s, p))
                .child(document(s, p)),
        )
}

/// A strip naming what is on screen, so a screenshot is self-describing.
fn caption(s: &State, p: Palette) -> El {
    let count = tree::rows(&s.editor).len();
    row()
        .key("caption")
        .w_full()
        .h(CAPTION_H)
        .center_y()
        .gap(space::S4)
        .px(space::S5)
        .fill(c(p.canvas))
        .child(text("web").font(label_style()).color(c(p.accent)))
        .child(
            text("a real document, in the browser")
                .font(label_style())
                .color(c(p.text)),
        )
        .child(row().key("sp").grow(1.0))
        .child(
            text(format!("{count} layers"))
                .font(body_style())
                .color(c(p.text_faint)),
        )
}

/// The layer tree, from `client::tree` and `ui::control`.
fn layers(s: &State, p: Palette) -> El {
    let mut rail = col()
        .key("rail")
        .w(RAIL)
        .h_full()
        .fill(c(p.panel))
        .py(space::S4);

    for (i, r) in tree::rows(&s.editor).iter().enumerate() {
        rail = rail.child(layer_row(
            &format!("layer-{i}"),
            &r.label,
            r.depth,
            kind(r.kind),
            r.selected,
            p,
        ));
    }
    rail
}

/// Where the canvas goes.
///
/// A plate rather than a GPU draw: `crates/canvas` renders through a Rune
/// compositor, and wiring one here before the shell itself is proven would be
/// two unverified things at once. The next slice is the sync client against a
/// live document; the canvas follows it.
fn document(s: &State, p: Palette) -> El {
    let selected = tree::rows(&s.editor)
        .into_iter()
        .find(|r| r.selected)
        .map_or_else(|| "nothing selected".to_string(), |r| r.label);

    col()
        .key("document")
        .grow(1.0)
        .h_full()
        .center()
        .gap(space::S4)
        .fill(c(p.bg))
        .child(text(selected).font(body_style()).color(c(p.text)))
        .child(
            text("selected layer")
                .font(label_style())
                .color(c(p.text_faint)),
        )
}
