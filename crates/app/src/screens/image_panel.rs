//! D-31's image entry under the fills (0045): the row, the Fit well, and
//! the 9-position grid Crop uses.
//!
//! The same shape as the gradient rows beside it: an entry that opens an
//! editor, a minus that takes the whole family in every variant, and every
//! value read through `client::image` so the row and the canvas cannot
//! disagree about what the fill is doing.
//!
//! Built on the designed idioms (the gradient entry, the well-and-popup
//! picker, `icon_cell`) while the Paper bridge is down; the entry's
//! thumbnail and the grid want a design pass against the D-31 artboard.

use client::Editor;
use client::image::{Fit, ImageFill};
use rune::{El, col, el, row, text};
use ui::c;
use ui::tokens::{Palette, space};

/// The image fill's rows for `fill_group`: the entry, and the editor when
/// it is open. Empty for the usual node with no image.
pub(super) fn image_rows(
    p: Palette,
    editor: &Editor,
    node: crdt::NodeId,
    active: doc::Active,
    open: bool,
    alt: Option<&rune::TextEdit>,
) -> Vec<El> {
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    let Some(fill) = client::image::fill_with(editor, node, active, &library, &theme) else {
        return Vec::new();
    };
    let (_, word) = fit_choice(&fill);
    let mut rows = vec![
        row()
            .key("img-row")
            .w_full()
            .center_y()
            .gap(space::S3)
            // A well with the image glyph where the gradient draws its
            // swatch: the row says what it is without re-decoding the
            // asset. The artboard may want the texture itself here.
            .child(
                el().key("isw")
                    .size(16.0, 16.0)
                    .radius(3.0)
                    .fill(c(p.well))
                    .border(1.0, c(p.line))
                    .center()
                    .child(rune::icon(&ui::icon::IMAGE, 10.0).color(c(p.text_dim))),
            )
            .child(
                text(format!("Image \u{00B7} {word}"))
                    .font(ui::control::body_style())
                    .color(c(p.text))
                    .grow(1.0),
            )
            .child(
                ui::control::icon_cell("img-del", &ui::icon::REMOVE, false, p)
                    .on_press(|st: &mut crate::State| st.remove_image()),
            )
            .on_press(|st: &mut crate::State| {
                st.image_open = !st.image_open;
                st.edits += 1;
            }),
        image_editor(p, &fill, open),
    ];
    // The accessibility row the roadmap names (0045): `prop:alt`, the same
    // property `place_image` writes. One live input, bound to the state's
    // own field; the sync in `images.rs` moves it into the document.
    if let Some(edit) = alt {
        rows.push(
            row()
                .key("img-alt-row")
                .w_full()
                .center_y()
                .gap(space::S3)
                .child(
                    text("Alt text")
                        .font(ui::control::label_style())
                        .color(c(p.text_faint)),
                )
                .child(ui::control::field_shell(
                    "img-alt",
                    p,
                    ui::control::input(edit, "Describe the image", p)
                        .on_edit(|st: &mut crate::State| &mut st.alt_field),
                )),
        );
    }
    rows
}

/// The well's id and the word the row prints, from the resolved fill.
///
/// Tile outranks the fit word because it changes what the eye sees most.
/// The stretch default (no fit keyword) reads as Fill: it is what pressing
/// Fill writes a real keyword for, and `scale-down` reads as Fit, its
/// nearest meaning.
fn fit_choice(fill: &ImageFill) -> (&'static str, &'static str) {
    if fill.tile {
        return ("tile", "Tile");
    }
    match fill.fit {
        Fit::Cover | Fit::Fill => ("fill", "Fill"),
        Fit::Contain | Fit::ScaleDown => ("fit", "Fit"),
        Fit::None => ("crop", "Crop"),
    }
}

/// The editor under the entry: the Fit well, and the position grid while
/// the fit is Crop. Empty while closed, like the gradient editor.
fn image_editor(p: Palette, fill: &ImageFill, open: bool) -> El {
    if !open {
        return col().key("img-edit");
    }
    let (current, word) = fit_choice(fill);
    let mut editor = col().key("img-edit").w_full().gap(space::S2).child(
        row()
            .key("img-fit-row")
            .w_full()
            .center_y()
            .gap(space::S3)
            .child(
                text("Fit")
                    .font(ui::control::label_style())
                    .color(c(p.text_faint)),
            )
            .child(
                row()
                    .key("img-fit")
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
                        let menu = rune::PopupMenu::picker(
                            [
                                ("fill", "Fill"),
                                ("fit", "Fit"),
                                ("crop", "Crop"),
                                ("tile", "Tile"),
                            ],
                            current,
                        );
                        tx.popup_menu(menu, "img-fit", |st: &mut crate::State, picked, _| {
                            if let Some(choice) = picked {
                                st.choose_image_fit(choice);
                            }
                        });
                    }),
            ),
    );
    if fill.fit == Fit::None && !fill.tile {
        editor = editor.child(position_grid(p, fill.position));
    }
    editor
}

/// The nine positions, row-major, with each cell's keyword and fractions.
const POSITIONS: [(&str, &str, [f32; 2]); 9] = [
    ("img-pos-0", "top-left", [0.0, 0.0]),
    ("img-pos-1", "top", [0.5, 0.0]),
    ("img-pos-2", "top-right", [1.0, 0.0]),
    ("img-pos-3", "left", [0.0, 0.5]),
    ("img-pos-4", "center", [0.5, 0.5]),
    ("img-pos-5", "right", [1.0, 0.5]),
    ("img-pos-6", "bottom-left", [0.0, 1.0]),
    ("img-pos-7", "bottom", [0.5, 1.0]),
    ("img-pos-8", "bottom-right", [1.0, 1.0]),
];

/// Crop's 9-position grid: a 3 x 3 of pressable cells, the standing
/// position lit the way the breakpoint chip lights. Wants a design pass:
/// no artboard draws this control yet.
fn position_grid(p: Palette, position: [f32; 2]) -> El {
    let mut grid = col().key("img-pos").gap(space::S1);
    for row_at in 0..3 {
        let mut cells = row().key(format!("img-pos-r{row_at}")).gap(space::S1);
        for col_at in 0..3 {
            let (key, keyword, at) = POSITIONS[row_at * 3 + col_at];
            let lit = (at[0] - position[0]).abs() < 0.01 && (at[1] - position[1]).abs() < 0.01;
            cells = cells.child(
                el().key(key)
                    .size(18.0, 18.0)
                    .radius(3.0)
                    .fill(c(if lit { p.accent } else { p.well }))
                    .border(1.0, c(p.line))
                    .on_press(move |st: &mut crate::State| st.set_image_position(keyword)),
            );
        }
        grid = grid.child(cells);
    }
    grid
}
