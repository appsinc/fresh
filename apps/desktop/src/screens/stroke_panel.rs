//! D-31's Stroke section: the colour row, width and sides, and the style
//! well that picks Solid, Dashed or Dotted.
//!
//! Split from `paint_panel.rs` at the 800-line cap. The seam is real: this
//! file is about the border, and what stays behind is fill and output.

use client::Editor;
use rune::{El, col, el, row, text};
use ui::c;
use ui::tokens::{Palette, space};

/// The `+` on the Stroke header when there is none, which is how a stroke
/// starts: D-31's artboard puts creation on the header, like Fill's.
pub(super) fn stroke_header_control(
    p: Palette,
    editor: &Editor,
    node: crdt::NodeId,
    active: doc::Active,
) -> Option<El> {
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    if client::paint::stroke_with(editor, node, active, &library, &theme).is_some() {
        return None;
    }
    Some(
        ui::control::icon_cell("st-add", &ui::icon::ADD, false, p).on_press(
            |st: &mut crate::State| {
                // `line` is what every seeded theme calls its hairline; the
                // first colour the theme has otherwise. A stroke with no
                // colour would be currentColor, which on a filled frame is
                // usually invisible ink-on-ink.
                let theme = crate::document::theme(&st.doc.editor);
                let token = theme
                    .get(doc::theme::Namespace::Color, "line")
                    .map(|_| "line".to_owned())
                    .or_else(|| {
                        theme
                            .names(doc::theme::Namespace::Color)
                            .first()
                            .map(|name| (*name).to_owned())
                    });
                if let Some(token) = token {
                    st.set_stroke_token(&token);
                }
            },
        ),
    )
}

/// The stroke's own row: swatch, value, token, and the way to remove it.
pub(super) fn stroke_group(
    p: Palette,
    editor: &Editor,
    node: crdt::NodeId,
    active: doc::Active,
    stroke_unlinked: bool,
) -> El {
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    let Some((colour, _)) = client::paint::stroke_with(editor, node, active, &library, &theme)
    else {
        return col().key("st-none");
    };
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (r, g, b) = (byte(colour[0]), byte(colour[1]), byte(colour[2]));
    let token = {
        let classes = client::layout::classes_with(editor, node, active, &library, &theme);
        classes
            .accepted()
            .iter()
            .rev()
            .filter_map(|class| class.utility.strip_prefix("border-"))
            .find(|t| theme.get(doc::theme::Namespace::Color, t).is_some())
            .map(ToOwned::to_owned)
    };
    ui::chrome::prop_group(
        "stroke",
        vec![
            row()
                .key("stroke-row")
                .w_full()
                .center_y()
                .gap(space::S3)
                .child(
                    el().key("sw")
                        .size(16.0, 16.0)
                        .radius(3.0)
                        .fill(rune::Color::srgba_u8(r, g, b, 255))
                        .border(1.0, c(p.line)),
                )
                .child(
                    text(token.map_or_else(
                        || format!("{r:02X}{g:02X}{b:02X}"),
                        |t| format!("{r:02X}{g:02X}{b:02X}  {t}"),
                    ))
                    .font(ui::control::mono_label_style())
                    .color(c(p.text))
                    .grow(1.0),
                )
                .child(
                    ui::control::icon_cell("st-del", &ui::icon::REMOVE, false, p)
                        .on_press(|st: &mut crate::State| st.remove_stroke()),
                )
                .on_press(|st: &mut crate::State| {
                    st.open_picker(crate::picker::Target::Stroke);
                }),
            stroke_controls(p, editor, node, stroke_unlinked),
        ],
    )
}

/// D-31's second stroke row: the width, the style, and the position.
///
/// W is live and writes the uniform border width (per-side widths render
/// already; their popover ships with its Paper design). Style picks Solid,
/// Dashed or Dotted, which the dash renderer draws for real. Position is
/// Inside for good: CSS borders are inside, and a control pretending
/// otherwise would serialise a lie; it carries that reason as help text.
fn stroke_controls(p: Palette, editor: &Editor, node: crdt::NodeId, stroke_unlinked: bool) -> El {
    use ui::control::{Lead, NumField};
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    let widths = client::paint::stroke_with(editor, node, doc::Active::light(), &library, &theme)
        .map(|(_, w)| w)
        .unwrap_or([0.0; 4]);
    let uniform = widths.iter().all(|w| (w - widths[0]).abs() < 0.01);
    let open = stroke_unlinked || !uniform;
    // Mixed two ways: four sides disagreeing on one node, or the selection's
    // nodes disagreeing with each other. The word is the same because the
    // meaning is: no single number is the truth of what is selected.
    let across = crate::batch::mixed(editor, crate::inspector::Field::StrokeWidth);
    let shown = if uniform && !across {
        format!("{}", widths[0].round() as i32)
    } else {
        "Mixed".to_owned()
    };
    let well = |key: &'static str, word: &'static str, reason: &'static str| {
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
                text(word)
                    .font(ui::control::body_style())
                    .color(c(p.text_dim))
                    .grow(1.0),
            )
            .child(rune::icon(&ui::icon::CHEVRON, 9.0).color(c(p.text_faint)))
            .help(reason)
    };
    // D-29b's sides toggle, lit while the popover edits per side. Closing
    // over disagreeing sides is a real edit: the top value wins (the
    // corners bargain), made in toggle_stroke_sides.
    let mut sides_toggle = row()
        .key("f-stroke-sides")
        .center()
        .size(22.0, 22.0)
        .radius(ui::tokens::radius::CONTROL)
        .child(rune::icon(&ui::icon::STROKE_SIDES, 11.0).color(c(if open {
            p.text
        } else {
            p.text_dim
        })))
        .on_press(|st: &mut crate::State| st.toggle_stroke_sides());
    if open {
        sides_toggle = sides_toggle.fill(c(p.well));
    }

    let mut out = col()
        .key("stroke-controls-block")
        .w_full()
        .gap(space::S2)
        .child(
            row()
                .key("stroke-controls")
                .w_full()
                .gap(space::S3)
                .child(
                    row()
                        .key("st-w-slot")
                        .w(72.0)
                        .h(24.0)
                        .child(super::inspector_panel::stepper(
                            "f-stw",
                            &NumField {
                                lead: Lead::Letter("W"),
                                value: &shown,
                                ..NumField::default()
                            },
                            crate::inspector::Field::StrokeWidth,
                            p,
                        )),
                )
                .child(sides_toggle)
                .child(style_well(p, editor, node))
                .child(well(
                    "st-pos",
                    "Inside",
                    "CSS borders are inside the box; Centre and Outside have no faithful serialisation.",
                )),
        );
    if open {
        use crate::inspector::Field;
        let cell = |key: &'static str, letters: &'static str, which: Field, value: f32| {
            super::inspector_panel::stepper(
                key,
                &NumField {
                    lead: Lead::Letter(letters),
                    value: &format!("{}", value.round() as i32),
                    ..NumField::default()
                },
                which,
                p,
            )
        };
        out = out
            .child(
                row()
                    .key("st-sides-top")
                    .w_full()
                    .gap(space::S3)
                    .child(cell("f-st-t", "T", Field::StrokeTop, widths[0]))
                    .child(cell("f-st-r", "R", Field::StrokeRight, widths[1])),
            )
            .child(
                row()
                    .key("st-sides-bottom")
                    .w_full()
                    .gap(space::S3)
                    .child(cell("f-st-b", "B", Field::StrokeBottom, widths[2]))
                    .child(cell("f-st-l", "L", Field::StrokeLeft, widths[3])),
            );
    }
    out
}

/// The stroke style well: Solid, Dashed or Dotted, which the renderer
/// draws for real. The menu lists exactly what serialises; Figma's dash
/// pattern and cap controls have no class to live in and stay off it.
fn style_well(p: Palette, editor: &Editor, node: crdt::NodeId) -> El {
    use client::paint::StrokeStyle;
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    let style =
        client::paint::stroke_style_with(editor, node, doc::Active::light(), &library, &theme);
    let word = match style {
        StrokeStyle::Solid => "Solid",
        StrokeStyle::Dashed => "Dashed",
        StrokeStyle::Dotted => "Dotted",
    };
    const STYLES: [(&str, &str); 3] = [
        ("solid", "Solid"),
        ("dashed", "Dashed"),
        ("dotted", "Dotted"),
    ];
    row()
        .key("st-style")
        .grow(1.0)
        .h(24.0)
        .center_y()
        .px(space::S3)
        .gap(space::S3)
        .radius(ui::tokens::radius::CONTROL)
        .fill(c(p.well))
        .child(
            text(word)
                .font(ui::control::body_style())
                .color(c(p.text))
                .grow(1.0),
        )
        .child(rune::icon(&ui::icon::CHEVRON, 9.0).color(c(p.text_faint)))
        .on_press(move |_st: &mut crate::State, tx: &mut rune::Tx| {
            let menu = rune::PopupMenu::picker(STYLES.iter().copied(), word);
            tx.popup_menu(menu, "st-style", |st: &mut crate::State, picked, _| {
                if let Some(choice) = picked {
                    st.set_stroke_style(choice);
                }
            });
        })
}
