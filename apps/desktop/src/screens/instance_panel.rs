//! The inspector's instance half: the Component section and its variant
//! dropdowns (D-33).
//!
//! Split from `inspector_panel.rs` at the 800-line cap. The seam is the one
//! the panel itself draws: everything here appears only when the selection
//! is an instance.

use client::Editor;
use rune::{El, col, row, text};
use ui::c;
use ui::chrome::prop_header;
use ui::control::{body_style, ui_style};
use ui::tokens::{Palette, space};

/// Element keys for the variant rows.
const VARIANT_KEYS: &[&str] = &["vr0", "vr1", "vr2", "vr3"];

/// Fixed, so every value field in the column starts at the same x. Letting the
/// label size itself put `variant` and `size` on two different lanes, which is
/// the vertical-alignment defect the design guide calls out by name.
const VARIANT_LABEL: f32 = 54.0;

/// A variant field that cycles its axis when you press it.
fn variant_field(
    axis: &str,
    values: &[String],
    field: &ui::control::NumField<'_>,
    p: Palette,
) -> El {
    let axis = axis.to_owned();
    let values = values.to_vec();
    let selected = field.value.to_owned();
    let anchor = format!("v-{axis}");
    let open_at = anchor.clone();
    // **A dropdown, not a cycle** (D-33). The field used to step one notch
    // per click, which is a control pretending to be the menu it draws a
    // caret for; it opens the real one now, with the current value checked.
    // `[` and `]` still cycle the focused field, so the keyboard path stays.
    ui::control::num_field(&anchor, field, p).on_press(
        move |_st: &mut crate::State, tx: &mut rune::Tx| {
            let axis = axis.clone();
            let menu =
                rune::PopupMenu::picker(values.iter().map(|v| (v.as_str(), v.as_str())), &selected);
            tx.popup_menu(
                menu,
                open_at.as_str(),
                move |st: &mut crate::State, picked, _| {
                    if let Some(value) = picked {
                        st.set_variant(&axis, value);
                    }
                },
            );
        },
    )
}

/// D-19's variant panel, from the component the instance names.
///
/// `0013-v1-screens.md` D-19 is the editor with a component instance selected,
/// *"Variant props panel (CVA-backed)"*. The axes, their values and their order
/// all come from the component's own `export const props`, so a component with
/// a third variant grows a third row here without anything being told about it.
///
/// Nothing at all for a node that is not an instance: an empty INSTANCE header
/// over a frame would be a panel describing something that is not there.
pub(super) fn variants_panel(p: Palette, editor: &Editor, field: usize) -> El {
    use ui::control::NumField;
    let library = client::component::library(editor);
    let Some(node) = editor.selection().key() else {
        return col().key("no-inst");
    };
    let Some(tree) = client::component::component_of(editor, node, &library) else {
        return col().key("no-inst");
    };
    let axes = client::component::axes(editor, node, tree);

    // **One header style per panel.** These were `section_header`, which is
    // the rail's 9px uppercase heading, sitting directly above `prop_header`'s
    // 10px title case: two vocabularies in one 264px column, which reads as a
    // panel assembled from two different products.
    let mut list = col()
        .key("vr")
        .w_full()
        .px(space::S5)
        .pb(space::S5)
        .gap(space::S3);
    for (index, axis) in axes.iter().enumerate() {
        list = list.child(
            row()
                .key(VARIANT_KEYS[index.min(VARIANT_KEYS.len() - 1)])
                .w_full()
                .center_y()
                .gap(space::S3)
                .child(
                    text(axis.name.clone())
                        .font(body_style())
                        .color(c(p.text_dim))
                        .w(VARIANT_LABEL),
                )
                .child(variant_field(
                    &axis.name,
                    &axis.values,
                    &NumField {
                        value: &axis.selected,
                        dropdown: true,
                        // Variants come first in the one focus order `Tab`
                        // walks, so the index is the number the key handler
                        // reads.
                        focused: index == field,
                        ..NumField::default()
                    },
                    p,
                )),
        );
    }

    col()
        .key("inst")
        .w_full()
        .child(prop_header("inst-h", "Component", None, p))
        .child(
            row()
                .key("inst-name")
                .w_full()
                .h(28.0)
                .center_y()
                .gap(space::S3)
                .px(space::S5)
                .child(rune::icon(&ui::icon::INSTANCE, 13.0).color(c(p.accent)))
                .child(text(tree.name.clone()).font(ui_style()).color(c(p.text))),
        )
        .child(prop_header("vr-h", "Variants", None, p))
        .child(list)
}
