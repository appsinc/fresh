//! D-29's Position block and D-29b's constraints, as the panel draws them.
//!
//! Split from `inspector_panel.rs` at the 800-line cap. The seam is the
//! Position section: where a node sits, its angle, and which edges own it.

use rune::{El, col, el, row};
use ui::c;
use ui::tokens::{Palette, space};

use super::inspector_panel::stepper;
use crate::inspector::Field;
use client::Editor;

/// X and Y, then rotation and the two flips.
///
/// **X and Y are disabled, and that is the document being honest.** Every frame
/// in the subset is auto layout (D-033), so a child's position is its parent's
/// to decide; a field that accepted a number here would be a control whose
/// value the next layout pass silently discards.
pub(crate) fn position_group(
    p: Palette,
    editor: &Editor,
    node: crdt::NodeId,
    field: usize,
    offset: usize,
    entry: Option<&str>,
) -> El {
    use ui::control::{Lead, NumField, icon_cell};
    let info = crate::position::info(editor, node);
    let focused_now = |index: usize| index + offset == field;
    let shown = |index: usize, value: &str| match (entry, focused_now(index)) {
        (Some(entry), true) => format!("{entry}_"),
        _ => value.to_owned(),
    };
    let x = shown(8, &info.x);
    let y = shown(9, &info.y);
    // The artboard's grey state carries its reason (0042): hover says why
    // the pair refuses the keys instead of just looking broken.
    let reason = "Set by the parent's auto layout. Turn on Absolute position to edit.";
    let theme = crate::document::theme(editor);
    let degrees = crate::rotate::own_degrees(
        editor,
        node,
        doc::Active::light(),
        &client::component::library(editor),
        &theme,
    );
    let rotation = shown(14, &format!("{degrees}\u{00B0}"));
    let mut rows = vec![
        row()
            .key("xy")
            .w_full()
            .gap(space::S3)
            .child({
                let field_x = stepper(
                    "f-x",
                    &NumField {
                        lead: Lead::Letter("X"),
                        value: &x,
                        mixed: crate::batch::mixed(editor, Field::X)
                            && !(entry.is_some() && focused_now(8)),
                        // The artboard's greyed pair: a flow child's place
                        // belongs to its parent until Absolute is on.
                        disabled: !info.editable,
                        focused: focused_now(8),
                        ..NumField::default()
                    },
                    Field::X,
                    p,
                );
                if info.editable {
                    field_x
                } else {
                    field_x.help(reason)
                }
            })
            .child({
                let field_y = stepper(
                    "f-y",
                    &NumField {
                        lead: Lead::Letter("Y"),
                        value: &y,
                        mixed: crate::batch::mixed(editor, Field::Y)
                            && !(entry.is_some() && focused_now(9)),
                        disabled: !info.editable,
                        focused: focused_now(9),
                        ..NumField::default()
                    },
                    Field::Y,
                    p,
                );
                if info.editable {
                    field_y
                } else {
                    field_y.help(reason)
                }
            }),
        row()
            .key("rot")
            .w_full()
            .center_y()
            .gap(space::S3)
            .child(stepper(
                "f-rot",
                &NumField {
                    lead: Lead::Glyph(&ui::icon::ANGLE),
                    value: &rotation,
                    mixed: crate::batch::mixed(editor, Field::Rotation)
                        && !(entry.is_some() && focused_now(14)),
                    focused: focused_now(14),
                    ..NumField::default()
                },
                Field::Rotation,
                p,
            ))
            .child({
                // The artboard's two flip buttons beside rotation (parity
                // §2), live (0045): lit while the class is on, pressed to
                // toggle it through the one merge every write shares.
                let (fx, fy) = client::layout::flips_with(
                    editor,
                    node,
                    doc::Active::light(),
                    &client::component::library(editor),
                    &theme,
                );
                row()
                    .key("flips")
                    .center_y()
                    .gap(space::S1)
                    .child(
                        icon_cell("flip-h", &ui::icon::FLIP_H, fx, p)
                            .on_press(|st: &mut crate::State| st.toggle_flip(true)),
                    )
                    .child(
                        icon_cell("flip-v", &ui::icon::FLIP_V, fy, p)
                            .on_press(|st: &mut crate::State| st.toggle_flip(false)),
                    )
            }),
    ];
    if info.editable {
        rows.push(constraints_block(editor, node, p));
    }
    ui::chrome::prop_group("pos", rows)
}

/// D-29b's constraints for an absolute node: the pad diagram and the two
/// anchor menus. Every pick keeps the box exactly where it is; what changes
/// is which edge owns it when the parent resizes.
fn constraints_block(editor: &Editor, node: crdt::NodeId, p: Palette) -> El {
    let (horizontal, vertical) = crate::position::constraint_words(editor, node);
    let tick = |key: &'static str, w: f32, h: f32, on: bool| {
        el().key(key)
            .size(w, h)
            .radius(0.8)
            .fill(c(if on { p.text } else { p.line_strong }))
    };
    let h_on = |word: &str| horizontal == word || horizontal == "Left and right";
    let v_on = |word: &str| vertical == word || vertical == "Top and bottom";
    let centred = horizontal == "Centre" || vertical == "Centre";
    let pad = col()
        .key("con-pad")
        .center()
        .size(66.0, 66.0)
        .radius(ui::tokens::radius::CONTROL)
        .fill(c(p.well))
        .gap(2.0)
        .child(tick("con-t", 1.6, 7.0, v_on("Top")))
        .child(
            row()
                .key("con-mid")
                .center_y()
                .gap(2.0)
                .child(tick("con-l", 7.0, 1.6, h_on("Left")))
                .child(
                    row()
                        .key("con-box")
                        .center()
                        .size(26.0, 26.0)
                        .radius(2.0)
                        .border(1.0, c(p.line_strong))
                        .child(rune::icon(&ui::icon::ADD, 11.0).color(c(if centred {
                            p.text
                        } else {
                            p.line_strong
                        }))),
                )
                .child(tick("con-r", 7.0, 1.6, h_on("Right"))),
        )
        .child(tick("con-b", 1.6, 7.0, v_on("Bottom")));

    let menu_field = |key: &'static str,
                      lead: &'static str,
                      word: &'static str,
                      horizontal: bool,
                      options: [(&'static str, &'static str); 4]| {
        ui::control::num_field(
            key,
            &ui::control::NumField {
                lead: ui::control::Lead::Letter(lead),
                value: word,
                dropdown: true,
                ..ui::control::NumField::default()
            },
            p,
        )
        .on_press(move |_st: &mut crate::State, tx: &mut rune::Tx| {
            let menu = rune::PopupMenu::picker(options, word);
            tx.popup_menu(menu, key, move |st: &mut crate::State, picked, _| {
                if let Some(choice) = picked {
                    st.choose_constraint(horizontal, choice);
                }
            });
        })
    };
    row()
        .key("constraints")
        .w_full()
        .gap(space::S4)
        .child(pad)
        .child(
            col()
                .key("con-menus")
                .grow(1.0)
                .gap(space::S3)
                .child(row().key("con-h").w_full().h(24.0).child(menu_field(
                    "f-con-h",
                    "H",
                    horizontal,
                    true,
                    [
                        ("start", "Left"),
                        ("end", "Right"),
                        ("both", "Left and right"),
                        ("center", "Centre"),
                    ],
                )))
                .child(row().key("con-v").w_full().h(24.0).child(menu_field(
                    "f-con-v",
                    "V",
                    vertical,
                    false,
                    [
                        ("start", "Top"),
                        ("end", "Bottom"),
                        ("both", "Top and bottom"),
                        ("center", "Centre"),
                    ],
                ))),
        )
}
