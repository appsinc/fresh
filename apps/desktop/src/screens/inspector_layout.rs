//! D-29's Auto layout block: direction, wrap, both anchors, gap, padding,
//! sizing and the two checkboxes.
//!
//! Split from `inspector_panel.rs` at the 800-line cap. The seam is the one
//! D-29 itself draws: everything here is the Auto layout section, read from
//! and written to the class string that is the node's layout (0034).

use rune::{El, col, el, row, text};
use ui::c;
use ui::tokens::{Palette, space};

use super::inspector_panel::stepper;
use crate::inspector::Field;
use client::Editor;

/// Direction, gap, padding, alignment and sizing, read from the class string.
///
/// Every value here is the node's real layout (0034), so the panel cannot
/// disagree with the canvas: both read the same class string.
#[allow(clippy::too_many_arguments)]
/// Whether the node sits inside an auto-layout parent: what decides if the
/// child-level row (Self, Order) has anything to say.
fn parent_is_flex(editor: &Editor, node: crdt::NodeId) -> bool {
    parent_layout(editor, node).is_some_and(|l| l.flex && !l.grid)
}

/// Whether the node sits inside a grid parent: what decides if the span
/// steppers and the Place well have anything to say (D-054).
pub(crate) fn parent_is_grid(editor: &Editor, node: crdt::NodeId) -> bool {
    parent_layout(editor, node).is_some_and(|l| l.grid)
}

/// The containing frame's layout, `None` at the root, shared by the two
/// parent checks so they cannot read different facts.
fn parent_layout(editor: &Editor, node: crdt::NodeId) -> Option<doc::layout::Layout> {
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    let (parent, _) = editor.document().placement(node)?;
    if parent == client::ROOT {
        return None;
    }
    Some(client::layout::layout_of_with(
        editor,
        parent,
        client::layout::parent_axis(editor, parent, &theme),
        doc::Active::light(),
        &library,
        &theme,
    ))
}

/// D-29b's child row: the Self override and the Order among siblings.
/// `None` when the node is not inside an auto-layout parent, because a
/// cross-axis override on a free child means nothing.
fn self_order_row(
    editor: &Editor,
    node: crdt::NodeId,
    layout: &doc::layout::Layout,
    field: usize,
    offset: usize,
    entry: Option<&str>,
    p: Palette,
) -> Option<El> {
    use doc::layout::Align;
    use ui::control::{Lead, NumField};
    if !parent_is_flex(editor, node) {
        return None;
    }
    let self_word = match layout.align_self {
        None => "Auto",
        Some(Align::Start) => "Start",
        Some(Align::Center) => "Centre",
        Some(Align::End) => "End",
        Some(Align::Stretch) => "Stretch",
        Some(Align::Baseline) => "Baseline",
    };
    let order_shown = if let (Some(entry), true) = (entry, 19 + offset == field) {
        format!("{entry}_")
    } else {
        layout
            .order
            .map_or_else(|| crate::document::EMPTY.to_owned(), |n| format!("{n}"))
    };
    let selected = self_word.to_lowercase();
    let self_field = ui::control::num_field(
        "f-self",
        &NumField {
            lead: Lead::Letter("Self"),
            value: self_word,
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
                ("baseline", "Baseline"),
            ],
            &selected,
        );
        tx.popup_menu(menu, "f-self", |st: &mut crate::State, picked, _| {
            if let Some(choice) = picked {
                st.choose_align_self(choice);
            }
        });
    });
    Some(
        row()
            .key("al-child")
            .w_full()
            .gap(space::S3)
            .child(self_field)
            .child(stepper(
                "f-order",
                &NumField {
                    lead: Lead::Letter("Order"),
                    value: &order_shown,
                    focused: 19 + offset == field,
                    ..NumField::default()
                },
                Field::Order,
                p,
            )),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn auto_layout_group(
    p: Palette,
    editor: &Editor,
    node: crdt::NodeId,
    active: doc::Active,
    field: usize,
    offset: usize,
    entry: Option<&str>,
    padding_unlinked: bool,
) -> El {
    use ui::control::{Lead, NumField, num_field};
    let rows = crate::document::layout_fields(editor, node, active);
    // The segments and the pad read the resolved layout directly: they show
    // states (axis, wrap, both anchors), not numbers, and the class string is
    // the only truth about those (0034).
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    let layout = client::layout::layout_of_with(
        editor,
        node,
        client::layout::parent_axis(editor, node, &theme),
        active,
        &library,
        &theme,
    );
    let focused_now = |index: usize| index + offset == field;
    let get = |label: &str| {
        // A number mid-entry is what the focused field shows: the person is
        // typing a value, and reading back the old one would hide the keys
        // landing. The caret is the trailing underscore the mono font gives
        // for free.
        let index = match label {
            "Direction" => 0,
            "Gap" => 1,
            "Padding" => 2,
            "Align" => 3,
            "Width" => 4,
            _ => 5,
        };
        if let (Some(entry), true) = (entry, focused_now(index)) {
            return format!("{entry}_");
        }
        rows.iter()
            .find(|(l, _)| *l == label)
            .map_or_else(String::new, |(_, v)| v.clone())
    };
    // Grid mode (D-054): its own body, sharing the mode segments, gap,
    // padding and sizing with the flex section through the same fields.
    if layout.grid {
        let mut body = vec![direction_segments(&layout, focused_now(0), p)];
        body.extend(super::inspector_grid::grid_rows(
            p,
            &layout,
            field,
            offset,
            entry,
            padding_unlinked,
            crate::batch::mixed(editor, Field::Padding),
        ));
        body.push(
            row()
                .key("al-size")
                .w_full()
                .gap(space::S3)
                .child(size_menu_field(
                    "f-w",
                    &NumField {
                        lead: Lead::Letter("W"),
                        value: &get("Width"),
                        dropdown: true,
                        focused: focused_now(4),
                        ..NumField::default()
                    },
                    doc::layout::Dim::Width,
                    p,
                ))
                .child(size_menu_field(
                    "f-h",
                    &NumField {
                        lead: Lead::Letter("H"),
                        value: &get("Height"),
                        dropdown: true,
                        focused: focused_now(5),
                        ..NumField::default()
                    },
                    doc::layout::Dim::Height,
                    p,
                )),
        );
        if let Some(child_row) =
            super::inspector_grid::grid_child_row(editor, node, &layout, field, offset, entry, p)
        {
            body.push(child_row);
        }
        if let Some(child_row) = self_order_row(editor, node, &layout, field, offset, entry, p) {
            body.push(child_row);
        }
        let info = crate::position::info(editor, node);
        body.push(
            check_row("f-abs", "Absolute position", info.absolute, p)
                .on_press(|st: &mut crate::State| st.toggle_absolute()),
        );
        body.push(
            check_row("f-clip", "Clip content", info.clipped, p)
                .on_press(|st: &mut crate::State| st.toggle_clip()),
        );
        return ui::chrome::prop_group("al", body);
    }
    // A frame that is not auto layout has no direction or gap, and showing
    // zeroes would invent values it does not have.
    if rows.len() == 1 {
        let mut body = vec![num_field(
            "f-none",
            &NumField {
                value: "None",
                disabled: true,
                ..NumField::default()
            },
            p,
        )];
        if let Some(child_row) =
            super::inspector_grid::grid_child_row(editor, node, &layout, field, offset, entry, p)
        {
            body.push(child_row);
        }
        if let Some(child_row) = self_order_row(editor, node, &layout, field, offset, entry, p) {
            body.push(child_row);
        }
        // Clip content is not an auto-layout fact: Figma offers it on plain
        // frames too, and `overflow-hidden` means the same thing either way.
        // Same row, same write, so the two states cannot drift (0045).
        let clipped = crate::position::info(editor, node).clipped;
        body.push(
            check_row("f-clip", "Clip content", clipped, p)
                .on_press(|st: &mut crate::State| st.toggle_clip()),
        );
        return ui::chrome::prop_group("al", body);
    }
    let focused = |index: usize| index + offset == field;
    // A field mid-entry shows the keys landing, never the word Mixed: the
    // person typing is in the act of replacing the disagreement.
    let mixed_now = |f: Field, index: usize| {
        crate::batch::mixed(editor, f) && !(entry.is_some() && focused(index))
    };
    ui::chrome::prop_group(
        "al",
        vec![
            // D-29's top block: the direction segments with the gap and
            // padding fields under them, and the nine-dot pad beside, which
            // answers both axes at once.
            row()
                .key("al-top")
                .w_full()
                .gap(10.0)
                .child(
                    col()
                        .key("al-left")
                        .grow(1.0)
                        .gap(space::S3)
                        .child(direction_segments(&layout, focused(0), p))
                        // In a column the field's own grow is vertical slack,
                        // so the row gives it back its 24px.
                        .child(row().key("al-gap").w_full().h(24.0).child(stepper(
                            "f-gap",
                            &NumField {
                                lead: Lead::Glyph(&ui::icon::GAP),
                                value: &get("Gap"),
                                mixed: mixed_now(Field::Gap, 1),
                                focused: focused(1),
                                ..NumField::default()
                            },
                            Field::Gap,
                            p,
                        ))),
                )
                .child(anchor_pad(&layout, focused(3), p)),
            padding_section(
                &layout,
                field,
                offset,
                entry,
                padding_unlinked,
                crate::batch::mixed(editor, Field::Padding),
                p,
            ),
            row()
                .key("al-size")
                .w_full()
                .gap(space::S3)
                // `W` and `H` as letters, not glyphs. The artboard draws a
                // width mark and a height mark; IconMCP has neither, both are
                // requested, and the design system's own letter prefix is the
                // right stand-in in the meantime. Substituting a similar icon
                // is the thing the icon rule exists to stop.
                .child(size_menu_field(
                    "f-w",
                    &NumField {
                        lead: Lead::Letter("W"),
                        value: &get("Width"),
                        mixed: (crate::batch::mixed(editor, Field::Width)
                            || crate::batch::mixed_sizing(editor, doc::layout::Dim::Width))
                            && !(entry.is_some() && focused(4)),
                        dropdown: true,
                        focused: focused(4),
                        ..NumField::default()
                    },
                    doc::layout::Dim::Width,
                    p,
                ))
                .child(size_menu_field(
                    "f-h",
                    &NumField {
                        lead: Lead::Letter("H"),
                        value: &get("Height"),
                        mixed: (crate::batch::mixed(editor, Field::Height)
                            || crate::batch::mixed_sizing(editor, doc::layout::Dim::Height))
                            && !(entry.is_some() && focused(5)),
                        dropdown: true,
                        focused: focused(5),
                        ..NumField::default()
                    },
                    doc::layout::Dim::Height,
                    p,
                )),
            bounds_block(&layout, field, offset, entry, p),
            // A flex frame can still be a grid *child*: its spans and Place
            // belong to the parent's tracks, not to its own mode.
            super::inspector_grid::grid_child_row(editor, node, &layout, field, offset, entry, p)
                .unwrap_or_else(|| col().key("grid-child")),
            self_order_row(editor, node, &layout, field, offset, entry, p)
                .unwrap_or_else(|| col().key("al-child")),
            {
                let info = crate::position::info(editor, node);
                check_row("f-abs", "Absolute position", info.absolute, p)
                    .on_press(|st: &mut crate::State| st.toggle_absolute())
            },
            {
                let clipped = crate::position::info(editor, node).clipped;
                check_row("f-clip", "Clip content", clipped, p)
                    .on_press(|st: &mut crate::State| st.toggle_clip())
            },
        ],
    )
}

/// D-29b's size menu on the W and H fields: the three sizing modes, then
/// the bounds. A native popup rather than a drawn card, for the same reason
/// the context menus are: dismissal, keyboard walking and edge flipping all
/// come from the OS. `[` and `]` still cycle the focused field.
pub(crate) fn size_menu_field(
    key: &'static str,
    field: &ui::control::NumField<'_>,
    dim: doc::layout::Dim,
    p: Palette,
) -> El {
    use doc::layout::Dim;
    let current = field.value.to_owned();
    ui::control::num_field(key, field, p).on_press(
        move |_st: &mut crate::State, tx: &mut rune::Tx| {
            let axis_word = if dim == Dim::Width { "width" } else { "height" };
            let menu = rune::PopupMenu::new()
                .item(
                    rune::PopupItem::new("fixed", "Fixed")
                        .checked(current.chars().next().is_some_and(|c| c.is_ascii_digit())),
                )
                .item(rune::PopupItem::new("hug", "Hug").checked(current == "Hug"))
                .item(rune::PopupItem::new("fill", "Fill").checked(current == "Fill"))
                .separator()
                .item(rune::PopupItem::new("min", format!("Add min {axis_word}")))
                .item(rune::PopupItem::new("max", format!("Add max {axis_word}")));
            tx.popup_menu(menu, key, move |st: &mut crate::State, picked, _| {
                if let Some(choice) = picked {
                    st.choose_size(dim, choice);
                }
            });
        },
    )
}

/// D-29b's bounds: four fields under the W/H row, present only once the
/// size menu set one. "Not set" is the honest empty, and setting a bound
/// to zero removes it rather than writing a `min-w-0` that means nothing.
fn bounds_block(
    layout: &doc::layout::Layout,
    field: usize,
    offset: usize,
    entry: Option<&str>,
    p: Palette,
) -> El {
    use ui::control::{Lead, NumField};
    let bounds = [
        ("f-minw", "Min W", Field::MinW, 15, layout.min_width),
        ("f-maxw", "Max W", Field::MaxW, 16, layout.max_width),
        ("f-minh", "Min H", Field::MinH, 17, layout.min_height),
        ("f-maxh", "Max H", Field::MaxH, 18, layout.max_height),
    ];
    if bounds.iter().all(|(_, _, _, _, px)| px.is_none()) {
        return col().key("al-bounds");
    }
    let value = |index: usize, px: Option<f32>| {
        if let (Some(entry), true) = (entry, index + offset == field) {
            return alloc_entry(entry);
        }
        px.map_or_else(
            || crate::document::EMPTY.to_owned(),
            |px| format!("{:.0}", px.round()),
        )
    };
    let cell =
        |key: &'static str, letters: &'static str, which: Field, index: usize, px: Option<f32>| {
            stepper(
                key,
                &NumField {
                    lead: Lead::Letter(letters),
                    value: &value(index, px),
                    focused: index + offset == field,
                    ..NumField::default()
                },
                which,
                p,
            )
        };
    let [w_min, w_max, h_min, h_max] = bounds;
    col()
        .key("al-bounds")
        .w_full()
        .gap(space::S3)
        .child(
            row()
                .key("bounds-w")
                .w_full()
                .gap(space::S3)
                .child(cell(w_min.0, w_min.1, w_min.2, w_min.3, w_min.4))
                .child(cell(w_max.0, w_max.1, w_max.2, w_max.3, w_max.4)),
        )
        .child(
            row()
                .key("bounds-h")
                .w_full()
                .gap(space::S3)
                .child(cell(h_min.0, h_min.1, h_min.2, h_min.3, h_min.4))
                .child(cell(h_max.0, h_max.1, h_max.2, h_max.3, h_max.4)),
        )
}

/// D-29's PADDING block: the caps header with the link toggle, then one
/// field when the four sides agree, or the diamond of four when they do
/// not (or when the designer holds it open).
#[allow(clippy::too_many_arguments)]
pub(crate) fn padding_section(
    layout: &doc::layout::Layout,
    field: usize,
    offset: usize,
    entry: Option<&str>,
    padding_unlinked: bool,
    mixed_uniform: bool,
    p: Palette,
) -> El {
    use ui::control::{Lead, NumField};
    let [top, right, bottom, left] = layout.padding;
    let uniform = top == right && right == bottom && bottom == left;
    let open = padding_unlinked || !uniform;

    let value = |index: usize, px: f32| {
        if let (Some(entry), true) = (entry, index + offset == field) {
            return alloc_entry(entry);
        }
        if px.fract() == 0.0 {
            format!("{px:.0}")
        } else {
            format!("{px}")
        }
    };
    // Field::ALL order: Padding is 2, the four sides are 10..=13.
    let side_field =
        |key: &'static str, letter: &'static str, which: Field, index: usize, px: f32| {
            row().key(key).w(56.0).child(stepper(
                key,
                &NumField {
                    lead: Lead::Letter(letter),
                    value: &value(index, px),
                    focused: index + offset == field,
                    ..NumField::default()
                },
                which,
                p,
            ))
        };

    let mut link = row()
        .key("pad-link")
        .center()
        .size(20.0, 18.0)
        .radius(3.0)
        .child(rune::icon(&ui::icon::LINK, 11.0).color(if open {
            c(p.text)
        } else {
            c(p.text_dim)
        }))
        .on_press(|st: &mut crate::State| st.toggle_padding_link());
    if open {
        link = link.fill(c(p.well));
    }

    let header = row()
        .key("pad-head")
        .w_full()
        .h(18.0)
        .center_y()
        .child(
            text("PADDING")
                .font(ui::control::caps_style())
                .color(c(p.text_faint)),
        )
        .child(el().key("pad-gap").grow(1.0))
        .child(link);

    let body = if open {
        col()
            .key("pad-sides")
            .w_full()
            .center()
            .gap(3.0)
            .child(side_field("f-pt", "T", Field::PadTop, 10, top))
            .child(
                row()
                    .key("pad-mid")
                    .gap(48.0)
                    .child(side_field("f-pl", "L", Field::PadLeft, 13, left))
                    .child(side_field("f-pr", "R", Field::PadRight, 11, right)),
            )
            .child(side_field("f-pb", "B", Field::PadBottom, 12, bottom))
    } else {
        col().key("pad-sides").w_full().child(stepper(
            "f-pad",
            &NumField {
                lead: Lead::Glyph(&ui::icon::PADDING),
                value: &value(2, top),
                mixed: mixed_uniform && !(entry.is_some() && 2 + offset == field),
                focused: 2 + offset == field,
                ..NumField::default()
            },
            Field::Padding,
            p,
        ))
    };

    col()
        .key("al-padding")
        .w_full()
        .gap(space::S2)
        .child(header)
        .child(body)
}

/// A number mid-entry, with the trailing caret the mono font gives for free.
fn alloc_entry(entry: &str) -> String {
    format!("{entry}_")
}

/// D-29's direction control: a horizontal run, a vertical one, or wrap.
///
/// Three segments in one well. Wrap is a state beside the two axes rather
/// than under them because that is how Figma reads it, and a wrapped run is
/// horizontal: pressing an axis therefore also leaves wrap mode, which
/// `Change::Direction` guarantees.
fn direction_segments(layout: &doc::layout::Layout, focused: bool, p: Palette) -> El {
    use client::layout::Change;
    use doc::layout::{Axis, Wrap};
    let wrapped = layout.wrap == Wrap::Wrap;
    let seg = |key: &'static str, icon: &'static rune::Icon, on: bool, go: Change| {
        let mut cell = row()
            .key(key)
            .center()
            .h(20.0)
            .grow(1.0)
            .radius(3.0)
            .child(rune::icon(icon, 12.0).color(if on { c(p.on_accent) } else { c(p.text_dim) }))
            .on_press(move |st: &mut crate::State| st.apply_change(go));
        if on {
            cell = cell.fill(c(p.accent));
        }
        cell
    };
    let mut control = row()
        .key("f-dir")
        .w_full()
        .h(24.0)
        .px(2.0)
        .py(2.0)
        .gap(2.0)
        .fill(c(p.well))
        .radius(ui::tokens::radius::CONTROL)
        .child(seg(
            "seg-row",
            &ui::icon::FORWARD,
            !layout.grid && !wrapped && matches!(layout.axis, Axis::Row | Axis::RowReverse),
            Change::Direction(Axis::Row),
        ))
        .child(seg(
            "seg-col",
            &ui::icon::DIRECTION,
            !layout.grid && !wrapped && matches!(layout.axis, Axis::Column | Axis::ColumnReverse),
            Change::Direction(Axis::Column),
        ))
        .child(seg(
            "seg-wrap",
            &ui::icon::WRAP,
            !layout.grid && wrapped,
            if wrapped {
                Change::Wrap(Wrap::None)
            } else {
                Change::Wrap(Wrap::Wrap)
            },
        ))
        // Grid beside the flex directions (D-054): one mode control, so the
        // way in and the way out are the same well. Pressing an axis while
        // in grid converts back, which `Change::Direction` owns.
        .child(seg(
            "seg-grid",
            &ui::icon::GRID,
            layout.grid,
            Change::GridMode,
        ));
    if focused {
        control = control.border(1.0, c(p.accent));
    }
    control
}

/// Cell keys for the pad: a scene key must be a literal, not a format.
const PAD_KEYS: [[&str; 3]; 3] = [
    ["pad-00", "pad-01", "pad-02"],
    ["pad-10", "pad-11", "pad-12"],
    ["pad-20", "pad-21", "pad-22"],
];

/// D-29's nine-dot pad: both anchors in one control.
///
/// Rows and columns swap meaning with the axis, so the lit dot always sits
/// where the children sit: a column's main axis runs down the pad, a row's
/// runs across it. `Between`, `Stretch` and `Baseline` light nothing; the
/// pad shows the nine positions it can write, not every state that exists.
fn anchor_pad(layout: &doc::layout::Layout, focused: bool, p: Palette) -> El {
    use client::layout::Change;
    use doc::layout::{Align, Axis, Justify};
    let column = matches!(layout.axis, Axis::Column | Axis::ColumnReverse);
    let aligns = [Align::Start, Align::Center, Align::End];
    let justifies = [Justify::Start, Justify::Center, Justify::End];
    let mut pad_box = col()
        .key("f-align")
        .px(3.0)
        .py(3.0)
        .fill(c(p.well))
        .radius(ui::tokens::radius::CONTROL);
    if focused {
        pad_box = pad_box.border(1.0, c(p.accent));
    }
    for (r, keys) in PAD_KEYS.iter().enumerate() {
        let mut line = row().key(keys[0]);
        for (column_index, key) in keys.iter().copied().enumerate() {
            let (align, justify) = if column {
                (aligns[column_index], justifies[r])
            } else {
                (aligns[r], justifies[column_index])
            };
            let on = layout.align == align && layout.justify == justify;
            let mut cell = row()
                .key(key)
                .center()
                .size(20.0, 20.0)
                .radius(2.0)
                .child(el().key("dot").size(6.0, 6.0).radius(1.0).fill(if on {
                    c(p.on_accent)
                } else {
                    c(p.line_strong)
                }))
                .on_press(move |st: &mut crate::State| {
                    st.apply_change(Change::Anchor(align, justify));
                });
            if on {
                cell = cell.fill(c(p.accent));
            }
            line = line.child(cell);
        }
        pad_box = pad_box.child(line);
    }
    // D-29b's baseline bar, only on a horizontal run: baseline on a column
    // is not a thing CSS does with items-*. Lit means items-baseline; off
    // returns to Start, the pad's own first row.
    if !column {
        let on = layout.align == Align::Baseline;
        let mut bar = row()
            .key("pad-baseline")
            .center()
            .w_full()
            .h(18.0)
            .mt(2.0)
            .radius(2.0)
            .child(rune::icon(&ui::icon::BASELINE, 12.0).color(if on {
                c(p.on_accent)
            } else {
                c(p.text_dim)
            }))
            .on_press(move |st: &mut crate::State| {
                st.apply_change(Change::Align(if on {
                    Align::Start
                } else {
                    Align::Baseline
                }));
            });
        if on {
            bar = bar.fill(c(p.accent));
        }
        pad_box = pad_box.child(bar);
    }
    pad_box
}

/// D-29's checkbox rows: the 14px tick and its label, one press target.
pub(crate) fn check_row(key: &'static str, label: &'static str, on: bool, p: Palette) -> El {
    let mut tick = row()
        .key("tick")
        .center()
        .size(14.0, 14.0)
        .radius(3.0)
        .border(1.0, if on { c(p.accent) } else { c(p.line_strong) });
    if on {
        tick = tick
            .fill(c(p.accent))
            .child(rune::icon(&ui::icon::CONFIRM, 9.0).color(c(p.on_accent)));
    }
    row()
        .key(key)
        .role("checkbox")
        .label(label)
        .checked(on)
        .focusable(true)
        .w_full()
        .h(26.0)
        .center_y()
        .gap(space::S4)
        .child(tick)
        .child(
            text(label.to_owned())
                .font(ui::control::body_style())
                .color(c(p.text)),
        )
}
