//! What the shell draws.
//!
//! Every component here is `ui`'s and every row comes from `client::tree`, so
//! this file decides layout and nothing else. If it ever decides what a layer
//! *is*, or how one is drawn, that is the fork this crate exists not to be.

use client::tree::{self, Kind};
use rune::{Cx, El, Key, KeyEvent, Tx, col, row, text};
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

/// Rename the selected layer, which is the smallest edit that is unmistakable
/// in another tab.
///
/// `R` appends a mark rather than opening a text field: this slice is about the
/// edit reaching the other browser, and a text field would be a second thing to
/// get wrong at the same time.
pub(crate) fn on_key(s: &mut State, k: &KeyEvent, _: &mut Tx) -> bool {
    let rows = tree::rows(&s.live.editor);
    match &k.key {
        Key::Down | Key::Up => {
            let delta = if matches!(k.key, Key::Down) { 1 } else { -1 };
            let from = rows.iter().find(|r| r.selected).map(|r| r.node);
            if let Some(next) = tree::step(&rows, from, delta) {
                s.live.editor.selection_mut().select(next);
                return true;
            }
            false
        }
        Key::Text(c) if c.eq_ignore_ascii_case("r") => {
            let Some(row) = rows.iter().find(|r| r.selected) else {
                return false;
            };
            let renamed = format!("{} *", row.label);
            s.live.edit(client::Command::Set {
                node: row.node,
                key: tree::NAME.to_string(),
                value: renamed,
            })
        }
        _ => false,
    }
}

/// The room, short enough for a strip.
///
/// `ws://127.0.0.1:8810` is all scheme and loopback; what distinguishes one
/// development room from another is the port, and that is what a reader needs
/// to compare two tabs.
/// The browser normalises `ws://host:port` to a trailing slash, which is noise
/// in a strip whose job is to be read at a glance.
fn room_of(url: &str) -> String {
    let url = url.trim_end_matches('/');
    url.rsplit_once(':')
        .map_or_else(|| url.to_string(), |(_, port)| format!("room :{port}"))
}

/// A strip naming what is on screen, so a screenshot is self-describing.
fn caption(s: &State, p: Palette) -> El {
    let count = tree::rows(&s.live.editor).len();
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
        // Which room this tab is in. Two tabs converging is only evidence if a
        // reader can see they were pointed at the same one.
        .child(
            text(room_of(s.live.url()))
                .font(body_style())
                .color(c(p.text_dim)),
        )
        .child(row().key("sp").grow(1.0))
        .child(
            text("\u{2191}\u{2193} select  \u{b7}  R rename")
                .font(body_style())
                .color(c(p.text_faint)),
        )
        .child(
            text(format!("{count} layers"))
                .font(body_style())
                .color(c(p.text_faint)),
        )
        // The connection, where a person can see it. These are the four states
        // D-53 designs, driven by the real socket rather than a fixture.
        .child(
            text(s.live.status_label())
                .font(label_style())
                .color(c(match s.live.status() {
                    sync::Status::Synced => p.accept,
                    sync::Status::Offline => p.caution,
                    sync::Status::Conflict => p.reject,
                    sync::Status::Syncing => p.text_dim,
                })),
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

    for (i, r) in tree::rows(&s.live.editor).iter().enumerate() {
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
/// two unverified things at once. The sync client is now live against a real
/// socket, so the canvas is the next slice rather than this one.
fn document(s: &State, p: Palette) -> El {
    let selected = tree::rows(&s.live.editor)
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

#[cfg(test)]
mod tests {
    use super::room_of;

    #[test]
    fn a_room_is_named_by_its_port() {
        assert_eq!(room_of("ws://127.0.0.1:8810/"), "room :8810");
        assert_eq!(room_of("ws://127.0.0.1:9000"), "room :9000");
    }

    #[test]
    fn something_with_no_port_is_shown_as_it_is() {
        assert_eq!(room_of("loopback"), "loopback");
    }
}
