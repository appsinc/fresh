//! The Typography section: D-30, for a text selection.
//!
//! The artboard's rows, built only where the document can carry the edit and
//! the canvas can draw it: family, weight and size are native dropdowns over
//! the theme's own scale; the three horizontal alignment cells are live.
//! Leading and tracking are drawn dimmed — the format accepts them but the
//! renderer does not apply them yet, and a control that wrote an invisible
//! change would be worse than one that says it is not built.

use rune::{El, Tx, col, row};
use ui::control::{NumField, icon_cell, num_field};
use ui::tokens::{Palette, space};

use crate::typography::{FAMILIES, SIZES, WEIGHTS};

/// The section's rows: the header, then the controls.
#[must_use]
pub(crate) fn section(s: &crate::State, p: Palette) -> Vec<El> {
    let Some(run) = s.selected_text_run() else {
        return Vec::new();
    };
    let theme = crate::document::theme(&s.doc.editor);

    let family_label = match run.face {
        typeset::Face::Mono => "JetBrains Mono",
        _ => "Inter",
    };
    let weight_label = match run.face {
        typeset::Face::Medium => "Medium",
        typeset::Face::Semibold => "Semi Bold",
        _ => "Regular",
    };
    // The size shown is the theme's own value for whichever step resolved.
    let size_label = format!("{}", run.size.round() as i64);

    vec![
        ui::chrome::prop_header("ty-h", "Typography", None, p),
        col()
            .key("typ")
            .w_full()
            .px(space::S5)
            .pb(space::S5)
            .gap(space::S2)
            .child(
                // Family, full width, as D-30 draws it.
                dropdown("ty-family", family_label, p, move |st, tx| {
                    let items: Vec<(String, String)> = FAMILIES
                        .iter()
                        .map(|(value, label)| ((*value).to_owned(), (*label).to_owned()))
                        .collect();
                    open(st, tx, "ty-family", items, "font");
                }),
            )
            .child(
                row()
                    .key("ty-ws")
                    .w_full()
                    .gap(space::S2)
                    .child(
                        dropdown("ty-weight", weight_label, p, move |st, tx| {
                            let items: Vec<(String, String)> = WEIGHTS
                                .iter()
                                .map(|(value, label)| ((*value).to_owned(), (*label).to_owned()))
                                .collect();
                            open(st, tx, "ty-weight", items, "font");
                        })
                        .grow(1.0),
                    )
                    .child({
                        let scale = theme.clone();
                        dropdown("ty-size", &size_label, p, move |st, tx| {
                            let items: Vec<(String, String)> = SIZES
                                .iter()
                                .filter_map(|step| {
                                    scale
                                        .get(doc::theme::Namespace::Text, step)
                                        .map(|px| ((*step).to_owned(), px.to_owned()))
                                })
                                .collect();
                            open(st, tx, "ty-size", items, "text");
                        })
                        .grow(1.0)
                    }),
            )
            // Leading and tracking: the format carries them, the renderer
            // does not apply them yet. Dimmed is the honest third state.
            .child(ui::chrome::unbuilt(
                row()
                    .key("ty-lt")
                    .w_full()
                    .gap(space::S2)
                    .child(
                        num_field(
                            "ty-leading",
                            &NumField {
                                value: "Auto",
                                ..NumField::default()
                            },
                            p,
                        )
                        .grow(1.0),
                    )
                    .child(
                        num_field(
                            "ty-tracking",
                            &NumField {
                                value: "0%",
                                ..NumField::default()
                            },
                            p,
                        )
                        .grow(1.0),
                    ),
            ))
            .child(
                row()
                    .key("ty-align")
                    .w_full()
                    .gap(space::S1)
                    .child(
                        icon_cell(
                            "ta-l",
                            &ui::icon::ALIGN_LEFT,
                            run.align == client::layout::TextAlign::Left,
                            p,
                        )
                        .on_press(|st: &mut crate::State| st.set_type("text-left")),
                    )
                    .child(
                        icon_cell(
                            "ta-c",
                            &ui::icon::ALIGN_CENTER,
                            run.align == client::layout::TextAlign::Center,
                            p,
                        )
                        .on_press(|st: &mut crate::State| st.set_type("text-center")),
                    )
                    .child(
                        icon_cell(
                            "ta-r",
                            &ui::icon::ALIGN_RIGHT,
                            run.align == client::layout::TextAlign::Right,
                            p,
                        )
                        .on_press(|st: &mut crate::State| st.set_type("text-right")),
                    ),
            ),
    ]
}

/// A dropdown field: the current value and a caret, opening a native menu.
fn dropdown(
    key: &'static str,
    label: &str,
    p: Palette,
    on_open: impl Fn(&mut crate::State, &mut Tx) + Clone + 'static,
) -> El {
    num_field(
        key,
        &NumField {
            value: label,
            dropdown: true,
            ..NumField::default()
        },
        p,
    )
    .on_press(move |st: &mut crate::State, tx: &mut Tx| on_open(st, tx))
}

/// Open a picker over `anchor` and write `stem-{picked}` when answered.
fn open(
    _st: &mut crate::State,
    tx: &mut Tx,
    anchor: &'static str,
    items: Vec<(String, String)>,
    stem: &'static str,
) {
    let menu = rune::PopupMenu::picker(
        items
            .iter()
            .map(|(value, label)| (value.as_str(), label.as_str())),
        "",
    );
    tx.popup_menu(menu, anchor, move |st: &mut crate::State, picked, _| {
        if let Some(value) = picked {
            st.set_type(&format!("{stem}-{value}"));
        }
    });
}
