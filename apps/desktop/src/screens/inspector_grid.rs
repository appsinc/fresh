//! D-054's Grid mode: the layout section when the frame is a grid, and the
//! child row a grid parent gives its children.
//!
//! Its own file beside `inspector_layout.rs` for the 800-line cap, along the
//! seam the mode itself draws. The controls follow the designed idioms the
//! auto layout section established (segments in a well, steppers with letter
//! leads, the checkbox row): the Paper file was unreachable this session, so
//! the artboard comparison is still owed; see the todo.

use rune::{El, col, row};
use ui::control::{Lead, NumField};
use ui::tokens::{Palette, space};

use super::inspector_layout::{check_row, padding_section};
use super::inspector_panel::stepper;
use crate::inspector::Field;
use client::Editor;

/// The grid body of the layout section: mode segments above (drawn by the
/// caller, shared with flex), then tracks, gap, the fit-columns pair,
/// padding and sizing.
#[allow(clippy::too_many_arguments)]
pub(crate) fn grid_rows(
    p: Palette,
    layout: &doc::layout::Layout,
    field: usize,
    offset: usize,
    entry: Option<&str>,
    padding_unlinked: bool,
    mixed_padding: bool,
) -> Vec<El> {
    use doc::layout::GridTracks;
    let focused = |index: usize| index + offset == field;
    let value = |index: usize, shown: String| {
        if let (Some(entry), true) = (entry, focused(index)) {
            return format!("{entry}_");
        }
        shown
    };

    let cols_shown = value(
        31,
        match layout.grid_cols {
            Some(GridTracks::Count(n)) => format!("{n}"),
            Some(GridTracks::AutoFit(_)) => "Fit".to_owned(),
            None => "Auto".to_owned(),
        },
    );
    let rows_shown = value(
        32,
        match layout.grid_rows {
            Some(GridTracks::Count(n)) => format!("{n}"),
            _ => "Auto".to_owned(),
        },
    );
    let fit_min = match layout.grid_cols {
        Some(GridTracks::AutoFit(px)) => Some(px),
        _ => None,
    };

    let mut out = vec![
        row()
            .key("grid-tracks")
            .w_full()
            .gap(space::S3)
            .child(stepper(
                "f-cols",
                &NumField {
                    lead: Lead::Letter("Cols"),
                    value: &cols_shown,
                    focused: focused(31),
                    ..NumField::default()
                },
                Field::GridCols,
                p,
            ))
            .child(stepper(
                "f-rows",
                &NumField {
                    lead: Lead::Letter("Rows"),
                    value: &rows_shown,
                    focused: focused(32),
                    ..NumField::default()
                },
                Field::GridRows,
                p,
            )),
        row().key("grid-gap").w_full().h(24.0).child(stepper(
            "f-gap",
            &NumField {
                lead: Lead::Glyph(&ui::icon::GAP),
                value: &value(1, number(layout.gap.0)),
                focused: focused(1),
                ..NumField::default()
            },
            Field::Gap,
            p,
        )),
    ];

    // "Fit columns, min width N": the auto-fit template as a designer reads
    // it. The toggle swaps the family between a count and the template; the
    // Min W stepper exists only while the template stands, because a minimum
    // with nothing reading it would be an invented value.
    let mut fit = vec![
        check_row("f-fit", "Fit columns", fit_min.is_some(), p)
            .on_press(|st: &mut crate::State| st.toggle_fit_columns()),
    ];
    if let Some(min) = fit_min {
        let min_shown = value(33, format!("{:.0}", min.round()));
        fit.push(row().key("grid-fit-min").w_full().h(24.0).child(stepper(
            "f-fitmin",
            &NumField {
                lead: Lead::Letter("Min W"),
                value: &min_shown,
                focused: focused(33),
                ..NumField::default()
            },
            Field::FitMin,
            p,
        )));
    }
    out.push(col().key("grid-fit").w_full().gap(space::S2).children(fit));

    out.push(padding_section(
        layout,
        field,
        offset,
        entry,
        padding_unlinked,
        mixed_padding,
        p,
    ));
    out
}

/// The child row a grid parent earns: span steppers and the Place well,
/// the grid answer to D-29b's Self and Order. `None` when the parent is
/// not a grid, because a span with no tracks to span means nothing.
pub(crate) fn grid_child_row(
    editor: &Editor,
    node: crdt::NodeId,
    layout: &doc::layout::Layout,
    field: usize,
    offset: usize,
    entry: Option<&str>,
    p: Palette,
) -> Option<El> {
    use doc::layout::{Place, Span};
    if !super::inspector_layout::parent_is_grid(editor, node) {
        return None;
    }
    let span_word = |span: Option<Span>| match span {
        Some(Span::Count(n)) => format!("{n}"),
        Some(Span::Full) => "Full".to_owned(),
        None => "Auto".to_owned(),
    };
    let shown = |index: usize, word: String| {
        if let (Some(entry), true) = (entry, index + offset == field) {
            return format!("{entry}_");
        }
        word
    };
    let col_shown = shown(34, span_word(layout.col_span));
    let row_shown = shown(35, span_word(layout.row_span));

    let place_word = match layout.place_self {
        None => "Auto",
        Some(Place::Start) => "Start",
        Some(Place::Center) => "Centre",
        Some(Place::End) => "End",
        Some(Place::Stretch) => "Stretch",
    };
    let selected = place_word.to_lowercase();
    let place_field = ui::control::num_field(
        "f-place",
        &NumField {
            lead: Lead::Letter("Place"),
            value: place_word,
            dropdown: true,
            ..NumField::default()
        },
        p,
    )
    .on_press(move |_st: &mut crate::State, tx: &mut rune::Tx| {
        let menu = rune::PopupMenu::picker(
            [
                ("auto", "Auto"),
                ("start", "Start"),
                ("center", "Centre"),
                ("end", "End"),
                ("stretch", "Stretch"),
            ],
            &selected,
        );
        tx.popup_menu(menu, "f-place", |st: &mut crate::State, picked, _| {
            if let Some(choice) = picked {
                st.choose_place_self(choice);
            }
        });
    });
    Some(
        col()
            .key("grid-child")
            .w_full()
            .gap(space::S3)
            .child(
                row()
                    .key("grid-spans")
                    .w_full()
                    .gap(space::S3)
                    .child(stepper(
                        "f-colspan",
                        &NumField {
                            lead: Lead::Letter("Col"),
                            value: &col_shown,
                            focused: 34 + offset == field,
                            ..NumField::default()
                        },
                        Field::ColSpan,
                        p,
                    ))
                    .child(stepper(
                        "f-rowspan",
                        &NumField {
                            lead: Lead::Letter("Row"),
                            value: &row_shown,
                            focused: 35 + offset == field,
                            ..NumField::default()
                        },
                        Field::RowSpan,
                        p,
                    )),
            )
            .child(place_field),
    )
}

/// `8` rather than `8.0`: the same trim every other field applies.
fn number(px: f32) -> String {
    if px.fract() == 0.0 {
        format!("{px:.0}")
    } else {
        format!("{px}")
    }
}
