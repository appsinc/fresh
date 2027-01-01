//! The inspector's paint half: Fill, Stroke, the theme swatches, and Export.
//!
//! Split from `inspector_panel.rs` at the 800-line cap. The seam is a real
//! one: everything here is about colour and output, and what stays behind is
//! geometry — position, layout, alignment.

use client::Editor;
use rune::{El, col, el, row, text};
use ui::c;
use ui::control::body_style;
use ui::tokens::{Palette, space};

/// Element keys for the swatch rows. Same reason as `LAYOUT_KEYS`: Rune wants a
/// `&'static str` and the names come from the document.
const SWATCH_KEYS: &[&str] = &[
    "sw0", "sw1", "sw2", "sw3", "sw4", "sw5", "sw6", "sw7", "sw8", "sw9", "sw10", "sw11",
];

/// D-34's Export row: scale, format, and the button that writes the file.
///
/// One row rather than the artboard's list of three: v1 renders PNG and
/// nothing else, and a format dropdown with one entry plus an SVG row that
/// cannot run would be two dead controls dressed as settings. The scale menu
/// is real; the button asks where to save and rasterises the real node.
pub(super) fn export_group(p: Palette, name: &str, scale: u8) -> El {
    use ui::control::{Emphasis, NumField, button, num_field};
    let label = format!("Export {name}");
    col()
        .key("export")
        .w_full()
        .px(space::S5)
        .pb(space::S5)
        .gap(space::S3)
        .child(
            row()
                .key("ex-row")
                .w_full()
                .gap(space::S2)
                .child(
                    num_field(
                        "ex-scale",
                        &NumField {
                            value: match scale {
                                2 => "2x",
                                3 => "3x",
                                _ => "1x",
                            },
                            dropdown: true,
                            ..NumField::default()
                        },
                        p,
                    )
                    .on_press(|_st: &mut crate::State, tx: &mut rune::Tx| {
                        let menu =
                            rune::PopupMenu::picker([("1", "1x"), ("2", "2x"), ("3", "3x")], "");
                        tx.popup_menu(menu, "ex-scale", |st: &mut crate::State, picked, _| {
                            if let Some(value) = picked.and_then(|v| v.parse::<u8>().ok()) {
                                st.export_scale = value;
                                st.edits += 1;
                            }
                        });
                    })
                    .grow(1.0),
                )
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
        .child(
            button("ex-go", &label, Emphasis::Secondary, p)
                .w_full()
                .on_press(|st: &mut crate::State, tx: &mut rune::Tx| st.export_selection(tx)),
        )
}

/// The node's resolved fill: a swatch, its hex, and its alpha.
///
/// Resolved through the component library and the document's theme, which is
/// the same path the canvas takes, so the swatch and the rectangle on screen
/// cannot disagree.
pub(super) fn fill_group(
    p: Palette,
    editor: &Editor,
    node: crdt::NodeId,
    active: doc::Active,
    gradient_open: bool,
    image_open: bool,
    alt: Option<&rune::TextEdit>,
) -> El {
    let library = client::component::library(editor);
    let theme = crate::document::theme(editor);
    let rgba = client::paint::fill_with(editor, node, active, &library, &theme);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (r, g, b) = (byte(rgba[0]), byte(rgba[1]), byte(rgba[2]));
    // Which variable this node's fill names, so pressing the row can move it
    // to the next one the document actually has.
    let current = client::layout::classes_with(editor, node, active, &library, &theme)
        .accepted()
        .iter()
        .filter_map(|class| class.utility.strip_prefix("bg-"))
        // Only the solid colour: the gradient shape, its blend, the image
        // layer's url, fit and tile spellings, and bg-none all live in the
        // same namespace. Two captures caught two faces of the same defect
        // here: `000000 linear-to-r 0%`, then `000000 [url(assets/... 0%`.
        .rfind(|suffix| {
            !suffix.starts_with("linear")
                && !suffix.starts_with("radial")
                && !suffix.starts_with("conic")
                && !suffix.starts_with("blend-")
                && !suffix.starts_with("[url(")
                && !suffix.starts_with("repeat")
                && !suffix.starts_with("no-repeat")
                && !suffix.starts_with("cover")
                && !suffix.starts_with("contain")
                && !suffix.starts_with("center")
                && *suffix != "none"
        })
        .map(ToOwned::to_owned);
    ui::chrome::prop_group(
        "fill",
        vec![
            row()
                .key("fill-row")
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
                    text(current.clone().map_or_else(
                        || crate::document::EMPTY.to_owned(),
                        |token| format!("{r:02X}{g:02X}{b:02X}  {token}"),
                    ))
                    .font(ui::control::mono_label_style())
                    .color(c(if current.is_some() {
                        p.text
                    } else {
                        p.text_faint
                    }))
                    .grow(1.0),
                )
                .child(
                    text(format!("{}%", (rgba[3] * 100.0).round() as i32))
                        .font(ui::control::mono_label_style())
                        .color(c(p.text_dim)),
                )
                .child(
                    ui::control::icon_cell("fill-del", &ui::icon::REMOVE, false, p)
                        .on_press(|st: &mut crate::State| st.remove_fill()),
                )
                // D-31's picker, which the cycle stood in for.
                .on_press(move |st: &mut crate::State| {
                    st.open_picker(crate::picker::Target::Fill);
                }),
        ]
        .into_iter()
        .chain(gradient_rows(p, editor, node, active, gradient_open))
        .chain(super::image_panel::image_rows(
            p, editor, node, active, image_open, alt,
        ))
        .collect(),
    )
}

/// D-27's swatch list, from the **document's** variables.
///
/// `0013-v1-screens.md` D-27 is the theme and tokens panel: the `@theme` editor.
/// It drew `p.accent` and the rest of the editor's own palette, which is the
/// same defect the layer rail had before #26 one panel along: a panel showing
/// values nothing in the document holds.
///
/// Each swatch paints the value the **mode in force** resolves to, so the panel
/// and the canvas cannot disagree about what a token currently means.
pub(super) fn theme_swatches(p: Palette, editor: &Editor, active: doc::Active) -> El {
    let theme = crate::document::theme(editor);
    let mut list = col().key("th").w_full().px(space::S5).gap(space::S1);
    for (index, (name, value)) in crate::document::colour_tokens(&theme, active)
        .into_iter()
        .enumerate()
    {
        // The bare token, without the `--color-` the row prints.
        let token = name.strip_prefix("--color-").unwrap_or(&name).to_owned();
        // `srgb_u8` rather than a float constructor, because it names the
        // colour space, and the document's values are sRGB hex (D-065). The
        // round-trip through f32 is exact for anything that came from a byte.
        let swatch = client::paint::rgba(&value).unwrap_or(client::paint::NONE);
        let byte = |v: f32| (v * 255.0).round() as u8;
        list = list.child(
            row()
                .key(SWATCH_KEYS[index.min(SWATCH_KEYS.len() - 1)])
                .w_full()
                .center_y()
                .gap(space::S4)
                .h(24.0)
                .child(
                    el().key("s")
                        .size(14.0, 14.0)
                        .radius(4.0)
                        .fill(rune::Color::srgb_u8(
                            byte(swatch[0]),
                            byte(swatch[1]),
                            byte(swatch[2]),
                        ))
                        .border(1.0, c(p.line)),
                )
                .child(text(&name).font(body_style()).color(c(p.text_dim)))
                // The picker, on the variable this row names.
                .on_press(move |st: &mut crate::State| {
                    st.open_picker(crate::picker::Target::Token(token.clone()));
                }),
        );
    }
    list
}

/// D-31's gradient entry under the solid fill, with its Blend sub-row: the
/// kind and stop count as the artboard words them, the minus that takes the
/// whole image layer, and the bg-blend dropdown that composites the two
/// background layers in-shader (the full CSS set; both colours are in hand).
#[allow(clippy::too_many_lines)]
fn gradient_rows(
    p: Palette,
    editor: &Editor,
    node: crdt::NodeId,
    active: doc::Active,
    gradient_open: bool,
) -> Vec<El> {
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    let Some(gradient) = client::gradient::gradient_with(editor, node, active, &library, &theme)
    else {
        return Vec::new();
    };
    let kind = match gradient.kind {
        client::gradient::Kind::Linear { .. } | client::gradient::Kind::LinearCorner(_) => "Linear",
        client::gradient::Kind::Radial => "Radial",
        client::gradient::Kind::Conic { .. } => "Conic",
    };
    let label = format!("{kind} · {} stops", gradient.stops.len());
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let from = gradient
        .stops
        .first()
        .map_or([0.5, 0.5, 0.5, 1.0], |s| s.colour);
    let blend = layer_blend_word(client::gradient::bg_blend_with(
        editor, node, active, &library, &theme,
    ));
    vec![
        row()
            .key("grad-row")
            .w_full()
            .center_y()
            .gap(space::S3)
            .child(
                el().key("gsw")
                    .size(16.0, 16.0)
                    .radius(3.0)
                    .fill(rune::Color::srgba_u8(
                        byte(from[0]),
                        byte(from[1]),
                        byte(from[2]),
                        255,
                    ))
                    .border(1.0, c(p.line)),
            )
            .child(
                text(label)
                    .font(ui::control::body_style())
                    .color(c(p.text))
                    .grow(1.0),
            )
            .child(
                ui::control::icon_cell("grad-del", &ui::icon::REMOVE, false, p)
                    .on_press(|st: &mut crate::State| st.remove_gradient()),
            )
            .on_press(|st: &mut crate::State| st.gradient_open = !st.gradient_open),
        gradient_editor(p, &gradient, gradient_open),
        row()
            .key("grad-blend")
            .w_full()
            .center_y()
            .gap(space::S3)
            .child(
                text("Blend")
                    .font(ui::control::label_style())
                    .color(c(p.text_faint)),
            )
            .child(
                row()
                    .key("grad-blend-pick")
                    .grow(1.0)
                    .h(24.0)
                    .center_y()
                    .px(space::S3)
                    .gap(space::S3)
                    .radius(ui::tokens::radius::CONTROL)
                    .fill(c(p.well))
                    .child(
                        text(blend)
                            .font(ui::control::body_style())
                            .color(c(p.text))
                            .grow(1.0),
                    )
                    .child(rune::icon(&ui::icon::CHEVRON, 9.0).color(c(p.text_faint)))
                    .on_press(move |_st: &mut crate::State, tx: &mut rune::Tx| {
                        let menu = rune::PopupMenu::picker(LAYER_BLENDS.iter().copied(), blend);
                        tx.popup_menu(
                            menu,
                            "grad-blend-pick",
                            |st: &mut crate::State, picked, _| {
                                if let Some(choice) = picked {
                                    st.choose_layer_blend(choice);
                                }
                            },
                        );
                    }),
            ),
    ]
}

/// The bg-blend menu, every mode the shader composites. The ids are the
/// class suffixes; the labels are Figma's words.
const LAYER_BLENDS: [(&str, &str); 16] = [
    ("normal", "Normal"),
    ("multiply", "Multiply"),
    ("screen", "Screen"),
    ("overlay", "Overlay"),
    ("darken", "Darken"),
    ("lighten", "Lighten"),
    ("color-dodge", "Colour dodge"),
    ("color-burn", "Colour burn"),
    ("hard-light", "Hard light"),
    ("soft-light", "Soft light"),
    ("difference", "Difference"),
    ("exclusion", "Exclusion"),
    ("hue", "Hue"),
    ("saturation", "Saturation"),
    ("color", "Colour"),
    ("luminosity", "Luminosity"),
];

/// The word the Blend row shows for a resolved layer blend.
fn layer_blend_word(blend: client::gradient::LayerBlend) -> &'static str {
    use client::gradient::LayerBlend as B;
    match blend {
        B::Normal => "Normal",
        B::Multiply => "Multiply",
        B::Screen => "Screen",
        B::Overlay => "Overlay",
        B::Darken => "Darken",
        B::Lighten => "Lighten",
        B::ColorDodge => "Colour dodge",
        B::ColorBurn => "Colour burn",
        B::HardLight => "Hard light",
        B::SoftLight => "Soft light",
        B::Difference => "Difference",
        B::Exclusion => "Exclusion",
        B::Hue => "Hue",
        B::Saturation => "Saturation",
        B::Color => "Colour",
        B::Luminosity => "Luminosity",
    }
}

/// The gradient editor under its entry: the kind menu, the angle, and one
/// row per stop with its swatch and position. Empty while closed.
fn gradient_editor(p: Palette, gradient: &client::gradient::Gradient, open: bool) -> El {
    if !open {
        return col().key("grad-edit");
    }
    let kind_word = match gradient.kind {
        client::gradient::Kind::Linear { .. } | client::gradient::Kind::LinearCorner(_) => "linear",
        client::gradient::Kind::Radial => "radial",
        client::gradient::Kind::Conic { .. } => "conic",
    };
    let angle = match gradient.kind {
        client::gradient::Kind::Linear { angle } => Some(angle),
        client::gradient::Kind::Conic { from } => Some(from),
        // A corner's angle depends on the box; the field shows the editor
        // writing an explicit angle instead.
        client::gradient::Kind::LinearCorner(_) => Some(0.0),
        client::gradient::Kind::Radial => None,
    };
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;

    let mut editor_col = col().key("grad-edit").w_full().gap(space::S2).child(
        row()
            .key("grad-kind-row")
            .w_full()
            .gap(space::S3)
            .child(
                row()
                    .key("grad-kind")
                    .grow(1.0)
                    .h(24.0)
                    .center_y()
                    .px(space::S3)
                    .gap(space::S3)
                    .radius(ui::tokens::radius::CONTROL)
                    .fill(c(p.well))
                    .child(
                        text(match kind_word {
                            "linear" => "Linear",
                            "radial" => "Radial",
                            _ => "Conic",
                        })
                        .font(ui::control::body_style())
                        .color(c(p.text))
                        .grow(1.0),
                    )
                    .child(rune::icon(&ui::icon::CHEVRON, 9.0).color(c(p.text_faint)))
                    .on_press(move |_st: &mut crate::State, tx: &mut rune::Tx| {
                        let menu = rune::PopupMenu::picker(
                            [
                                ("linear", "Linear"),
                                ("radial", "Radial"),
                                ("conic", "Conic"),
                            ],
                            kind_word,
                        );
                        tx.popup_menu(menu, "grad-kind", |st: &mut crate::State, picked, _| {
                            if let Some(choice) = picked {
                                st.choose_gradient_kind(choice);
                            }
                        });
                    }),
            )
            .children(angle.map(|degrees| {
                row()
                    .key("grad-angle")
                    .w(72.0)
                    .h(24.0)
                    .center_y()
                    .px(space::S3)
                    .gap(space::S2)
                    .radius(ui::tokens::radius::CONTROL)
                    .fill(c(p.well))
                    .child(rune::icon(&ui::icon::ANGLE, 11.0).color(c(p.text_faint)))
                    .child(
                        text(format!("{}\u{00B0}", degrees.round() as i32))
                            .font(ui::control::mono_label_style())
                            .color(c(p.text))
                            .grow(1.0),
                    )
                    .on_press(move |st: &mut crate::State| {
                        st.set_gradient_angle(degrees + 15.0);
                    })
                    .on_drag(
                        move |st: &mut crate::State, d: &mut rune::Drag, _tx: &mut rune::Tx| {
                            if d.phase == rune::Phase::Down {
                                d.data = degrees;
                            }
                            if d.phase == rune::Phase::Move {
                                st.set_gradient_angle(d.data + d.dx);
                            }
                        },
                    )
            })),
    );

    for (at, stop) in gradient.stops.iter().enumerate() {
        let position = (stop.position * 100.0).round();
        let label = match at {
            0 => "From",
            1 if gradient.stops.len() == 3 => "Via",
            _ => "To",
        };
        // The stop index the write targets: via only exists in a three-stop
        // run, so the last stop is always index 2 in the class vocabulary.
        let index = if label == "From" {
            0
        } else if label == "Via" {
            1
        } else {
            2
        };
        editor_col = editor_col.child(
            row()
                .key(format!("grad-stop-{at}"))
                .w_full()
                .h(26.0)
                .center_y()
                .gap(space::S3)
                .child(
                    el().key("ssw")
                        .size(14.0, 14.0)
                        .radius(3.0)
                        .fill(rune::Color::srgba_u8(
                            byte(stop.colour[0]),
                            byte(stop.colour[1]),
                            byte(stop.colour[2]),
                            255,
                        ))
                        .border(1.0, c(p.line))
                        .on_press(move |st: &mut crate::State| {
                            st.open_picker(crate::picker::Target::Stop(index));
                        }),
                )
                .child(
                    text(label)
                        .font(ui::control::label_style())
                        .color(c(p.text_faint))
                        .grow(1.0),
                )
                .child(
                    row()
                        .key("spos")
                        .w(64.0)
                        .h(22.0)
                        .center_y()
                        .px(space::S3)
                        .radius(ui::tokens::radius::CONTROL)
                        .fill(c(p.well))
                        .child(
                            text(format!("{position}%"))
                                .font(ui::control::mono_label_style())
                                .color(c(p.text))
                                .grow(1.0),
                        )
                        .on_press(move |st: &mut crate::State| {
                            st.set_stop_position(index, position + 5.0);
                        })
                        .on_drag(
                            move |st: &mut crate::State, d: &mut rune::Drag, _tx: &mut rune::Tx| {
                                if d.phase == rune::Phase::Down {
                                    d.data = position;
                                }
                                if d.phase == rune::Phase::Move {
                                    st.set_stop_position(index, d.data + d.dx);
                                }
                            },
                        ),
                ),
        );
    }
    editor_col
}
