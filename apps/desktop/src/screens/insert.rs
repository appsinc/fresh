//! D-55 — quick insert: the component browser, copied from the artboard.
//!
//! A panel anchored by the left rail rather than a centred modal: a search
//! header with the ⇧I hint, a scope control, a wrapping grid of component
//! cards with variant counts, and a footer that counts the library. The
//! lit card carries the accent border; Enter inserts it.

use rune::{El, Tx, col, el, icon, row, text};
use ui::c;
use ui::control::{body_style, micro_mono_style, tab_label_style};
use ui::tokens::{Palette, leading, radius, space, text as size};

/// The overlay, or nothing while the browser is closed.
#[must_use]
pub(crate) fn overlay(s: &crate::State, p: Palette) -> Option<El> {
    if !s.insert_open {
        return None;
    }
    let armed = !s.palette_field.text.trim().is_empty();
    let items = s.insert_items();
    let count = items.len();

    let mut grid = row()
        .key("grid")
        .w_full()
        .flex_wrap()
        .gap(14.0)
        .padding(space::S6);
    for (index, (name, variants)) in items.into_iter().enumerate() {
        let lit = armed && index == s.palette_index.min(count.saturating_sub(1));
        let run = name.clone();
        grid = grid.child(
            card(index, &name, variants, lit, p)
                .on_press(move |st: &mut crate::State| st.run_insert(&run)),
        );
    }

    let plural = if count == 1 {
        "component"
    } else {
        "components"
    };
    let panel = col()
        .key("insert-panel")
        .w(520.0)
        .radius(radius::MODAL)
        .fill(c(p.panel))
        .border(1.0, c(p.line_strong))
        .clip_rounded(radius::MODAL)
        .on_press(|_st: &mut crate::State| {})
        .child(
            row()
                .key("q")
                .w_full()
                .h(48.0)
                .center_y()
                .px(space::S6)
                .gap(10.0)
                .child(icon(&ui::icon::SEARCH, 14.0).color(c(p.text_faint)))
                .child(
                    ui::control::field_shell(
                        "palette-shell",
                        p,
                        ui::control::input(&s.palette_field, "Search components", p)
                            .on_edit(|st: &mut crate::State| &mut st.palette_field)
                            .on_submit(|st: &mut crate::State, _tx: &mut Tx| {
                                match st.insert_enter_target() {
                                    Some(name) => st.run_insert(&name),
                                    None => st.close_insert(),
                                }
                            }),
                    )
                    .grow(1.0),
                )
                .child(
                    text("\u{21e7}I")
                        .font(micro_mono_style())
                        .color(c(p.text_faint)),
                ),
        )
        .child(scopes(p))
        .child(el().key("r").w_full().h(1.0).fill(c(p.line)))
        .child(grid)
        .child(el().key("r2").w_full().h(1.0).fill(c(p.line)))
        .child(
            row()
                .key("foot")
                .w_full()
                .h(40.0)
                .center_y()
                .px(space::S6)
                .gap(space::S4)
                .child(
                    el().key("dot")
                        .size(6.0, 6.0)
                        .radius(radius::PILL)
                        .fill(c(p.accept)),
                )
                .child(
                    text(format!("{count} {plural} \u{b7} this file"))
                        .font(micro_regular())
                        .color(c(p.text_faint))
                        .grow(1.0),
                )
                .child(
                    text("\u{21b5} insert")
                        .font(micro_regular())
                        .color(c(p.text_faint)),
                ),
        );

    // Anchored where the artboard anchors it: past the rail, under the top
    // bar, rather than centred — insert is a tool at hand, not an event.
    Some(
        col()
            .key("insert-overlay")
            .w_full()
            .h_full()
            .on_press(|st: &mut crate::State| st.close_insert())
            .child(panel.pin(Some(248.0), Some(96.0), None, None))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
    )
}

/// The scope strip. Only "All" is real: a scope needs somewhere else to
/// look, and repo and library linking are not built, so the rest are drawn
/// dimmed the way every not-yet-wired control is.
fn scopes(p: Palette) -> El {
    let seg = |key: &'static str, label: &'static str, on: bool| {
        let mut s = row().key(key).h(24.0).center_y().px(space::S5).radius(3.0);
        if on {
            s = s.fill(c(p.raised));
        }
        s.child(
            text(label)
                .font(if on { tab_label_style() } else { body_style() })
                .color(c(if on { p.text } else { p.text_dim })),
        )
    };
    row()
        .key("scopes")
        .mx(space::S5)
        .mb(space::S5)
        .padding(3.0)
        .gap(space::S1)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .child(seg("sc-all", "All", true))
        .child(ui::chrome::unbuilt(seg("sc-file", "This file", false)))
        .child(ui::chrome::unbuilt(seg("sc-repo", "Repo", false)))
        .child(ui::chrome::unbuilt(seg("sc-lib", "Library", false)))
}

/// One component card: the plate, the name, the count.
fn card(index: usize, name: &str, variants: usize, lit: bool, p: Palette) -> El {
    let plural = if variants == 1 { "variant" } else { "variants" };
    col()
        .key(format!("c{index}"))
        .w(148.0)
        .gap(7.0)
        .child(
            col()
                .key("plate")
                .w_full()
                .h(92.0)
                .center()
                .gap(space::S3)
                .radius(radius::CARD)
                .fill(c(p.canvas))
                .border(1.0, if lit { c(p.accent) } else { c(p.line_strong) })
                .child(
                    el().key("b1")
                        .size(86.0, 26.0)
                        .radius(4.0)
                        .fill(c(p.accent)),
                )
                .child(
                    el().key("b2")
                        .size(58.0, 5.0)
                        .radius(2.0)
                        .fill(rune::Color::srgba_u8(255, 255, 255, 26)),
                ),
        )
        .child(
            col()
                .key("meta")
                .gap(3.0)
                .child(
                    text(name.to_owned())
                        .font(tab_label_style())
                        .color(c(p.text)),
                )
                .child(
                    text(format!("{variants} {plural}"))
                        .font(micro_regular())
                        .color(c(p.text_faint)),
                ),
        )
}

/// Micro at regular weight — the artboard's caption weight.
fn micro_regular() -> rune::TextStyle {
    rune::TextStyle::new(size::MICRO, 400.0).lh(leading::MICRO)
}
