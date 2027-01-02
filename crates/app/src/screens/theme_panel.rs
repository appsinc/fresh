//! The Theme panel: D-27's variable editor, in the rail.
//!
//! The artboard's shape: a Light/Dark mode switch, then one section per
//! namespace — COLORS, SPACING, TYPOGRAPHY, BREAKPOINTS — each a list of
//! `name value ×count` rows with a `+` on the header. The selected row
//! expands into an editor card: the name, the value, how many layers use it,
//! and the way to delete it.

use doc::theme::Namespace;
use rune::{El, col, el, row, text};
use ui::c;
use ui::control::{body_style, icon_cell, label_style, micro_mono_style, mono_label_style};
use ui::tokens::{Palette, radius, space};

use crate::theme_panel::SECTIONS;

/// The panel's sections, below the mode switch.
#[must_use]
pub(crate) fn body(s: &crate::State, p: Palette) -> Vec<El> {
    let theme = crate::document::theme(&s.doc.editor);
    let mut out = vec![mode_switch(s, p)];

    for (ns, title, seed) in SECTIONS {
        out.push(ui::chrome::section_row(
            title,
            title,
            Some(section_icon(ns)),
            None,
            Some(
                icon_cell(&format!("{title}-add"), &ui::icon::ADD, false, p)
                    .on_press(move |st: &mut crate::State| st.add_token(ns, seed)),
            ),
            p,
        ));

        let mut list = col().key(format!("{title}-list")).w_full().px(space::S2);
        for token in names_for(&theme, ns, s.mode_dark) {
            let value = theme.get(ns, &token).unwrap_or_default().to_owned();
            let open = s
                .token_open
                .as_ref()
                .is_some_and(|(open_ns, open_token)| *open_ns == ns && *open_token == token);
            if open {
                list = list.child(editor_card(s, ns, &token, &value, p));
                continue;
            }
            let opened = token.clone();
            list = list.child(
                token_row(&token, &value, s.token_usages(ns, &token), ns, p)
                    .on_press(move |st: &mut crate::State| st.open_token(ns, &opened)),
            );
        }
        out.push(list);
    }
    out.push(export_row(p));
    out
}

/// Compact token export row: copies CSS variables, Tailwind v4 `@theme`, or JS config.
fn export_row(p: Palette) -> El {
    let chip_btn = |key: &'static str, label: &'static str, format: u8| {
        row()
            .key(key)
            .role("button")
            .label(format!("Export {label}"))
            .focusable(true)
            .grow(1.0)
            .h(24.0)
            .center()
            .radius(radius::CONTROL)
            .fill(c(p.well))
            .border(1.0, c(p.line))
            .child(
                text(label.to_owned())
                    .font(label_style())
                    .color(c(p.text_dim)),
            )
            .on_press(move |st: &mut crate::State, tx: &mut rune::Tx| {
                let theme = crate::document::theme(&st.doc.editor);
                let (name, output) = match format {
                    0 => (
                        "CSS variables",
                        client::tokens_export::to_css_variables(&theme),
                    ),
                    1 => (
                        "Tailwind v4 @theme",
                        client::tokens_export::to_tailwind_v4(&theme),
                    ),
                    _ => (
                        "Tailwind config",
                        client::tokens_export::to_tailwind_config(&theme),
                    ),
                };
                tx.copy(output);
                st.toast(
                    crate::toast::Tone::Accept,
                    "Copied tokens",
                    format!("{name} copied to clipboard."),
                );
            })
    };

    col()
        .key("tok-export")
        .w_full()
        .gap(space::S2)
        .px(space::S3)
        .pt(space::S4)
        .child(el().key("tok-export-rule").w_full().h(1.0).fill(c(p.line)))
        .child(
            text("EXPORT")
                .font(ui::control::caps_style())
                .color(c(p.text_faint)),
        )
        .child(
            row()
                .key("tok-export-btns")
                .w_full()
                .gap(space::S2)
                .child(chip_btn("tok-exp-css", "CSS", 0))
                .child(chip_btn("tok-exp-tw4", "TW v4", 1))
                .child(chip_btn("tok-exp-cfg", "Config", 2)),
        )
}

/// `Mode   [ Light | Dark ]`, the artboard's first row.
fn mode_switch(s: &crate::State, p: Palette) -> El {
    row()
        .key("mode-row")
        .w_full()
        .center_y()
        .gap(space::S3)
        .px(space::S3)
        .child(
            text("Mode".to_owned())
                .font(body_style())
                .color(c(p.text_dim)),
        )
        .child(
            ui::chrome::rail_tab_strip(
                "mode",
                vec![
                    ui::chrome::rail_tab("Light", !s.mode_dark, p)
                        .on_press(|st: &mut crate::State| st.set_mode(false)),
                    ui::chrome::rail_tab("Dark", s.mode_dark, p)
                        .on_press(|st: &mut crate::State| st.set_mode(true)),
                ],
                p,
            )
            .grow(1.0),
        )
}

/// One closed variable row: swatch, name, value, usage count.
fn token_row(token: &str, value: &str, usages: usize, ns: Namespace, p: Palette) -> El {
    let mut r = row()
        .key(token)
        .w_full()
        .center_y()
        .gap(space::S3)
        .h(24.0)
        .pl(9.0)
        .pr(space::S3)
        .radius(radius::CONTROL);
    r = r.child(glyph_for(ns, value, p));
    r = r
        .child(
            text(token.to_owned())
                .font(mono_label_style())
                .color(c(p.text))
                .grow(1.0)
                .clip_soft(0.0),
        )
        .child(
            text(value.to_uppercase())
                .font(micro_mono_style())
                .color(c(p.text_faint)),
        );
    if usages > 0 {
        r = r.child(
            row()
                .key("uses")
                .center()
                .h(14.0)
                .px(space::S2)
                .radius(radius::CONTROL)
                .fill(c(p.well))
                .child(
                    text(usages.to_string())
                        .font(micro_mono_style())
                        .color(c(p.text_faint)),
                ),
        );
    }
    r
}

/// The open variable, as the artboard's editor card.
fn editor_card(s: &crate::State, ns: Namespace, token: &str, value: &str, p: Palette) -> El {
    let usages = s.token_usages(ns, token);
    col()
        .key(format!("edit-{token}"))
        .w_full()
        .gap(space::S2)
        .px(space::S3)
        .py(space::S3)
        .radius(radius::CARD)
        .border(1.0, c(p.line_strong))
        .child(
            row()
                .key("tok-head")
                .w_full()
                .center_y()
                .gap(space::S3)
                .child(glyph_for(ns, value, p))
                .child(
                    ui::control::field_shell(
                        "tok-name",
                        p,
                        ui::control::input(&s.token_name, "name", p)
                            .on_edit(|st: &mut crate::State| &mut st.token_name)
                            .on_submit(|st: &mut crate::State, _| st.commit_token()),
                    )
                    .h(24.0),
                ),
        )
        .child(
            ui::control::field_shell(
                "tok-value",
                p,
                ui::control::input(&s.token_value, "value", p)
                    .on_edit(|st: &mut crate::State| &mut st.token_value)
                    .on_submit(|st: &mut crate::State, _| st.commit_token()),
            )
            .h(24.0),
        )
        .child(
            row()
                .key("tok-foot")
                .w_full()
                .center_y()
                .gap(space::S2)
                .child(
                    text(match usages {
                        0 => "Used by no layers".to_owned(),
                        1 => "Used by 1 layer".to_owned(),
                        n => format!("Used by {n} layers"),
                    })
                    .font(micro_mono_style())
                    .color(c(p.text_faint))
                    .grow(1.0),
                )
                .child(
                    icon_cell("tok-del", &ui::icon::DELETE, false, p)
                        .on_press(|st: &mut crate::State| st.remove_token()),
                ),
        )
}

/// The row's leading glyph: a swatch for a colour, a dash for a length.
fn glyph_for(ns: Namespace, value: &str, p: Palette) -> El {
    if ns == Namespace::Color {
        let rgba = client::paint::rgba(value).unwrap_or(client::paint::NONE);
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        el().key("sw")
            .size(14.0, 14.0)
            .radius(3.0)
            .fill(rune::Color::srgba_u8(
                byte(rgba[0]),
                byte(rgba[1]),
                byte(rgba[2]),
                byte(rgba[3].max(1.0)),
            ))
            .border(1.0, c(p.line))
    } else {
        el().key("sw")
            .size(14.0, 3.0)
            .radius(2.0)
            .fill(c(p.line_strong))
    }
}

/// The glyph each section header carries.
const fn section_icon(ns: Namespace) -> &'static rune::Icon {
    match ns {
        Namespace::Color => &ui::icon::EYEDROPPER,
        Namespace::Spacing => &ui::icon::GAP,
        Namespace::Breakpoint => &ui::icon::ARTBOARD,
        _ => &ui::icon::TYPE,
    }
}

/// Which names a namespace lists, for the mode in force.
///
/// Colours are mode-twinned (`-dark`), so the panel lists the set the canvas
/// is resolving against; every other namespace has one set.
fn names_for(theme: &doc::theme::Theme, ns: Namespace, dark: bool) -> Vec<String> {
    let mut names: Vec<String> = theme
        .names(ns)
        .into_iter()
        .filter(|name| ns != Namespace::Color || name.ends_with("-dark") == dark)
        .map(ToOwned::to_owned)
        .collect();
    // A size scale reads smallest to largest, and the *values* carry that
    // order: alphabetical gave `2xl, 3xl, 4xl, base, lg, sm, xl, xs`.
    if matches!(ns, Namespace::Text | Namespace::Breakpoint) {
        names.sort_by(|a, b| {
            let px = |name: &str| {
                theme
                    .get(ns, name)
                    .and_then(|v| v.trim().strip_suffix("px"))
                    .and_then(|v| v.trim().parse::<f32>().ok())
                    .unwrap_or(f32::MAX)
            };
            px(a)
                .partial_cmp(&px(b))
                .unwrap_or(core::cmp::Ordering::Equal)
        });
        return names;
    }
    // Numbers in order, then words: `2` before `10`, which a string sort gets
    // wrong, and `sm, md, lg` left to their declared order... which `names`
    // does not carry, so words sort alphabetically. The spacing scale is the
    // list that matters and it is numeric.
    names.sort_by(|a, b| match (a.parse::<f32>(), b.parse::<f32>()) {
        (Ok(x), Ok(y)) => x.partial_cmp(&y).unwrap_or(core::cmp::Ordering::Equal),
        (Ok(_), Err(_)) => core::cmp::Ordering::Less,
        (Err(_), Ok(_)) => core::cmp::Ordering::Greater,
        (Err(_), Err(_)) => a.cmp(b),
    });
    names
}
