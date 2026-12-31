//! D-31's Effects section: shadow rows with their summaries, the part
//! editor, and the + menu.
//!
//! Split into its own file for the 800-line cap and because the seam is
//! real: everything here reads the resolved shadow layers and writes them
//! back whole through `client::shadow::utility`.

use rune::{El, col, el, row, text};
use ui::c;
use ui::tokens::{Palette, space};

use client::Editor;

use crate::effects::ShadowPart;

/// The + control for the Effects header: a menu, because the artboard's
/// section can grow a drop shadow or an inner one and a bare + would have
/// to guess.
pub(super) fn effects_add(p: Palette) -> El {
    ui::control::icon_cell("fx-add", &ui::icon::ADD, false, p).on_press(
        move |_st: &mut crate::State, tx: &mut rune::Tx| {
            let menu = rune::PopupMenu::new()
                .item(rune::PopupItem::new("drop", "Drop shadow"))
                .item(rune::PopupItem::new("inner", "Inner shadow"));
            tx.popup_menu(
                menu,
                "fx-add",
                |st: &mut crate::State, picked, _| match picked {
                    Some("drop") => st.add_shadow(false),
                    Some("inner") => st.add_shadow(true),
                    _ => {}
                },
            );
        },
    )
}

/// The section body: one row per shadow family that exists, the expanded
/// part editor under whichever row is open. Empty when the node has no
/// effects, so the header stands alone exactly as D-31 draws the resting
/// state.
pub(super) fn effects_group(
    p: Palette,
    editor: &Editor,
    node: crdt::NodeId,
    effect_open: Option<bool>,
) -> Option<El> {
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    let outer = client::shadow::shadows_with(editor, node, doc::Active::light(), &library, &theme);
    let inner =
        client::shadow::inset_shadows_with(editor, node, doc::Active::light(), &library, &theme);
    if outer.is_empty() && inner.is_empty() {
        return None;
    }
    let mut body = col()
        .key("fx-body")
        .w_full()
        .gap(space::S2)
        .px(10.0)
        .pb(10.0);
    if let Some(first) = outer.first() {
        body = body.child(effect_row(p, "Drop shadow", first, false, effect_open));
        if effect_open == Some(false) {
            body = body.child(part_editor(p, first, false));
        }
    }
    if let Some(first) = inner.first() {
        body = body.child(effect_row(p, "Inner shadow", first, true, effect_open));
        if effect_open == Some(true) {
            body = body.child(part_editor(p, first, true));
        }
    }
    Some(body)
}

/// One effect row: the name, the artboard's mono summary, the swatch, the
/// minus. Pressing the row opens its part editor.
fn effect_row(
    p: Palette,
    label: &'static str,
    layer: &client::shadow::Shadow,
    inset: bool,
    effect_open: Option<bool>,
) -> El {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let summary = format!(
        "{} {} {} · {}%",
        layer.offset[0].round() as i32,
        layer.offset[1].round() as i32,
        layer.blur.round() as i32,
        (layer.colour[3] * 100.0).round() as i32,
    );
    let open = effect_open == Some(inset);
    let mut item = row()
        .key(if inset { "fx-inner" } else { "fx-outer" })
        .w_full()
        .h(28.0)
        .center_y()
        .gap(space::S3)
        .px(space::S3)
        .radius(ui::tokens::radius::CONTROL)
        .child(rune::icon(&ui::icon::FORWARD, 9.0).color(c(p.text_faint)))
        .child(
            text(label)
                .font(ui::control::body_style())
                .color(c(p.text))
                .grow(1.0),
        )
        .child(
            text(summary)
                .font(ui::control::mono_label_style())
                .color(c(p.text_faint)),
        )
        .child(
            el().key("fx-sw")
                .size(14.0, 14.0)
                .radius(3.0)
                .fill(rune::Color::srgba_u8(
                    byte(layer.colour[0]),
                    byte(layer.colour[1]),
                    byte(layer.colour[2]),
                    255,
                ))
                .border(1.0, c(p.line))
                .on_press(move |st: &mut crate::State| {
                    st.open_picker(crate::picker::Target::Shadow { inset });
                }),
        )
        .child(
            ui::control::icon_cell(
                if inset { "fx-del-i" } else { "fx-del-o" },
                &ui::icon::REMOVE,
                false,
                p,
            )
            .on_press(move |st: &mut crate::State| st.remove_shadow(inset)),
        )
        .on_press(move |st: &mut crate::State| {
            st.effect_open = if st.effect_open == Some(inset) {
                None
            } else {
                Some(inset)
            };
        });
    if open {
        item = item.fill(c(p.well));
    }
    item
}

/// The part editor: X, Y, Blur, Spread as wells that step on press and
/// scrub on drag, reading the first layer and writing the list back whole.
///
/// **Not the shared `Field` seam yet**: these four edit whichever family's
/// row is open, which the editor-wide focus order cannot express today, so
/// Tab and typed entry stop at the section boundary. Recorded in 0043.
fn part_editor(p: Palette, layer: &client::shadow::Shadow, inset: bool) -> El {
    let cell = |key: &'static str, letters: &'static str, part: ShadowPart, value: f32| {
        row()
            .key(key)
            .grow(1.0)
            .h(24.0)
            .center_y()
            .px(space::S3)
            .gap(space::S3)
            .radius(ui::tokens::radius::CONTROL)
            .fill(c(p.well))
            .child(
                text(letters)
                    .font(ui::control::label_style())
                    .color(c(p.text_faint)),
            )
            .child(
                text(format!("{}", value.round() as i32))
                    .font(ui::control::mono_label_style())
                    .color(c(p.text))
                    .grow(1.0),
            )
            .on_press(move |st: &mut crate::State| {
                st.set_shadow_part(inset, part, value + 1.0);
            })
            .on_drag(
                move |st: &mut crate::State, d: &mut rune::Drag, _tx: &mut rune::Tx| {
                    if d.phase == rune::Phase::Down {
                        d.data = value;
                    }
                    if d.phase == rune::Phase::Move {
                        st.set_shadow_part(inset, part, (d.data + d.dx).round());
                    }
                },
            )
    };
    col()
        .key(if inset { "fx-edit-i" } else { "fx-edit-o" })
        .w_full()
        .gap(space::S2)
        .child(
            row()
                .key("fx-xy")
                .w_full()
                .gap(space::S3)
                .child(cell("fx-x", "X", ShadowPart::X, layer.offset[0]))
                .child(cell("fx-y", "Y", ShadowPart::Y, layer.offset[1])),
        )
        .child(
            row()
                .key("fx-bs")
                .w_full()
                .gap(space::S3)
                .child(cell("fx-b", "Blur", ShadowPart::Blur, layer.blur))
                .child(cell("fx-s", "Spread", ShadowPart::Spread, layer.spread)),
        )
}
