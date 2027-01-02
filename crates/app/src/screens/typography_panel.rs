//! The Typography section: D-30 grown into D-18's full column.
//!
//! The artboard's rows, each built only where the document can carry the
//! edit and the canvas can draw it: a text-style dropdown over the theme's
//! own `--text-*` tokens, family, weight and size, live leading and tracking
//! fields, indent, the four horizontal and three vertical alignment cells,
//! the resize and truncate dropdowns, the ink row, and a drill-in for case,
//! decoration and figures. Paragraph spacing stays a parity-gap row: no
//! class spells it on the text node itself (`space-y-*` belongs to the
//! parent), and a control that wrote nothing would be a lie. It renders
//! disabled; there is no tooltip idiom yet, so the reason lives here and in
//! the todo rather than on hover.

use rune::{El, Tx, col, el, row, text};
use ui::c;
use ui::control::{NumField, icon_cell, num_field};
use ui::tokens::{Palette, space};

use super::inspector_panel::stepper;
use crate::inspector::{Field, Focus};
use crate::typography::{FAMILIES, FIGURES, RESIZE, SIZES, TRUNCATE, WEIGHTS};

/// The section's rows: the header, then the controls.
#[must_use]
pub(crate) fn section(s: &crate::State, p: Palette) -> Vec<El> {
    let Some(run) = s.selected_text_run() else {
        return Vec::new();
    };
    let theme = crate::document::theme(&s.doc.editor);

    let mut rows = vec![
        style_row(s, &run, &theme, p),
        family_row(&run, p),
        weight_size_row(&run, &theme, p),
        leading_tracking_row(s, &run, p),
        spacing_indent_row(s, &run, p),
        align_row(&run, p),
        fit_row(s, &run, &theme, p),
        ink_row(s, &run, p),
        details_toggle(s, p),
    ];
    if let Some(name) = &run.missing {
        rows.insert(2, missing_font_note(name, p));
    }
    if s.type_details {
        rows.push(case_row(p));
        rows.push(list_row(&run, p));
        rows.push(decoration_figures_row(&run, p));
    }
    vec![
        ui::chrome::prop_header("ty-h", "Typography", None, p),
        col()
            .key("typ")
            .w_full()
            .px(space::S5)
            .pb(space::S5)
            .gap(space::S2)
            .children(rows),
    ]
}

/// The named style: the `--text-*` token the size resolves through, applied
/// with its same-named leading/tracking/font companions. The tokens are the
/// styles (0036); editing any field afterwards is the detach.
fn style_row(
    s: &crate::State,
    run: &client::layout::TextRun,
    theme: &doc::theme::Theme,
    p: Palette,
) -> El {
    let current = style_token(run, theme);
    let label = current
        .clone()
        .map_or_else(|| "Custom".to_owned(), |token| style_label(&token));
    let items: Vec<(String, String)> = theme
        .names(doc::theme::Namespace::Text)
        .into_iter()
        .map(|token| (token.to_owned(), style_label(token)))
        .collect();
    let _ = s;
    dropdown("ty-style", &label, p, move |_st, tx| {
        let menu = rune::PopupMenu::picker(
            items.iter().map(|(v, l)| (v.as_str(), l.as_str())),
            current.as_deref().unwrap_or(""),
        );
        tx.popup_menu(menu, "ty-style", |st: &mut crate::State, picked, _| {
            if let Some(token) = picked {
                st.apply_text_style(choice_str(token));
            }
        });
    })
}

/// Which `--text-*` token the resolved size matches, if any.
fn style_token(run: &client::layout::TextRun, theme: &doc::theme::Theme) -> Option<String> {
    theme
        .names(doc::theme::Namespace::Text)
        .into_iter()
        .find(|token| {
            theme
                .get(doc::theme::Namespace::Text, token)
                .and_then(|v| v.trim().strip_suffix("px")?.trim().parse::<f32>().ok())
                .is_some_and(|px| (px - run.size).abs() < 0.01)
        })
        .map(ToOwned::to_owned)
}

/// `xl` reads as `Text xl`: the token is the name, worn plainly.
fn style_label(token: &str) -> String {
    format!("Text {token}")
}

fn family_row(run: &client::layout::TextRun, p: Palette) -> El {
    let label = match (&run.missing, run.face) {
        (Some(_), _) => "Inter",
        (None, typeset::Face::Mono) => "JetBrains Mono",
        _ => "Inter",
    };
    let caution = run.missing.is_some();
    let field = dropdown("ty-family", label, p, move |_st, tx| {
        let items: Vec<(String, String)> = FAMILIES
            .iter()
            .map(|(value, label)| ((*value).to_owned(), (*label).to_owned()))
            .collect();
        open(tx, "ty-family", items, "font");
    });
    if caution {
        row()
            .key("ty-family-warn")
            .w_full()
            .center_y()
            .gap(space::S2)
            .child(field.grow(1.0))
            .child(rune::icon(&ui::icon::WARNING, 13.0).color(c(p.caution)))
    } else {
        field
    }
}

/// The honest sentence under a substituted family: which font is missing,
/// and what is drawn instead. Never silent (0044).
fn missing_font_note(name: &str, p: Palette) -> El {
    text(format!("{name} is not available; shown as Inter"))
        .key("ty-missing")
        .font(ui::control::micro_style())
        .color(c(p.caution))
}

fn weight_size_row(run: &client::layout::TextRun, theme: &doc::theme::Theme, p: Palette) -> El {
    let weight_label = match run.face {
        typeset::Face::Medium => "Medium",
        typeset::Face::Semibold => "Semi Bold",
        _ => "Regular",
    };
    // The size shown is the theme's own value for whichever step resolved.
    let size_label = format!("{}", run.size.round() as i64);
    let scale = theme.clone();
    row()
        .key("ty-ws")
        .w_full()
        .gap(space::S2)
        .child(
            dropdown("ty-weight", weight_label, p, move |_st, tx| {
                let items: Vec<(String, String)> = WEIGHTS
                    .iter()
                    .map(|(value, label)| ((*value).to_owned(), (*label).to_owned()))
                    .collect();
                open(tx, "ty-weight", items, "font");
            })
            .grow(1.0),
        )
        .child(
            dropdown("ty-size", &size_label, p, move |_st, tx| {
                let items: Vec<(String, String)> = SIZES
                    .iter()
                    .filter_map(|step| {
                        scale
                            .get(doc::theme::Namespace::Text, step)
                            .map(|px| ((*step).to_owned(), px.to_owned()))
                    })
                    .collect();
                open(tx, "ty-size", items, "text");
            })
            .grow(1.0),
        )
}

/// Leading and tracking: live fields on the same stepper the layout panel
/// uses, so a click, a scrub, `[`/`]` and a typed number are one write path.
fn leading_tracking_row(s: &crate::State, run: &client::layout::TextRun, p: Palette) -> El {
    let leading_shown = shown(s, Field::Leading, || {
        run.leading.map_or_else(|| "Auto".to_owned(), fmt_px)
    });
    let tracking_shown = shown(s, Field::Tracking, || fmt_px(run.tracking));
    row()
        .key("ty-lt")
        .w_full()
        .gap(space::S2)
        .child(
            stepper(
                "ty-leading",
                &NumField {
                    value: &leading_shown,
                    focused: is_focused(s, Field::Leading),
                    ..NumField::default()
                },
                Field::Leading,
                p,
            )
            .grow(1.0),
        )
        .child(
            stepper(
                "ty-tracking",
                &NumField {
                    value: &tracking_shown,
                    focused: is_focused(s, Field::Tracking),
                    ..NumField::default()
                },
                Field::Tracking,
                p,
            )
            .grow(1.0),
        )
}

/// Paragraph spacing (a parity gap, see the module docs) beside the live
/// first-line indent.
fn spacing_indent_row(s: &crate::State, run: &client::layout::TextRun, p: Palette) -> El {
    let _ = s;
    let indent = run.indent;
    let indent_shown = fmt_px(indent);
    row()
        .key("ty-pi")
        .w_full()
        .gap(space::S2)
        .child(
            ui::chrome::unbuilt(num_field(
                "ty-parasp",
                &NumField {
                    value: crate::document::EMPTY,
                    disabled: true,
                    ..NumField::default()
                },
                p,
            ))
            .grow(1.0),
        )
        .child(
            num_field(
                "ty-indent",
                &NumField {
                    value: &indent_shown,
                    ..NumField::default()
                },
                p,
            )
            .on_press(move |st: &mut crate::State| {
                st.apply_change(client::layout::Change::Indent(Some(indent + 4.0)));
            })
            .on_drag(
                move |st: &mut crate::State, d: &mut rune::Drag, _tx: &mut rune::Tx| {
                    if d.phase == rune::Phase::Down {
                        d.data = indent;
                    }
                    if d.phase == rune::Phase::Move && d.data.is_finite() && d.dx != 0.0 {
                        let next = (d.data + d.dx).round().max(0.0);
                        st.apply_change(client::layout::Change::Indent(
                            (next > 0.0).then_some(next),
                        ));
                    }
                },
            )
            .grow(1.0),
        )
}

/// The four horizontal cells and the three vertical ones, one row.
fn align_row(run: &client::layout::TextRun, p: Palette) -> El {
    use client::layout::{TextAlign, TextVAlign};
    let h = |key: &'static str, icon: &'static rune::Icon, want: TextAlign, write: &'static str| {
        icon_cell(key, icon, run.align == want, p)
            .on_press(move |st: &mut crate::State| st.set_type(write))
    };
    let v =
        |key: &'static str, icon: &'static rune::Icon, want: TextVAlign, write: &'static str| {
            icon_cell(key, icon, run.valign == want, p)
                .on_press(move |st: &mut crate::State| st.set_type(write))
        };
    row()
        .key("ty-align")
        .w_full()
        .gap(space::S1)
        .child(h(
            "ta-l",
            &ui::icon::ALIGN_LEFT,
            TextAlign::Left,
            "text-left",
        ))
        .child(h(
            "ta-c",
            &ui::icon::ALIGN_CENTER,
            TextAlign::Center,
            "text-center",
        ))
        .child(h(
            "ta-r",
            &ui::icon::ALIGN_RIGHT,
            TextAlign::Right,
            "text-right",
        ))
        .child(h(
            "ta-j",
            &ui::icon::JUSTIFY,
            TextAlign::Justify,
            "text-justify",
        ))
        .child(el().key("ta-gap").grow(1.0))
        .child(v("tv-t", &ui::icon::TEXT_TOP, TextVAlign::Top, "align-top"))
        .child(v(
            "tv-m",
            &ui::icon::TEXT_MIDDLE,
            TextVAlign::Middle,
            "align-middle",
        ))
        .child(v(
            "tv-b",
            &ui::icon::TEXT_BOTTOM,
            TextVAlign::Bottom,
            "align-bottom",
        ))
}

/// The resize and truncate dropdowns, the documented model (0044).
fn fit_row(
    s: &crate::State,
    run: &client::layout::TextRun,
    theme: &doc::theme::Theme,
    p: Palette,
) -> El {
    let node = s.doc.editor.selection().key();
    let layout = node.map(|node| {
        client::layout::layout_of_with(
            &s.doc.editor,
            node,
            client::layout::parent_axis(&s.doc.editor, node, theme),
            doc::Active::light(),
            &client::component::library(&s.doc.editor),
            theme,
        )
    });
    let fixed =
        |sizing: Option<doc::layout::Sizing>| matches!(sizing, Some(doc::layout::Sizing::Fixed(_)));
    let resize_current = match (
        fixed(layout.as_ref().map(|l| l.width)),
        fixed(layout.as_ref().map(|l| l.height)),
    ) {
        (true, true) => "fixed",
        (true, false) => "auto-h",
        _ => "auto-w",
    };
    let resize_label = RESIZE
        .iter()
        .find(|(v, _)| *v == resize_current)
        .map_or("Auto width", |(_, l)| *l);

    let truncate_current = match run.clamp {
        None => "none".to_owned(),
        Some(1) if !run.wrap => "truncate".to_owned(),
        Some(n) => format!("clamp-{n}"),
    };
    let truncate_label = TRUNCATE
        .iter()
        .find(|(v, _)| *v == truncate_current)
        .map_or_else(
            || format!("Clamp {} lines", run.clamp.unwrap_or(0)),
            |(_, l)| (*l).to_owned(),
        );

    row()
        .key("ty-fit")
        .w_full()
        .gap(space::S2)
        .child(
            dropdown("ty-resize", resize_label, p, move |_st, tx| {
                let menu =
                    rune::PopupMenu::picker(RESIZE.iter().map(|(v, l)| (*v, *l)), resize_current);
                tx.popup_menu(menu, "ty-resize", |st: &mut crate::State, picked, _| {
                    if let Some(choice) = picked {
                        st.choose_text_resize(choice_str(choice));
                    }
                });
            })
            .grow(1.0),
        )
        .child(
            dropdown("ty-trunc", &truncate_label, p, move |_st, tx| {
                let menu = rune::PopupMenu::picker(
                    TRUNCATE.iter().map(|(v, l)| (*v, *l)),
                    &truncate_current,
                );
                tx.popup_menu(menu, "ty-trunc", |st: &mut crate::State, picked, _| {
                    if let Some(choice) = picked {
                        st.choose_truncate(choice_str(choice));
                    }
                });
            })
            .grow(1.0),
        )
}

/// The ink row: the resolved text colour, pressed to rebind it to one of the
/// document's own colour tokens.
fn ink_row(s: &crate::State, run: &client::layout::TextRun, p: Palette) -> El {
    let _ = run;
    let Some(node) = s.doc.editor.selection().key() else {
        return el().key("ty-ink");
    };
    let theme = crate::document::theme(&s.doc.editor);
    let library = client::component::library(&s.doc.editor);
    let active = s.selection_active();
    let rgba = client::paint::text_colour(&s.doc.editor, node, active, &library, &theme);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (r, g, b) = (byte(rgba[0]), byte(rgba[1]), byte(rgba[2]));
    let current = client::layout::classes_with(&s.doc.editor, node, active, &library, &theme)
        .accepted()
        .iter()
        .rev()
        .filter_map(|class| class.utility.strip_prefix("text-"))
        .find(|token| theme.get(doc::theme::Namespace::Color, token).is_some())
        .map(ToOwned::to_owned);
    let tokens: Vec<String> = theme
        .names(doc::theme::Namespace::Color)
        .into_iter()
        .map(ToOwned::to_owned)
        .collect();
    let selected = current.clone().unwrap_or_default();
    row()
        .key("ty-ink")
        .w_full()
        .center_y()
        .gap(space::S3)
        .child(
            el().key("ty-sw")
                .size(16.0, 16.0)
                .radius(3.0)
                .fill(rune::Color::srgba_u8(r, g, b, 255))
                .border(1.0, c(p.line)),
        )
        .child(
            text(format!(
                "{r:02X}{g:02X}{b:02X}  {}",
                current.as_deref().unwrap_or("ink")
            ))
            .font(ui::control::mono_label_style())
            .color(c(p.text))
            .grow(1.0),
        )
        // The artboard's opacity readout and eye. A text node has no
        // per-ink opacity family and no per-ink visibility in the subset,
        // so both draw dimmed: the honest "not built" state, not a dead
        // control pretending to work.
        .child(ui::chrome::unbuilt(
            text(format!("{}%", (rgba[3] * 100.0).round() as i32))
                .key("ty-ink-op")
                .font(ui::control::mono_label_style())
                .color(c(p.text_dim)),
        ))
        .child(ui::chrome::unbuilt(ui::control::icon_cell(
            "ty-ink-eye",
            &ui::icon::SHOW,
            false,
            p,
        )))
        .on_press(move |_st: &mut crate::State, tx: &mut Tx| {
            let menu =
                rune::PopupMenu::picker(tokens.iter().map(|t| (t.as_str(), t.as_str())), &selected);
            tx.popup_menu(menu, "ty-ink", |st: &mut crate::State, picked, _| {
                if let Some(token) = picked {
                    st.set_type(&format!("text-{}", choice_str(token)));
                }
            });
        })
}

/// The drill-in's header row: pressed, it opens the case, decoration and
/// figures controls beneath.
fn details_toggle(s: &crate::State, p: Palette) -> El {
    let open = s.type_details;
    row()
        .key("ty-more")
        .w_full()
        .center_y()
        .gap(space::S2)
        .child(
            text("Case, lists, decoration, OpenType")
                .font(ui::control::micro_style())
                .color(c(p.text_dim))
                .grow(1.0),
        )
        .child(
            rune::icon(
                if open {
                    &ui::icon::CHEVRON_UP
                } else {
                    &ui::icon::CHEVRON
                },
                11.0,
            )
            .color(c(p.text_faint)),
        )
        .on_press(move |st: &mut crate::State| st.type_details = !open)
}

/// The case cells: as typed, upper, lower, capitalize. "As typed" is the
/// absence of the class, written as `normal-case` so it retires the others
/// through their conflict group, then never shown in the string.
fn case_row(p: Palette) -> El {
    let cell = |key: &'static str, icon: &'static rune::Icon, write: &'static str| {
        icon_cell(key, icon, false, p).on_press(move |st: &mut crate::State| st.set_type(write))
    };
    row()
        .key("ty-case")
        .w_full()
        .gap(space::S1)
        .child(cell("tc-none", &ui::icon::REMOVE, "normal-case"))
        .child(cell("tc-up", &ui::icon::UPPERCASE, "uppercase"))
        .child(cell("tc-low", &ui::icon::LOWERCASE, "lowercase"))
        .child(cell("tc-cap", &ui::icon::TITLE_CASE, "capitalize"))
}

/// The List cells (0045): none, bulleted, numbered, the three the parity
/// table names. One active cell, because the marker styles are a conflict
/// group; None is the absence of the family, never a fourth class shown.
fn list_row(run: &client::layout::TextRun, p: Palette) -> El {
    use typeset::list::Marker;
    let cell = |key: &'static str, icon: &'static rune::Icon, on: bool, write: &'static str| {
        icon_cell(key, icon, on, p).on_press(move |st: &mut crate::State| st.choose_list(write))
    };
    let marker = run.list.marker;
    row()
        .key("ty-list")
        .w_full()
        .gap(space::S1)
        .child(cell(
            "tli-none",
            &ui::icon::REMOVE,
            marker == Marker::None,
            "none",
        ))
        .child(cell(
            "tli-disc",
            &ui::icon::LIST_BULLET,
            marker == Marker::Disc,
            "disc",
        ))
        .child(cell(
            "tli-dec",
            &ui::icon::LIST_ORDERED,
            marker == Marker::Decimal,
            "decimal",
        ))
}

/// Decoration cells beside the figures dropdown.
fn decoration_figures_row(run: &client::layout::TextRun, p: Palette) -> El {
    let figures_current = if run.figures.tabular {
        "tabular-nums"
    } else if run.figures.proportional {
        "proportional-nums"
    } else if run.figures.lining {
        "lining-nums"
    } else if run.figures.oldstyle {
        "oldstyle-nums"
    } else {
        "default"
    };
    let figures_label = FIGURES
        .iter()
        .find(|(v, _)| *v == figures_current)
        .map_or("Default", |(_, l)| *l);
    row()
        .key("ty-deco")
        .w_full()
        .gap(space::S1)
        .child(
            icon_cell("td-none", &ui::icon::REMOVE, false, p)
                .on_press(|st: &mut crate::State| st.set_type("no-underline")),
        )
        .child(
            icon_cell(
                "td-under",
                &ui::icon::UNDERLINE,
                run.decorations.underline,
                p,
            )
            .on_press(|st: &mut crate::State| st.set_type("underline")),
        )
        .child(
            icon_cell(
                "td-strike",
                &ui::icon::STRIKETHROUGH,
                run.decorations.strike,
                p,
            )
            .on_press(|st: &mut crate::State| st.set_type("line-through")),
        )
        .child(el().key("td-gap").w(space::S2))
        .child(
            dropdown("ty-figs", figures_label, p, move |_st, tx| {
                let menu =
                    rune::PopupMenu::picker(FIGURES.iter().map(|(v, l)| (*v, *l)), figures_current);
                tx.popup_menu(menu, "ty-figs", |st: &mut crate::State, picked, _| {
                    if let Some(choice) = picked {
                        st.choose_figures(choice_str(choice));
                    }
                });
            })
            .grow(1.0),
        )
}

/// Whether the inspector's keyboard focus is on `field`.
fn is_focused(s: &crate::State, field: Field) -> bool {
    matches!(crate::inspector::focused(s), Some(Focus::Layout(f)) if f == field)
}

/// The field's shown value: the live number, or what is being typed into it.
fn shown(s: &crate::State, field: Field, live: impl Fn() -> String) -> String {
    if is_focused(s, field)
        && let Some(entry) = &s.field_entry
    {
        return format!("{entry}_");
    }
    live()
}

/// A pixel value without a trailing `.0`, one decimal where it matters.
fn fmt_px(px: f32) -> String {
    if (px - px.round()).abs() < 0.05 {
        format!("{}", px.round() as i64)
    } else {
        format!("{px:.1}")
    }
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
fn open(tx: &mut Tx, anchor: &'static str, items: Vec<(String, String)>, stem: &'static str) {
    let menu = rune::PopupMenu::picker(
        items
            .iter()
            .map(|(value, label)| (value.as_str(), label.as_str())),
        "",
    );
    tx.popup_menu(menu, anchor, move |st: &mut crate::State, picked, _| {
        if let Some(value) = picked {
            st.set_type(&format!("{stem}-{}", choice_str(value)));
        }
    });
}

/// The picked value as a `&str`, whatever string shape the menu hands back.
fn choice_str(picked: &str) -> &str {
    picked
}
