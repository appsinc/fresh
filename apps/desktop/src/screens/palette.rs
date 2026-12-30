//! D-54 — the command palette, copied from the Paper artboard.
//!
//! One card near the top of the window, three sections — ACTIONS,
//! COMPONENTS, FRAMES — a 3px accent bar on the lit row, and a footer that
//! says what the keys do and how many rows matched. The rows come from the
//! same tables the menus and the library hold; Enter runs the lit one.

use rune::{El, Tx, col, el, icon, row, text};
use ui::c;
use ui::control::{caps_style, micro_mono_style};
use ui::tokens::{Palette, radius, space, text as size};

/// Everything a drawn row needs to know about itself.
struct RowBits {
    index: usize,
    lit: bool,
}

/// The overlay, or nothing while the palette is closed.
#[must_use]
pub(crate) fn overlay(s: &crate::State, p: Palette) -> Option<El> {
    if !s.palette_open {
        return None;
    }
    // The lit row answers the query; with nothing typed Enter dismisses,
    // and a highlight would promise otherwise.
    let armed = !s.palette_field.text.trim().is_empty();
    let commands = s.palette_commands();
    let components = s.palette_components();
    let frames = s.palette_frames();
    let total = commands.len() + components.len() + frames.len();

    let mut list = col().key("items").w_full();
    let mut index = 0usize;
    if !commands.is_empty() {
        list = list.child(section("sec-a", "ACTIONS", p));
        for command in commands {
            let bits = RowBits {
                index,
                lit: armed && index == s.palette_index.min(total.saturating_sub(1)),
            };
            list = list.child(
                action_row(&bits, command, p).on_press(move |st: &mut crate::State, tx: &mut Tx| {
                    st.run_palette_hit(&crate::palette::PaletteHit::Command(command), tx);
                }),
            );
            index += 1;
        }
    }
    if !components.is_empty() {
        list = list.child(section("sec-c", "COMPONENTS", p));
        for (name, variants) in components {
            let bits = RowBits {
                index,
                lit: armed && index == s.palette_index.min(total.saturating_sub(1)),
            };
            let run = name.clone();
            list = list.child(
                component_row(&bits, &name, variants, p).on_press(
                    move |st: &mut crate::State, tx: &mut Tx| {
                        st.run_palette_hit(&crate::palette::PaletteHit::Component(run.clone()), tx);
                    },
                ),
            );
            index += 1;
        }
    }
    if !frames.is_empty() {
        list = list.child(section("sec-f", "FRAMES", p));
        for (node, label, path) in frames {
            let bits = RowBits {
                index,
                lit: armed && index == s.palette_index.min(total.saturating_sub(1)),
            };
            list = list.child(frame_row(&bits, &label, &path, p).on_press(
                move |st: &mut crate::State, tx: &mut Tx| {
                    st.run_palette_hit(&crate::palette::PaletteHit::Frame(node), tx);
                },
            ));
            index += 1;
        }
    }

    let card = col()
        .key("pal")
        .w(640.0)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .clip_rounded(radius::MODAL)
        .on_press(|_st: &mut crate::State| {})
        .child(
            row()
                .key("q")
                .w_full()
                .h(52.0)
                .center_y()
                .px(space::S6)
                .gap(11.0)
                .child(icon(&ui::icon::SEARCH, 15.0).color(c(p.text_faint)))
                // Bare text on the card, as the artboard draws the query —
                // the card itself is the field's box.
                .child(
                    row()
                        .key("palette-shell")
                        .grow(1.0)
                        .center_y()
                        .child(
                            ui::control::input(&s.palette_field, "Type a command\u{2026}", p)
                                .font(query_style())
                                .grow(1.0)
                                .on_edit(|st: &mut crate::State| &mut st.palette_field)
                                .on_submit(|st: &mut crate::State, tx: &mut Tx| {
                                    st.run_palette_first(tx);
                                }),
                        ),
                ),
        )
        .child(el().key("r").w_full().h(1.0).fill(c(p.line)))
        // The card must not outgrow the window: past this the list scrolls,
        // and the footer's count says what a scroll would reach.
        .child(
            col()
                .key("list-clip")
                .w_full()
                .max_h(560.0)
                .scroll(rune::ScrollSpec::default())
                .child(list),
        )
        .child(el().key("r2").w_full().h(1.0).fill(c(p.line)).mt(space::S3))
        .child(footer(total, p));

    Some(
        col()
            .key("palette-overlay")
            .w_full()
            .h_full()
            .pt(140.0)
            .fill(rune::Color::srgba_u8(0, 0, 0, 153))
            .on_press(|st: &mut crate::State| st.close_palette())
            .child(row().key("center").w_full().center().child(card))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
    )
}

/// A 24-high caps section header.
fn section(key: &'static str, label: &'static str, p: Palette) -> El {
    row()
        .key(key)
        .w_full()
        .h(24.0)
        .center_y()
        .pl(space::S6)
        .child(text(label).font(caps_style()).color(c(p.text_faint)))
}

/// The shared shell of every result row: the lit bar, an icon cell, then
/// whatever the section puts after it.
fn row_shell(bits: &RowBits, p: Palette) -> El {
    let mut r = row()
        .key(format!("i{}", bits.index))
        .w_full()
        .h(34.0)
        .center_y()
        .gap(10.0)
        .pr(space::S6);
    if bits.lit {
        r = r.fill(c(p.well));
    }
    r.child(
        el().key("bar")
            .w(3.0)
            .h(34.0)
            .fill(if bits.lit { c(p.accent) } else { ui::clear() }),
    )
}

/// One ACTIONS row: star, label, what it does, its chord.
fn action_row(bits: &RowBits, command: crate::palette::PaletteCommand, p: Palette) -> El {
    let mut r = row_shell(bits, p)
        .child(
            row()
                .key("ic")
                .w(13.0)
                .center_y()
                .child(icon(&ui::icon::ACTION, 13.0).color(c(p.text_dim))),
        )
        .child(
            text(command.label().to_owned())
                .font(row_label_style())
                .color(c(p.text)),
        )
        .child(el().key("sp").grow(1.0));
    let chord = command.hint();
    if !chord.is_empty() {
        r = r.child(
            row()
                .key("kbd")
                .center()
                .h(17.0)
                .px(5.0)
                .radius(3.0)
                .fill(c(p.well))
                .child(text(chord).font(micro_mono_style()).color(c(p.text_dim))),
        );
    }
    r
}

/// One COMPONENTS row: the mini plate, the name, the variant count.
fn component_row(bits: &RowBits, name: &str, variants: usize, p: Palette) -> El {
    let plural = if variants == 1 { "variant" } else { "variants" };
    row_shell(bits, p)
        .child(row().key("ic").w(13.0))
        .child(
            col()
                .key("thumb")
                .size(22.0, 16.0)
                .padding(2.0)
                .gap(2.0)
                .radius(2.0)
                .fill(c(p.canvas))
                .border(1.0, c(p.line_strong))
                .child(
                    el().key("t")
                        .size(10.0, 2.0)
                        .radius(1.0)
                        .fill(rune::Color::srgba_u8(255, 255, 255, 46)),
                )
                .child(el().key("b").size(16.0, 5.0).radius(1.0).fill(c(p.accent))),
        )
        .child(
            text(name.to_owned())
                .font(row_label_style())
                .color(c(p.text)),
        )
        .child(
            text(format!("{variants} {plural} \u{b7} this file"))
                .font(micro_style_regular())
                .color(c(p.text_faint))
                .grow(1.0)
                .clip_soft(0.0),
        )
}

/// One FRAMES row: the frame glyph, the name, where it lives.
fn frame_row(bits: &RowBits, label: &str, path: &str, p: Palette) -> El {
    row_shell(bits, p)
        .child(
            row()
                .key("ic")
                .w(13.0)
                .center_y()
                .child(icon(&ui::icon::FRAME, 13.0).color(c(p.text_dim))),
        )
        .child(
            text(label.to_owned())
                .font(row_label_style())
                .color(c(p.text)),
        )
        .child(
            text(path.to_owned())
                .font(micro_style_regular())
                .color(c(p.text_faint))
                .grow(1.0)
                .clip_soft(0.0),
        )
}

/// What the keys do, and how many rows matched.
fn footer(total: usize, p: Palette) -> El {
    row()
        .key("foot")
        .w_full()
        .h(34.0)
        .center_y()
        .px(space::S6)
        .gap(space::S6)
        .child(
            text("\u{2191}\u{2193} navigate")
                .font(micro_style_regular())
                .color(c(p.text_faint)),
        )
        .child(
            text("\u{21b5} open")
                .font(micro_style_regular())
                .color(c(p.text_faint)),
        )
        .child(
            text("esc close")
                .font(micro_style_regular())
                .color(c(p.text_faint))
                .grow(1.0),
        )
        .child(
            text(format!(
                "{total} {}",
                if total == 1 { "result" } else { "results" }
            ))
            .font(micro_mono_style())
            .color(c(p.text_faint)),
        )
}

/// Micro text at regular weight — the artboard's hint weight, where the
/// kit's `micro_style` is the semibold avatars use.
fn micro_style_regular() -> rune::TextStyle {
    rune::TextStyle::new(size::MICRO, 400.0).lh(ui::tokens::leading::MICRO)
}

/// The query at the artboard's weight: heading size, regular.
fn query_style() -> rune::TextStyle {
    rune::TextStyle::new(size::HEADING, 400.0).lh(ui::tokens::leading::HEADING)
}

/// A result row's label: ui size, regular — the artboard sets no weight.
fn row_label_style() -> rune::TextStyle {
    rune::TextStyle::new(size::UI, 400.0).lh(ui::tokens::leading::UI)
}
