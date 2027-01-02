//! The inspector's Layout grid section: one row per grid on the selected
//! frame, the part editor under whichever row is open, and the + menu.
//!
//! Follows the Effects section's idioms row for row (the designed shape the
//! in-repo panels share); the Paper artboard for this section was
//! unreachable when it was built, which is flagged in the todo rather than
//! guessed around. Everything writes through `crate::layout_grid`, so the
//! panel, the canvas overlay and MCP read one property.

use rune::{El, col, el, row, text};
use ui::c;
use ui::tokens::{Palette, space};

use client::Editor;
use doc::chrome::GridKind;

use crate::layout_grid::GridPart;

/// The + control for the header: a menu, because the section can grow
/// columns, rows or a uniform grid and a bare + would have to guess.
pub(super) fn grid_add(p: Palette) -> El {
    ui::control::icon_cell("lg-add", &ui::icon::ADD, false, p).on_press(
        move |_st: &mut crate::State, tx: &mut rune::Tx| {
            let menu = rune::PopupMenu::new()
                .item(rune::PopupItem::new("cols", "Columns"))
                .item(rune::PopupItem::new("rows", "Rows"))
                .item(rune::PopupItem::new("grid", "Grid"));
            tx.popup_menu(
                menu,
                "lg-add",
                |st: &mut crate::State, picked, _| match picked {
                    Some("cols") => st.add_layout_grid(GridKind::Columns(12)),
                    Some("rows") => st.add_layout_grid(GridKind::Rows(5)),
                    Some("grid") => st.add_layout_grid(GridKind::Uniform(8)),
                    _ => {}
                },
            );
        },
    )
}

/// The section body: one row per grid, the part editor under the open one.
/// `None` when the frame has no grids, so the header stands alone.
pub(super) fn grid_group(
    p: Palette,
    editor: &Editor,
    node: crdt::NodeId,
    grid_open: Option<usize>,
) -> Option<El> {
    let grids = editor
        .document()
        .get(node, crate::guides::LAYOUT_GRID_KEY)
        .map(|value| doc::chrome::parse_layout_grids(&doc::jsx::unquote(value)))
        .unwrap_or_default();
    if grids.is_empty() {
        return None;
    }
    let mut body = col()
        .key("lg-body")
        .w_full()
        .gap(space::S2)
        .px(10.0)
        .pb(10.0);
    for (i, grid) in grids.iter().enumerate() {
        body = body.child(grid_row(p, i, grid, grid_open));
        if grid_open == Some(i) {
            body = body.child(part_editor(p, i, grid));
        }
    }
    Some(body)
}

/// One grid row: the kind, the artboard's mono summary, the swatch, the
/// minus. Pressing the row opens its part editor.
fn grid_row(p: Palette, i: usize, grid: &doc::chrome::LayoutGrid, open: Option<usize>) -> El {
    let (label, summary) = match grid.kind {
        GridKind::Columns(n) => (
            "Columns",
            format!("{n} \u{00B7} {} \u{00B7} {}", grid.gutter, grid.margin),
        ),
        GridKind::Rows(n) => (
            "Rows",
            format!("{n} \u{00B7} {} \u{00B7} {}", grid.gutter, grid.margin),
        ),
        GridKind::Uniform(size) => ("Grid", format!("{size}px")),
    };
    let mut item = row()
        .key(format!("lg-row-{i}"))
        .w_full()
        .h(28.0)
        .center_y()
        .gap(space::S3)
        .px(space::S3)
        .radius(ui::tokens::radius::CONTROL)
        .child(rune::icon(&ui::icon::FORWARD, 9.0).color(c(p.text_faint)))
        .child(
            text(label)
                .font(ui::control::body_style())
                .color(c(p.text))
                .grow(1.0),
        )
        .child(
            text(summary)
                .font(ui::control::mono_label_style())
                .color(c(p.text_faint)),
        )
        .child(
            // The grid's colour, stepped through the preset ring on press,
            // the way a token swatch cycles (D-27). Shown opaque: a 10%
            // wash on a 14-point square reads as an empty well.
            el().key(format!("lg-sw-{i}"))
                .size(14.0, 14.0)
                .radius(3.0)
                .fill(rune::Color::srgba_u8(
                    grid.colour[0],
                    grid.colour[1],
                    grid.colour[2],
                    255,
                ))
                .border(1.0, c(p.line))
                .on_press(move |st: &mut crate::State| st.cycle_grid_colour(i)),
        )
        .child(
            ui::control::icon_cell(&format!("lg-del-{i}"), &ui::icon::REMOVE, false, p)
                .on_press(move |st: &mut crate::State| st.remove_layout_grid(i)),
        )
        .on_press(move |st: &mut crate::State| {
            st.grid_open = if st.grid_open == Some(i) {
                None
            } else {
                Some(i)
            };
        });
    if open == Some(i) {
        item = item.fill(c(p.well));
    }
    item
}

/// The part editor: the grid's numbers as wells that step on press and
/// scrub on drag, like a shadow part. A uniform grid has one number.
fn part_editor(p: Palette, i: usize, grid: &doc::chrome::LayoutGrid) -> El {
    let cell = |key: String, letters: &'static str, part: GridPart, value: f32| {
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
                text(letters)
                    .font(ui::control::label_style())
                    .color(c(p.text_faint)),
            )
            .child(
                text(format!("{}", value.round() as i32))
                    .font(ui::control::mono_label_style())
                    .color(c(p.text))
                    .grow(1.0),
            )
            .on_press(move |st: &mut crate::State| {
                st.set_grid_part(i, part, value + 1.0);
            })
            .on_drag(
                move |st: &mut crate::State, d: &mut rune::Drag, _tx: &mut rune::Tx| {
                    if d.phase == rune::Phase::Down {
                        d.data = value;
                    }
                    if d.phase == rune::Phase::Move {
                        st.set_grid_part(i, part, (d.data + d.dx).round());
                    }
                },
            )
    };
    let editor = col().key(format!("lg-edit-{i}")).w_full().gap(space::S2);
    match grid.kind {
        GridKind::Uniform(size) => editor.child(
            row()
                .key(format!("lg-u-{i}"))
                .w_full()
                .gap(space::S3)
                .child(cell(
                    format!("lg-size-{i}"),
                    "Size",
                    GridPart::Count,
                    f32::from(size),
                )),
        ),
        GridKind::Columns(n) | GridKind::Rows(n) => editor
            .child(
                row()
                    .key(format!("lg-cg-{i}"))
                    .w_full()
                    .gap(space::S3)
                    .child(cell(
                        format!("lg-count-{i}"),
                        "Count",
                        GridPart::Count,
                        f32::from(n),
                    ))
                    .child(cell(
                        format!("lg-gutter-{i}"),
                        "Gutter",
                        GridPart::Gutter,
                        f32::from(grid.gutter),
                    )),
            )
            .child(
                row()
                    .key(format!("lg-m-{i}"))
                    .w_full()
                    .gap(space::S3)
                    .child(cell(
                        format!("lg-margin-{i}"),
                        "Margin",
                        GridPart::Margin,
                        f32::from(grid.margin),
                    )),
            ),
    }
}
