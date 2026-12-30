//! D-54 — the command palette overlay, drawn from state.
//!
//! The static twin is `commands::command_palette`; this one is live: a real
//! query field, rows from the same table the menus print, Enter runs the
//! lit row and Escape puts it away.

use rune::{El, Tx, col, el, row, text};
use ui::c;
use ui::control::{body_style, label_style};
use ui::tokens::{Palette, radius, space};

/// The overlay, or nothing while the palette is closed.
#[must_use]
pub(crate) fn overlay(s: &crate::State, p: Palette) -> Option<El> {
    if !s.palette_open {
        return None;
    }
    let mut list = col().key("items").w_full();
    // The lit row is the one Enter runs, so nothing is lit while the query
    // is empty — Enter is a dismissal then, and a highlight would promise
    // otherwise.
    let armed = !s.palette_field.text.trim().is_empty();
    for (index, command) in s.palette_commands().into_iter().enumerate() {
        let lit = armed && index == 0;
        list = list.child(
            row()
                .key(format!("i{index}"))
                .w_full()
                .h(32.0)
                .center_y()
                .gap(space::S4)
                .px(space::S5)
                .fill(if lit { c(p.accent) } else { ui::clear() })
                .child(text(command.label()).font(body_style()).color(c(if lit {
                    p.on_accent
                } else {
                    p.text
                })))
                .child(row().key("s").grow(1.0))
                .child(text(command.hint()).font(label_style()).color(c(if lit {
                    p.on_accent
                } else {
                    p.text_faint
                })))
                .on_press(move |st: &mut crate::State, tx: &mut Tx| {
                    st.run_palette(command, tx);
                }),
        );
    }

    let card =
        col()
            .key("pal")
            .w(440.0)
            .radius(radius::MODAL)
            .fill(c(p.raised))
            .border(1.0, c(p.line_strong))
            .child(
                row().key("q").w_full().px(space::S3).py(space::S2).child(
                    ui::control::field_shell(
                        "palette-shell",
                        p,
                        ui::control::input(&s.palette_field, "Type a command\u{2026}", p)
                            .on_edit(|st: &mut crate::State| &mut st.palette_field)
                            .on_submit(|st: &mut crate::State, tx: &mut Tx| {
                                st.run_palette_first(tx);
                            }),
                    ),
                ),
            )
            .child(el().key("r").w_full().h(1.0).fill(c(p.line)))
            .child(list);

    Some(
        col()
            .key("palette-overlay")
            .w_full()
            .h_full()
            .center()
            // A press on the scrim is a dismissal, the way every overlay
            // reads one.
            .on_press(|st: &mut crate::State| st.close_palette())
            .child(card)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
    )
}
