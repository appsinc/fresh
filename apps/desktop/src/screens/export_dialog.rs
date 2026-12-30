//! D-56 — the export dialog, copied from the Paper artboard.
//!
//! Two panes on a 640×560 card: the page's frames on the left, each with a
//! tick, a plate and its measured size; the settings on the right — scale,
//! format, suffix, colour profile, destination — with a summary card and
//! the Export button carrying its own chord. Format and colour profile are
//! drawn dimmed: PNG and sRGB are the only answers v1 renders, and a
//! dropdown with one entry is a dead control dressed as a setting.

use rune::{El, Tx, col, el, icon, row, text};
use ui::c;
use ui::control::{body_style, heading_style, micro_mono_style, ui_style};
use ui::tokens::{Palette, leading, radius, space, text as size};

/// The dialog, or nothing while it is closed.
#[must_use]
pub(crate) fn overlay(s: &crate::State, p: Palette) -> Option<El> {
    if !s.export_open {
        return None;
    }
    let targets = s.export_targets();
    let included = s.export_included().len();

    let mut list = col().key("targets").w(260.0).h_full().pt(space::S4);
    for target in &targets {
        let ticked = !s.export_excluded.contains(&target.node);
        let node = target.node;
        list = list.child(
            row()
                .key(format!("t-{node:?}"))
                .w_full()
                .h(42.0)
                .center_y()
                .gap(10.0)
                .px(space::S5)
                .on_press(move |st: &mut crate::State| st.toggle_export_target(node))
                .child(tick("tick", ticked, p))
                .child(
                    col()
                        .key("plate")
                        .size(34.0, 26.0)
                        .padding(space::S2)
                        .gap(space::S1)
                        .radius(3.0)
                        .fill(c(p.canvas))
                        .border(1.0, c(p.line_strong))
                        .child(
                            el().key("a")
                                .size(14.0, 2.0)
                                .radius(1.0)
                                .fill(rune::Color::srgba_u8(255, 255, 255, 46)),
                        )
                        .child(el().key("b").size(26.0, 7.0).radius(1.0).fill(c(p.accent))),
                )
                .child(
                    col()
                        .key("meta")
                        .gap(space::S1)
                        .grow(1.0)
                        .child(
                            text(target.name.clone())
                                .font(body_style())
                                .color(c(p.text))
                                .clip_soft(0.0),
                        )
                        .child(
                            text(format!("{} \u{d7} {}", target.width, target.height))
                                .font(micro_mono_style())
                                .color(c(p.text_faint)),
                        ),
                ),
        );
    }

    let settings = col()
        .key("settings")
        .grow(1.0)
        .h_full()
        .padding(18.0)
        .gap(14.0)
        .child(
            row()
                .key("drops")
                .w_full()
                .gap(10.0)
                .child(labeled(
                    "ex-scale-g",
                    "Scale",
                    100.0,
                    drop_well("ex-scale", &format!("{}x", s.export_scale), false, p).on_press(
                        |st: &mut crate::State, tx: &mut Tx| {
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
                        },
                    ),
                    p,
                ))
                .child(labeled(
                    "ex-format-g",
                    "Format",
                    110.0,
                    ui::chrome::unbuilt(drop_well("ex-format", "PNG", false, p)),
                    p,
                ))
                .child(labeled(
                    "ex-suffix-g",
                    "Suffix",
                    120.0,
                    drop_well("ex-suffix", &suffix_label(s), false, p).on_press(
                        |st: &mut crate::State, tx: &mut Tx| {
                            let menu = rune::PopupMenu::picker(
                                [("on", "@scale"), ("off", "None")],
                                if st.export_suffix { "on" } else { "off" },
                            );
                            tx.popup_menu(menu, "ex-suffix", |st: &mut crate::State, picked, _| {
                                if let Some(choice) = picked {
                                    st.export_suffix = choice == "on";
                                    st.edits += 1;
                                }
                            });
                        },
                    ),
                    p,
                )),
        )
        .child(labeled(
            "ex-profile-g",
            "Colour profile",
            0.0,
            ui::chrome::unbuilt(drop_well("ex-profile", "sRGB", true, p)),
            p,
        ))
        .child(
            col()
                .key("ex-dest-g")
                .w_full()
                .gap(space::S3)
                .child(
                    text("Destination")
                        .font(ui::control::status_style())
                        .color(c(p.text_dim)),
                )
                .child(
                    row()
                        .key("ex-dest-row")
                        .w_full()
                        .gap(space::S4)
                        .center_y()
                        .child(
                            row()
                                .key("ex-dest")
                                .grow(1.0)
                                .h(28.0)
                                .center_y()
                                .pl(space::S4)
                                .radius(radius::CONTROL)
                                .fill(c(p.well))
                                .border(1.0, c(p.line_strong))
                                .child(
                                    text(dest_label(s))
                                        .font(micro_mono_style())
                                        .color(c(p.text_dim))
                                        .clip_soft(0.0),
                                ),
                        )
                        .child(
                            row()
                                .key("ex-choose")
                                .role("button")
                                .label("Choose")
                                .focusable(true)
                                .center()
                                .h(28.0)
                                .px(space::S5)
                                .radius(radius::CONTROL)
                                .border(1.0, c(p.line_strong))
                                .on_press(|st: &mut crate::State, tx: &mut Tx| {
                                    st.choose_export_dest(tx);
                                })
                                .child(
                                    text("Choose\u{2026}")
                                        .font(row_label())
                                        .color(c(p.text)),
                                ),
                        ),
                ),
        )
        .child(el().key("gap").grow(1.0))
        .child(
            col()
                .key("ex-sum")
                .w_full()
                .padding(space::S5)
                .gap(5.0)
                .radius(radius::CARD)
                .fill(c(p.well))
                .child(
                    text(format!(
                        "{included} file{} \u{b7} PNG at {}x",
                        if included == 1 { "" } else { "s" },
                        s.export_scale,
                    ))
                    .font(ui_style())
                    .color(c(p.text)),
                )
                .child(
                    text("Written from the real nodes when you press Export.")
                        .font(micro_regular())
                        .color(c(p.text_faint)),
                ),
        );

    let card = col()
        .key("export-card")
        .w(640.0)
        .h(560.0)
        .radius(radius::MODAL)
        .fill(c(p.panel))
        .border(1.0, c(p.line_strong))
        .clip_rounded(radius::MODAL)
        .on_press(|_st: &mut crate::State| {})
        .child(
            row()
                .key("head")
                .w_full()
                .h(48.0)
                .center_y()
                .px(18.0)
                .child(
                    text("Export")
                        .font(heading_style())
                        .color(c(p.text))
                        .grow(1.0),
                )
                .child(
                    text(format!("{included} selected"))
                        .font(body_style())
                        .color(c(p.text_faint)),
                ),
        )
        .child(el().key("r1").w_full().h(1.0).fill(c(p.line)))
        .child(
            row()
                .key("panes")
                .w_full()
                .grow(1.0)
                .child(list)
                .child(el().key("vr").w(1.0).h_full().fill(c(p.line)))
                .child(settings),
        )
        .child(el().key("r2").w_full().h(1.0).fill(c(p.line)))
        .child(
            row()
                .key("foot")
                .w_full()
                .h(62.0)
                .center_y()
                .px(18.0)
                .gap(10.0)
                .child(el().key("sp").grow(1.0))
                .child(
                    row()
                        .key("ex-cancel")
                        .role("button")
                        .label("Cancel")
                        .focusable(true)
                        .center()
                        .h(32.0)
                        .px(space::S6)
                        .radius(radius::CONTROL)
                        .border(1.0, c(p.line_strong))
                        .on_press(|st: &mut crate::State| st.close_export())
                        .child(text("Cancel").font(row_label()).color(c(p.text))),
                )
                .child(
                    row()
                        .key("ex-go")
                        .role("button")
                        .label("Export")
                        .focusable(true)
                        .center()
                        .h(32.0)
                        .px(18.0)
                        .gap(space::S4)
                        .radius(radius::CONTROL)
                        .fill(c(p.accent))
                        .on_press(|st: &mut crate::State, tx: &mut Tx| st.export_frames(tx))
                        .child(text("Export").font(ui_style()).color(c(p.on_accent)))
                        .child(
                            text("\u{21e7}\u{2318}E")
                                .font(micro_mono_style())
                                .color(c(p.on_accent)),
                        ),
                ),
        );

    Some(
        col()
            .key("export-overlay")
            .w_full()
            .h_full()
            .center()
            .fill(rune::Color::srgba_u8(0, 0, 0, 153))
            .on_press(|st: &mut crate::State| st.close_export())
            .child(card)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
    )
}

/// The 14px tick from the artboard: accent and checked, or an empty box.
fn tick(key: &'static str, on: bool, p: Palette) -> El {
    let mut t = row()
        .key(key)
        .center()
        .size(14.0, 14.0)
        .radius(3.0)
        .border(1.0, if on { c(p.accent) } else { c(p.line_strong) });
    if on {
        t = t
            .fill(c(p.accent))
            .child(icon(&ui::icon::CONFIRM, 9.0).color(c(p.on_accent)));
    }
    t
}

/// A label over a control, at the widths the artboard gives each column.
fn labeled(key: &'static str, label: &'static str, width: f32, control: El, p: Palette) -> El {
    let mut g = col().key(key).gap(space::S3);
    g = if width > 0.0 { g.w(width) } else { g.w_full() };
    g.child(
        text(label)
            .font(ui::control::status_style())
            .color(c(p.text_dim)),
    )
    .child(control)
}

/// A 28-high well dropdown, the artboard's settings control.
fn drop_well(key: &'static str, value: &str, full: bool, p: Palette) -> El {
    let mut d = row()
        .key(key)
        .role("button")
        .label(value)
        .focusable(true)
        .h(28.0)
        .center_y()
        .pl(space::S4)
        .pr(space::S3)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .border(1.0, c(p.line_strong));
    if full {
        d = d.w_full();
    } else {
        d = d.grow(1.0);
    }
    d.child(
        text(value.to_owned())
            .font(body_style())
            .color(c(p.text))
            .grow(1.0),
    )
    .child(icon(&ui::icon::CHEVRON, 9.0).color(c(p.text_faint)))
}

/// What the suffix dropdown reads: the live suffix, or None.
fn suffix_label(s: &crate::State) -> String {
    if s.export_suffix && s.export_scale > 1 {
        format!("@{}x", s.export_scale)
    } else if s.export_suffix {
        "@scale".to_owned()
    } else {
        "None".to_owned()
    }
}

/// The destination well's text: the chosen folder, or the honest default.
fn dest_label(s: &crate::State) -> String {
    s.export_dest.as_ref().map_or_else(
        || "Ask when exporting".to_owned(),
        |path| path.display().to_string(),
    )
}

/// UI-size text at regular weight, for buttons the artboard leaves unweighted.
fn row_label() -> rune::TextStyle {
    rune::TextStyle::new(size::UI, 400.0).lh(leading::UI)
}

/// Micro at regular weight.
fn micro_regular() -> rune::TextStyle {
    rune::TextStyle::new(size::MICRO, 400.0).lh(leading::MICRO)
}
