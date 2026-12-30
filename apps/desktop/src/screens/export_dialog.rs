//! D-56 — the export dialog, live.
//!
//! The static twin is `commands::export_dialog`. Scale is real (the same
//! steps the inspector's Export group writes), format is PNG because PNG is
//! what v1 renders, and the includes line names the frames that will land.

use rune::{El, Tx, col, row, text};
use ui::c;
use ui::chrome::section_header;
use ui::control::{Emphasis, NumField, body_style, button, num_field, title_style};
use ui::tokens::{Palette, radius, space};

/// The dialog, or nothing while it is closed.
#[must_use]
pub(crate) fn overlay(s: &crate::State, p: Palette) -> Option<El> {
    if !s.export_open {
        return None;
    }
    let targets = s.export_targets();
    let names: Vec<&str> = targets.iter().map(|(_, name)| name.as_str()).collect();
    let count = targets.len();

    let card = col()
        .key("export-card")
        .w(380.0)
        .padding(space::S6)
        .gap(space::S4)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .child(text("Export").font(title_style()).color(c(p.text)))
        .child(
            row()
                .key("r1")
                .w_full()
                .gap(space::S3)
                .child(
                    num_field(
                        "ex-scale",
                        &NumField {
                            value: &format!("{}x", s.export_scale),
                            dropdown: true,
                            ..NumField::default()
                        },
                        p,
                    )
                    .grow(1.0)
                    .on_press(|st: &mut crate::State, tx: &mut Tx| {
                        let menu = rune::PopupMenu::picker(
                            [("1", "1x"), ("2", "2x"), ("3", "3x")],
                            &st.export_scale.to_string(),
                        );
                        tx.popup_menu(menu, "ex-scale", |st: &mut crate::State, picked, _| {
                            if let Some(v) = picked.and_then(|v| v.parse().ok()) {
                                st.export_scale = v;
                                st.edits += 1;
                            }
                        });
                    }),
                )
                // PNG is what v1 renders; a format dropdown with one entry
                // would be a dead control dressed as a setting.
                .child(
                    num_field(
                        "ex-format",
                        &NumField {
                            value: "PNG",
                            ..NumField::default()
                        },
                        p,
                    )
                    .grow(1.0),
                ),
        )
        .child(section_header("ex-inc", "INCLUDES", p))
        .child(
            text(format!(
                "{count} frame{} \u{00B7} {}",
                if count == 1 { "" } else { "s" },
                names.join(", "),
            ))
            .font(body_style())
            .color(c(p.text_dim)),
        )
        .child(
            row()
                .key("ex-ft")
                .w_full()
                .gap(space::S3)
                .child(
                    button("ex-cancel", "Cancel", Emphasis::Ghost, p)
                        .grow(1.0)
                        .on_press(|st: &mut crate::State| st.close_export()),
                )
                .child(
                    button(
                        "ex-go",
                        &format!("Export {count} frame{}", if count == 1 { "" } else { "s" }),
                        Emphasis::Primary,
                        p,
                    )
                    .grow(1.0)
                    .on_press(|st: &mut crate::State, tx: &mut Tx| st.export_frames(tx)),
                ),
        );

    Some(
        col()
            .key("export-overlay")
            .w_full()
            .h_full()
            .center()
            .on_press(|st: &mut crate::State| st.close_export())
            .child(card)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
    )
}
