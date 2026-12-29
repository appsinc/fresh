//! The live inspector: the right-hand panel, read from a real selection.
//!
//! Split from `editor.rs` at the 800-line cap, and the seam is a real one.
//! Everything here answers *"what does this node look like"* and reads the
//! document to do it; what stays behind is the shell those answers sit in and
//! the 63 static screens the gallery browses.
//!
//! **Every value is read, never drawn.** The fill swatch resolves the node's
//! colour through the component library and the document's theme, which is the
//! path the canvas takes, so the swatch and the rectangle beside it cannot
//! disagree. The auto-layout fields read the class string that *is* the node's
//! layout (0034). A panel that held its own copy of either would be a panel
//! that can be wrong in a way nothing notices.

use client::Editor;
use client::tree::{self, Kind};
use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::{inspector, prop_header};
use ui::control::{Emphasis, body_style, button, ui_style};
use ui::tokens::{Palette, space};

use super::editor::kind_icon;
use crate::inspector::Field;

/// The inspector, reading the editor's selection.
///
/// It takes the `Editor` rather than a name, because a panel handed a string
/// cannot be wrong in an interesting way and this one was: the fixture printed
/// `"Button · Primary"` while the tree beside it highlighted `Order summary`.
/// Reading the selection makes that disagreement unrepresentable.
pub(super) fn live_inspector(
    p: Palette,
    editor: &Editor,
    field: usize,
    active: doc::Active,
    zoom: f32,
) -> El {
    live_inspector_renaming(p, editor, field, active, zoom, None)
}

/// [`live_inspector`], with the node's name being edited in its header.
pub(super) fn live_inspector_renaming(
    p: Palette,
    editor: &Editor,
    field: usize,
    active: doc::Active,
    zoom: f32,
    renaming: Option<(crdt::NodeId, &rune::TextEdit)>,
) -> El {
    live_inspector_full(p, editor, field, active, zoom, renaming, Vec::new())
}

/// The full inspector, with the Typography section prebuilt by the caller.
///
/// Prebuilt because D-30's rows read half the `State` — the resolved run,
/// the theme's scale — and this function deliberately sees only the editor.
pub(super) fn live_inspector_full(
    p: Palette,
    editor: &Editor,
    field: usize,
    active: doc::Active,
    zoom: f32,
    renaming: Option<(crdt::NodeId, &rune::TextEdit)>,
    typography: Vec<El>,
) -> El {
    let Some(node) = editor.selection().key() else {
        return page_inspector(p, editor, active, zoom);
    };
    let name = editor
        .document()
        .get(node, tree::NAME)
        .unwrap_or("Layer")
        .to_string();
    let node_kind = Kind::from_tag(
        editor
            .document()
            .get(node, client::tree::TAG)
            .unwrap_or_default(),
    );

    // One focus order across the whole panel, so `Tab` walks the inspector
    // rather than one section of it, and the row that draws focused is the row
    // `[` and `]` move. Two lists that agreed by luck is how a drawn row and an
    // edited row drift apart, which they did here once already.
    let offset = crate::inspector::focus_rows(editor)
        .iter()
        .filter(|f| matches!(f, crate::inspector::Focus::Variant(_)))
        .count();

    let props: Vec<(&str, &str, String)> = crate::document::inspector_fields(editor, node);
    let value_of = |label: &str| {
        props
            .iter()
            .find(|(_, l, _)| *l == label)
            .map_or_else(|| crate::document::EMPTY.to_owned(), |(_, _, v)| v.clone())
    };

    let mut sections = vec![
        inspector_top(p, zoom),
        node_header(
            p,
            &name,
            node_kind,
            renaming
                .filter(|(target, _)| *target == node)
                .map(|(_, edit)| edit),
            node_kind == Kind::Instance && !client::component::overrides(editor, node).is_empty(),
        ),
        align_row(p),
        prop_header("pos-h", "Position", None, p),
        position_group(p, &value_of("X"), &value_of("Y")),
        inspector_rule("r-pos", p),
        prop_header(
            "al-h",
            "Auto layout",
            Some(
                ui::control::icon_cell("al-add", &ui::icon::ADD, false, p)
                    .on_press(|st: &mut crate::State| st.add_auto_layout()),
            ),
            p,
        ),
        auto_layout_group(p, editor, node, active, field, offset),
        inspector_rule("r-al", p),
        prop_header("ap-h", "Appearance", None, p),
        appearance_group(p, &value_of("Opacity"), &value_of("Radius")),
        inspector_rule("r-ap", p),
        prop_header("fill-h", "Fill", None, p),
        fill_group(p, editor, node, active),
        inspector_rule("r-fill", p),
        // **Ours, not D-16's.** The artboard puts Stroke, Effects and Export
        // here; none of the three is in the document format yet, and three
        // headers with nothing under them would be furniture. The theme is
        // real, it is what the fills above resolve against, and `V` cycles it.
        prop_header("th-h", "Theme", None, p),
        theme_swatches(p, editor, active),
    ];
    // Variants belong to an instance and nothing else, so the section is absent
    // rather than empty when the selection is a frame.
    if node_kind == Kind::Instance {
        sections.insert(3, variants_panel(p, editor, field));
    }
    // Typography belongs to a text node and nothing else, in the artboard's
    // position: after the node header and alignment, before Position.
    if node_kind == Kind::Text && !typography.is_empty() {
        let at = sections.len().min(3);
        for (offset, section) in typography.into_iter().enumerate() {
            sections.insert(at + offset, section);
        }
    }
    inspector(p, sections)
}

/// **D-15** -- the inspector with nothing selected.
///
/// Not an empty panel. The artboard keeps the top bar, says what to do, and
/// then shows the *page's* own properties, because with nothing selected the
/// page is what you are looking at. A panel that went blank would make the
/// most common state in the editor the one that tells you least.
fn page_inspector(p: Palette, editor: &Editor, active: doc::Active, zoom: f32) -> El {
    let mut sections = vec![
        inspector_top(p, zoom),
        col()
            .key("none")
            .w_full()
            .center()
            .gap(space::S4)
            .py(space::S9)
            .child(rune::icon(&ui::icon::SELECT, 20.0).color(c(p.text_faint)))
            .child(
                text("Select a layer to inspect it")
                    .font(body_style())
                    .color(c(p.text_faint)),
            ),
    ];
    // The page's own fill, read the same way a node's is. An empty document
    // has no page at all, and inventing a swatch for one would be a value with
    // nothing behind it.
    if let Some(page) = crate::document::page(editor) {
        sections.push(inspector_rule("r-page", p));
        sections.push(prop_header("page-h", "Page", None, p));
        sections.push(fill_group(p, editor, page, active));
    }
    inspector(p, sections)
}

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

/// A layout field that changes the document when you press it.
///
/// **One notch forward, which is what `]` does to the same field.** A click
/// and a keystroke go through `State::step_layout`, so the two cannot come to
/// mean different things. It is not a text box yet: typing a number into one
/// is its own piece of work, and a field that took a click and did nothing is
/// what this replaces.
fn stepper(key: &str, field: &ui::control::NumField<'_>, which: Field, p: Palette) -> El {
    ui::control::num_field(key, field, p)
        .on_press(move |st: &mut crate::State| st.step_layout(which, true))
}

/// A 1px rule between property groups.
fn inspector_rule(key: &str, p: Palette) -> El {
    el().key(key).w_full().h(1.0).fill(c(p.line))
}

/// The inspector's top bar: the zoom, Share, and the link.
fn inspector_top(p: Palette, zoom: f32) -> El {
    row()
        .key("ins-top")
        .w_full()
        .h(40.0)
        .center_y()
        .gap(space::S4)
        .px(space::S5)
        .child(
            row()
                .key("zoom")
                .center_y()
                .gap(3.0)
                .grow(1.0)
                // **The real zoom, and a control.** It read a hardcoded 100%
                // while the canvas was at whatever the last fit left it at,
                // which is a readout that lies. Pressing it returns to 100%,
                // which is what the figure itself promises.
                .child(
                    text(format!("{}%", (zoom * 100.0).round() as i32))
                        .font(ui::control::mono_label_style())
                        .color(c(p.text_dim)),
                )
                .child(rune::icon(&ui::icon::CHEVRON, 9.0).color(c(p.text_faint)))
                .on_press(|st: &mut crate::State| st.zoom_reset()),
        )
        // D-51's share modal and its link are their own screen.
        .child(ui::chrome::unbuilt(button(
            "share",
            "Share",
            Emphasis::Primary,
            p,
        )))
        .child(ui::chrome::unbuilt(ui::control::icon_cell(
            "link",
            &ui::icon::LINK,
            false,
            p,
        )))
}

/// The selected node's name, with its kind's glyph.
fn node_header(
    p: Palette,
    name: &str,
    kind: Kind,
    renaming: Option<&rune::TextEdit>,
    resettable: bool,
) -> El {
    row()
        .key("node")
        .w_full()
        .h(32.0)
        .center_y()
        .gap(space::S3)
        .pl(space::S5)
        .pr(space::S3)
        // The node's own kind, not a hardcoded diamond. The layer rail stopped
        // guessing this once; an inspector header that still called every frame
        // an instance is the same defect one panel along.
        .child(
            rune::icon(kind_icon(kind), 13.0).color(c(if kind == Kind::Instance {
                p.accent
            } else {
                p.text_dim
            })),
        )
        // **The second place a name is written, and the same edit.** A header
        // that showed a name you could only change in the rail is a header
        // telling you where not to click.
        .child(renaming.map_or_else(
            || {
                text(name.to_owned())
                    .font(ui_style())
                    .color(c(p.text))
                    .grow(1.0)
            },
            |edit| {
                ui::control::field_shell(
                    "rename-head",
                    p,
                    ui::control::input(edit, "Name", p)
                        .on_edit(|st: &mut crate::State| &mut st.rename_field)
                        .on_submit(|st: &mut crate::State, _| st.commit_rename()),
                )
                .h(22.0)
            },
        ))
        // **Reset overrides, on an instance that has some.** Live only then:
        // on a frame there is nothing to reset to, and on a clean instance
        // the press would be a no-op pretending otherwise.
        .child(if resettable {
            ui::control::icon_cell("reset-ov", &ui::icon::RESET, false, p)
                .on_press(|st: &mut crate::State| st.reset_overrides())
        } else {
            ui::chrome::unbuilt(
                row()
                    .key("reset-ov")
                    .center()
                    .size(24.0, 24.0)
                    .child(rune::icon(&ui::icon::RESET, 14.0).color(c(p.text_faint))),
            )
        })
}

/// Align and distribute, as D-16 draws them: six cells, a gap, then two more.
fn align_row(p: Palette) -> El {
    use crate::align::{Axis, Edge};
    use ui::control::icon_cell;
    // **Every cell writes the parent's alignment**, because D-033 leaves a
    // child no position of its own: "align left" means the frame holding it
    // packs its children at the start of whichever axis runs left to right.
    let cell = |key: &'static str, icon, axis, edge| {
        icon_cell(key, icon, false, p).on_press(move |st: &mut crate::State| st.align(axis, edge))
    };
    row()
        .key("align")
        .w_full()
        .h(32.0)
        .center_y()
        .gap(space::S1)
        .px(space::S4)
        .child(cell(
            "a-l",
            &ui::icon::ALIGN_LEFT,
            Axis::Horizontal,
            Edge::Start,
        ))
        .child(cell(
            "a-c",
            &ui::icon::ALIGN_CENTER,
            Axis::Horizontal,
            Edge::Centre,
        ))
        .child(cell(
            "a-r",
            &ui::icon::ALIGN_RIGHT,
            Axis::Horizontal,
            Edge::End,
        ))
        .child(el().key("a-sp").w(space::S3).h(1.0))
        .child(cell(
            "a-t",
            &ui::icon::ALIGN_TOP,
            Axis::Vertical,
            Edge::Start,
        ))
        .child(cell(
            "a-m",
            &ui::icon::ALIGN_MIDDLE,
            Axis::Vertical,
            Edge::Centre,
        ))
        .child(cell(
            "a-b",
            &ui::icon::ALIGN_BOTTOM,
            Axis::Vertical,
            Edge::End,
        ))
        .child(row().key("a-grow").grow(1.0))
        .child(
            icon_cell("a-d", &ui::icon::DISTRIBUTE_V, false, p)
                .on_press(|st: &mut crate::State| st.distribute()),
        )
        // The overflow is D-16's; what belongs behind it is the alignments
        // this row has no cell for, and that is the context menu's todo.
        .child(ui::chrome::unbuilt(icon_cell(
            "a-more",
            &ui::icon::MORE,
            false,
            p,
        )))
}

/// X and Y, then rotation and the two flips.
///
/// **X and Y are disabled, and that is the document being honest.** Every frame
/// in the subset is auto layout (D-033), so a child's position is its parent's
/// to decide; a field that accepted a number here would be a control whose
/// value the next layout pass silently discards.
fn position_group(p: Palette, x: &str, y: &str) -> El {
    use ui::control::{Lead, NumField, icon_cell, num_field};
    ui::chrome::prop_group(
        "pos",
        vec![
            row()
                .key("xy")
                .w_full()
                .gap(space::S3)
                .child(num_field(
                    "f-x",
                    &NumField {
                        lead: Lead::Letter("X"),
                        value: x,
                        disabled: true,
                        ..NumField::default()
                    },
                    p,
                ))
                .child(num_field(
                    "f-y",
                    &NumField {
                        lead: Lead::Letter("Y"),
                        value: y,
                        disabled: true,
                        ..NumField::default()
                    },
                    p,
                )),
            row()
                .key("rot")
                .w_full()
                .center_y()
                .gap(space::S3)
                .child(ui::chrome::unbuilt(num_field(
                    "f-rot",
                    &NumField {
                        lead: Lead::Glyph(&ui::icon::ANGLE),
                        value: "0\u{00B0}",
                        ..NumField::default()
                    },
                    p,
                )))
                .child(ui::chrome::unbuilt(
                    row()
                        .key("flips")
                        .center_y()
                        .gap(space::S1)
                        .child(icon_cell("flip-h", &ui::icon::FLIP_H, false, p))
                        .child(icon_cell("flip-v", &ui::icon::FLIP_V, false, p)),
                )),
        ],
    )
}

/// Opacity and corner radius.
fn appearance_group(p: Palette, opacity: &str, radius: &str) -> El {
    use ui::control::{Lead, NumField, num_field};
    ui::chrome::prop_group(
        "ap",
        vec![
            row()
                .key("ap-row")
                .w_full()
                .gap(space::S3)
                .child(num_field(
                    "f-op",
                    &NumField {
                        lead: Lead::Glyph(&ui::icon::OPACITY),
                        value: opacity,
                        ..NumField::default()
                    },
                    p,
                ))
                .child(num_field(
                    "f-rad",
                    &NumField {
                        lead: Lead::Glyph(&ui::icon::RADIUS),
                        value: radius,
                        ..NumField::default()
                    },
                    p,
                )),
        ],
    )
}

/// The node's resolved fill: a swatch, its hex, and its alpha.
///
/// Resolved through the component library and the document's theme, which is
/// the same path the canvas takes, so the swatch and the rectangle on screen
/// cannot disagree.
fn fill_group(p: Palette, editor: &Editor, node: crdt::NodeId, active: doc::Active) -> El {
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
        .next_back()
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
                // D-31's picker, which the cycle stood in for.
                .on_press(move |st: &mut crate::State| {
                    st.open_picker(crate::picker::Target::Fill);
                }),
        ],
    )
}

/// Direction, gap, padding, alignment and sizing, read from the class string.
///
/// Every value here is the node's real layout (0034), so the panel cannot
/// disagree with the canvas: both read the same class string.
fn auto_layout_group(
    p: Palette,
    editor: &Editor,
    node: crdt::NodeId,
    active: doc::Active,
    field: usize,
    offset: usize,
) -> El {
    use ui::control::{Lead, NumField, num_field};
    let rows = crate::document::layout_fields(editor, node, active);
    let get = |label: &str| {
        rows.iter()
            .find(|(l, _)| *l == label)
            .map_or_else(String::new, |(_, v)| v.clone())
    };
    // A frame that is not auto layout has no direction or gap, and showing
    // zeroes would invent values it does not have.
    if rows.len() == 1 {
        return ui::chrome::prop_group(
            "al",
            vec![num_field(
                "f-none",
                &NumField {
                    value: "None",
                    disabled: true,
                    ..NumField::default()
                },
                p,
            )],
        );
    }
    let focused = |index: usize| index + offset == field;
    ui::chrome::prop_group(
        "al",
        vec![
            row()
                .key("al-dir")
                .w_full()
                .gap(space::S3)
                .child(stepper(
                    "f-dir",
                    &NumField {
                        lead: Lead::Glyph(&ui::icon::AUTO_LAYOUT),
                        value: &get("Direction"),
                        dropdown: true,
                        focused: focused(0),
                        ..NumField::default()
                    },
                    Field::Direction,
                    p,
                ))
                .child(stepper(
                    "f-align",
                    &NumField {
                        value: &get("Align"),
                        dropdown: true,
                        focused: focused(3),
                        ..NumField::default()
                    },
                    Field::Align,
                    p,
                )),
            row()
                .key("al-space")
                .w_full()
                .gap(space::S3)
                .child(stepper(
                    "f-gap",
                    &NumField {
                        lead: Lead::Glyph(&ui::icon::GAP),
                        value: &get("Gap"),
                        focused: focused(1),
                        ..NumField::default()
                    },
                    Field::Gap,
                    p,
                ))
                .child(stepper(
                    "f-pad",
                    &NumField {
                        lead: Lead::Glyph(&ui::icon::PADDING),
                        value: &get("Padding"),
                        focused: focused(2),
                        ..NumField::default()
                    },
                    Field::Padding,
                    p,
                )),
            row()
                .key("al-size")
                .w_full()
                .gap(space::S3)
                // `W` and `H` as letters, not glyphs. The artboard draws a
                // width mark and a height mark; IconMCP has neither, both are
                // requested, and the design system's own letter prefix is the
                // right stand-in in the meantime. Substituting a similar icon
                // is the thing the icon rule exists to stop.
                .child(stepper(
                    "f-w",
                    &NumField {
                        lead: Lead::Letter("W"),
                        value: &get("Width"),
                        dropdown: true,
                        focused: focused(4),
                        ..NumField::default()
                    },
                    Field::Width,
                    p,
                ))
                .child(stepper(
                    "f-h",
                    &NumField {
                        lead: Lead::Letter("H"),
                        value: &get("Height"),
                        dropdown: true,
                        focused: focused(5),
                        ..NumField::default()
                    },
                    Field::Height,
                    p,
                )),
        ],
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
fn variants_panel(p: Palette, editor: &Editor, field: usize) -> El {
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

/// How wide a variant's name column is.
///
/// Fixed, so every value field in the column starts at the same x. Letting the
/// label size itself put `variant` and `size` on two different lanes, which is
/// the vertical-alignment defect the design guide calls out by name.
const VARIANT_LABEL: f32 = 54.0;

/// Element keys for the variant rows.
const VARIANT_KEYS: &[&str] = &["vr0", "vr1", "vr2", "vr3"];

/// D-27's swatch list, from the **document's** variables.
///
/// `0013-v1-screens.md` D-27 is the theme and tokens panel: the `@theme` editor.
/// It drew `p.accent` and the rest of the editor's own palette, which is the
/// same defect the layer rail had before #26 one panel along: a panel showing
/// values nothing in the document holds.
///
/// Each swatch paints the value the **mode in force** resolves to, so the panel
/// and the canvas cannot disagree about what a token currently means.
fn theme_swatches(p: Palette, editor: &Editor, active: doc::Active) -> El {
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

/// Element keys for the swatch rows. Same reason as `LAYOUT_KEYS`: Rune wants a
/// `&'static str` and the names come from the document.
const SWATCH_KEYS: &[&str] = &[
    "sw0", "sw1", "sw2", "sw3", "sw4", "sw5", "sw6", "sw7", "sw8", "sw9", "sw10", "sw11",
];

/// What the 63 static screens pass for focus.
///
/// Out of range on purpose, so no row draws a ring: those screens are captured
/// against artboards that have no focused field, and a focus they never had
/// would read as a design change in every one of them.
pub(crate) const NO_FOCUS: usize = usize::MAX;
