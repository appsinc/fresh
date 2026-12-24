//! D-54 … D-60 — command palette, quick insert, export, context
//! menus, toasts and the shortcut sheet: the surfaces you summon.

use rune::{El, col, el, row, text};
use ui::chrome::section_header;
use ui::control::{Emphasis, body_style, button, field, label_style, ui_style};
use ui::tokens::{Color, Palette, fixed, radius, space};
use ui::{c, clear};

use super::shell::{editor_with, modal};

fn palette_overlay(
    p: Palette,
    key: &'static str,
    placeholder: &'static str,
    items: &[(&'static str, &'static str)],
) -> El {
    let mut list = col().key("items").w_full();
    for (i, (name, hint)) in items.iter().enumerate() {
        list = list.child(
            row()
                .key(Box::leak(format!("i{i}").into_boxed_str()))
                .w_full()
                .h(32.0)
                .center_y()
                .gap(space::S4)
                .px(space::S5)
                .fill(if i == 0 { c(p.accent) } else { clear() })
                .child(text(*name).font(body_style()).color(c(if i == 0 {
                    fixed::ON_ACCENT
                } else {
                    p.text
                })))
                .child(row().key("s").grow(1.0))
                .child(text(*hint).font(label_style()).color(c(if i == 0 {
                    fixed::ON_ACCENT
                } else {
                    p.text_faint
                }))),
        );
    }
    let card = col()
        .key("pal")
        .w(440.0)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .child(
            row()
                .key("q")
                .w_full()
                .h(40.0)
                .center_y()
                .px(space::S5)
                .child(text(placeholder).font(ui_style()).color(c(p.text_faint))),
        )
        .child(el().key("r").w_full().h(1.0).fill(c(p.line)))
        .child(list);
    col()
        .key(key)
        .w_full()
        .h_full()
        .center()
        .fill(c(p.canvas))
        .child(card)
}

/// **D-54** — the command palette. No "ask the agent" row: there is no in-app
/// chat (D-024).
pub(super) fn command_palette(p: Palette) -> El {
    palette_overlay(
        p,
        "d54",
        "Type a command…",
        &[
            ("Convert to auto layout", "⇧⌘A"),
            ("Export selection", "⇧⌘E"),
            ("Copy as JSX", "⌘J"),
            ("Toggle focus mode", "⇧⌘\\"),
            ("Go to frame…", "⌘P"),
        ],
    )
}

/// **D-55** — quick insert.
pub(super) fn quick_insert(p: Palette) -> El {
    palette_overlay(
        p,
        "d55",
        "Insert…",
        &[
            ("Button · Primary", "Component"),
            ("Field · Text", "Component"),
            ("Card", "Component"),
            ("Frame", "F"),
            ("Text", "T"),
        ],
    )
}

/// **D-56** — the export dialog.
pub(super) fn export_dialog(p: Palette) -> El {
    modal(
        p,
        "d56",
        "Export",
        vec![
            row()
                .key("r1")
                .w_full()
                .gap(space::S3)
                .child(field("sc", "2x", "", false, p))
                .child(field("fm", "PNG", "", false, p)),
            section_header("wh", "INCLUDES", p),
            text("3 frames · Desktop, Mobile, Receipt")
                .font(body_style())
                .color(c(p.text_dim)),
            row()
                .key("ft")
                .w_full()
                .gap(space::S3)
                .child(button("cx", "Cancel", Emphasis::Ghost, p))
                .child(button("ex", "Export 3 frames", Emphasis::Primary, p)),
        ],
    )
}

fn context_menu(p: Palette, key: &'static str, items: &[(&'static str, &'static str)]) -> El {
    let mut m = col()
        .key("menu")
        .w(220.0)
        .padding(space::S2)
        .radius(radius::CARD)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong));
    for (i, (l, k)) in items.iter().enumerate() {
        let first = i == 0;
        m = m.child(
            row()
                .key(Box::leak(format!("m{i}").into_boxed_str()))
                .w_full()
                .h(26.0)
                .center_y()
                .gap(space::S4)
                .px(space::S4)
                .radius(radius::CONTROL)
                .fill(if first { c(p.accent) } else { clear() })
                .child(text(*l).font(body_style()).color(c(if first {
                    fixed::ON_ACCENT
                } else {
                    p.text
                })))
                .child(row().key("s").grow(1.0))
                .child(text(*k).font(label_style()).color(c(if first {
                    fixed::ON_ACCENT
                } else {
                    p.text_faint
                }))),
        );
    }
    editor_with(
        p,
        key,
        Some(row().key("mw").w_full().center().child(m)),
        "Context menu",
    )
}

/// **D-57** — canvas context menu. No paste-from-Figma: D-037 dropped it.
pub(super) fn context_canvas(p: Palette) -> El {
    context_menu(
        p,
        "d57",
        &[
            ("Paste here", "⌘V"),
            ("Add frame", "F"),
            ("Add text", "T"),
            ("Zoom to fit", "⇧1"),
            ("Show pixel grid", ""),
        ],
    )
}

/// **D-58** — layer context menu.
pub(super) fn context_layer(p: Palette) -> El {
    context_menu(
        p,
        "d58",
        &[
            ("Copy as ▸", "JSX"),
            ("Duplicate", "⌘D"),
            ("Rename", "⌘R"),
            ("Lock", "⇧⌘L"),
            ("Delete", "⌫"),
        ],
    )
}

/// **D-59** — toasts. The error says what to do, and never mentions git.
pub(super) fn toasts(p: Palette) -> El {
    let toast = |k: &'static str, dot: Color, t: &'static str, b: &'static str| {
        row()
            .key(k)
            .w(320.0)
            .gap(space::S4)
            .padding(space::S5)
            .radius(radius::CARD)
            .fill(c(p.raised))
            .border(1.0, c(p.line_strong))
            .child(el().key("d").size(8.0, 8.0).radius(4.0).fill(c(dot)))
            .child(
                col()
                    .key("t")
                    .gap(1.0)
                    .child(text(t).font(ui_style()).color(c(p.text)))
                    .child(text(b).font(label_style()).color(c(p.text_faint))),
            )
    };
    let stack = col()
        .key("ts")
        .gap(space::S4)
        .child(toast(
            "t1",
            p.accept,
            "Exported 3 frames",
            "Saved to Downloads",
        ))
        .child(toast(
            "t2",
            p.accent,
            "Copied as JSX",
            "12 lines on the clipboard",
        ))
        .child(toast(
            "t3",
            p.reject,
            "Couldn't sync changes",
            "Another editor saved first. Reload, then try again.",
        ));
    editor_with(
        p,
        "d59",
        Some(row().key("tw").w_full().center().child(stack)),
        "3 notifications",
    )
}

/// **D-60** — the shortcut sheet. Export & share, never Agent & Git (D-024).
pub(super) fn shortcuts(p: Palette) -> El {
    let key_row = |k: &'static str, l: &'static str, s: &'static str| {
        row()
            .key(k)
            .w_full()
            .h(24.0)
            .center_y()
            .child(text(l).font(body_style()).color(c(p.text_dim)))
            .child(row().key("sp").grow(1.0))
            .child(text(s).font(label_style()).color(c(p.text_faint)))
    };
    modal(
        p,
        "d60",
        "Keyboard shortcuts",
        vec![
            section_header("g1", "TOOLS", p),
            key_row("k1", "Move", "V"),
            key_row("k2", "Frame", "F"),
            key_row("k3", "Text", "T"),
            section_header("g2", "EXPORT & SHARE", p),
            key_row("k4", "Export", "⇧⌘E"),
            key_row("k5", "Copy as JSX", "⌘J"),
            key_row("k6", "Copy link", "⇧⌘C"),
            text("Shortcuts match Figma where they exist. Copy as JSX is ours.")
                .font(label_style())
                .color(c(p.text_faint)),
        ],
    )
}
