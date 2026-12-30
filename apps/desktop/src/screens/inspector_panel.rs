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
    live_inspector_full(
        p,
        editor,
        field,
        active,
        zoom,
        renaming,
        Vec::new(),
        Vec::new(),
        false,
        1,
        None,
        None,
    )
}

/// The full inspector, with the Typography section prebuilt by the caller.
///
/// Prebuilt because D-30's rows read half the `State` — the resolved run,
/// the theme's scale — and this function deliberately sees only the editor.
#[allow(clippy::too_many_arguments)]
pub(super) fn live_inspector_full(
    p: Palette,
    editor: &Editor,
    field: usize,
    active: doc::Active,
    zoom: f32,
    renaming: Option<(crdt::NodeId, &rune::TextEdit)>,
    typography: Vec<El>,
    code: Vec<El>,
    code_open: bool,
    export_scale: u8,
    presence: Option<El>,
    entry: Option<&str>,
) -> El {
    let Some(node) = editor.selection().key() else {
        return page_inspector(p, editor, active, zoom, presence);
    };
    // D-37: the Code tab replaces the whole panel below the top row. The
    // tabs stay, because they are the way back.
    if code_open {
        let mut sections = vec![inspector_top(p, zoom, presence), inspect_code_tabs(p, true)];
        sections.extend(code);
        return inspector(p, sections);
    }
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

    let mut sections = vec![
        inspector_top(p, zoom, presence),
        inspect_code_tabs(p, false),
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
        position_group(p, editor, node, field, offset, entry),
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
        auto_layout_group(p, editor, node, active, field, offset, entry),
        inspector_rule("r-al", p),
        prop_header("ap-h", "Appearance", None, p),
        appearance_group(p, editor, node, field, offset, entry),
        inspector_rule("r-ap", p),
        prop_header("fill-h", "Fill", None, p),
        super::paint_panel::fill_group(p, editor, node, active),
        inspector_rule("r-fill", p),
        // **Ours, not D-16's.** The artboard puts Stroke, Effects and Export
        // here; none of the three is in the document format yet, and three
        // headers with nothing under them would be furniture. The theme is
        // real, it is what the fills above resolve against, and `V` cycles it.
        prop_header(
            "st-h",
            "Stroke",
            super::paint_panel::stroke_header_control(p, editor, node, active),
            p,
        ),
        super::paint_panel::stroke_group(p, editor, node, active),
        inspector_rule("r-st", p),
        // **Effects stays a header** (D-31's other half): the format carries
        // shadow tokens, but this renderer has no blur — a control that wrote
        // an invisible shadow would be worse than one that says not yet.
        ui::chrome::unbuilt(prop_header("fx-h", "Effects", None, p)),
        inspector_rule("r-fx", p),
        prop_header("th-h", "Theme", None, p),
        super::paint_panel::theme_swatches(p, editor, active),
        inspector_rule("r-th", p),
        prop_header("ex-h", "Export", None, p),
        super::paint_panel::export_group(p, &name, export_scale),
    ];
    // Variants belong to an instance and nothing else, so the section is absent
    // rather than empty when the selection is a frame.
    if node_kind == Kind::Instance {
        sections.insert(4, super::instance_panel::variants_panel(p, editor, field));
    }
    // Typography belongs to a text node and nothing else, in the artboard's
    // position: after the node header and alignment, before Position.
    if node_kind == Kind::Text && !typography.is_empty() {
        let at = sections.len().min(4);
        for (offset, section) in typography.into_iter().enumerate() {
            sections.insert(at + offset, section);
        }
    }
    inspector(p, sections)
}

/// D-37's Inspect | Code tabs, under the share row.
fn inspect_code_tabs(p: Palette, code: bool) -> El {
    rune::row()
        .key("ins-tabs-pad")
        .w_full()
        .px(ui::tokens::space::S5)
        .pb(ui::tokens::space::S4)
        .child(
            ui::chrome::rail_tab_strip(
                "ins-tabs",
                vec![
                    ui::chrome::rail_tab("Inspect", !code, p).on_press(|st: &mut crate::State| {
                        st.inspector_code = false;
                        st.edits += 1;
                    }),
                    ui::chrome::rail_tab("Code", code, p).on_press(|st: &mut crate::State| {
                        st.inspector_code = true;
                        st.edits += 1;
                    }),
                ],
                p,
            )
            .grow(1.0),
        )
}

/// **D-15** -- the inspector with nothing selected.
///
/// Not an empty panel. The artboard keeps the top bar, says what to do, and
/// then shows the *page's* own properties, because with nothing selected the
/// page is what you are looking at. A panel that went blank would make the
/// most common state in the editor the one that tells you least.
fn page_inspector(
    p: Palette,
    editor: &Editor,
    active: doc::Active,
    zoom: f32,
    presence: Option<El>,
) -> El {
    let mut sections = vec![
        inspector_top(p, zoom, presence),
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
        sections.push(super::paint_panel::fill_group(p, editor, page, active));
    }
    inspector(p, sections)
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

/// The inspector's top bar: the zoom, who else is here, Share, and the link.
fn inspector_top(p: Palette, zoom: f32, presence: Option<El>) -> El {
    row()
        .key("ins-top")
        .w_full()
        .h(40.0)
        .center_y()
        .gap(space::S4)
        .px(space::S5)
        // D-47's avatar stack, present only when somebody else is — the
        // top bar is tight enough that an empty strip would still spend
        // the gap.
        .children(presence)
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
        // D-51: the share modal, and a link that renders at `view.`.
        .child(
            button("share", "Share", Emphasis::Primary, p)
                .on_press(|st: &mut crate::State| st.open_share()),
        )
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
        // **A mirror of the rename, never a second input.** The first version
        // mounted another live field over the same `TextEdit` here, and two
        // shown inputs both claiming the model's focus left Rune focusing
        // neither: the rail's rename drew a caret while every keystroke fell
        // on the floor. No rename begins at this header (the rail's double
        // press and the Object menu are the entries), so it only has to show
        // the text as it is typed, and the rail keeps the one real field.
        .child(renaming.map_or_else(
            || {
                text(name.to_owned())
                    .font(ui_style())
                    .color(c(p.text))
                    .grow(1.0)
            },
            |edit| {
                text(edit.text.clone())
                    .font(ui_style())
                    .color(c(p.text))
                    .grow(1.0)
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
fn position_group(
    p: Palette,
    editor: &Editor,
    node: crdt::NodeId,
    field: usize,
    offset: usize,
    entry: Option<&str>,
) -> El {
    use ui::control::{Lead, NumField, icon_cell, num_field};
    let info = crate::position::info(editor, node);
    let focused_now = |index: usize| index + offset == field;
    let shown = |index: usize, value: &str| match (entry, focused_now(index)) {
        (Some(entry), true) => format!("{entry}_"),
        _ => value.to_owned(),
    };
    let x = shown(8, &info.x);
    let y = shown(9, &info.y);
    ui::chrome::prop_group(
        "pos",
        vec![
            row()
                .key("xy")
                .w_full()
                .gap(space::S3)
                .child(stepper(
                    "f-x",
                    &NumField {
                        lead: Lead::Letter("X"),
                        value: &x,
                        // The artboard's greyed pair: a flow child's place
                        // belongs to its parent until Absolute is on.
                        disabled: !info.editable,
                        focused: focused_now(8),
                        ..NumField::default()
                    },
                    Field::X,
                    p,
                ))
                .child(stepper(
                    "f-y",
                    &NumField {
                        lead: Lead::Letter("Y"),
                        value: &y,
                        disabled: !info.editable,
                        focused: focused_now(9),
                        ..NumField::default()
                    },
                    Field::Y,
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
fn appearance_group(
    p: Palette,
    editor: &Editor,
    node: crdt::NodeId,
    field: usize,
    offset: usize,
    entry: Option<&str>,
) -> El {
    use ui::control::{Lead, NumField};
    let (opacity, radius) = crate::document::appearance_of(editor, node);
    let focused_now = |index: usize| index + offset == field;
    let shown = |index: usize, value: String| match (entry, focused_now(index)) {
        (Some(entry), true) => format!("{entry}_"),
        _ => value,
    };
    let opacity = shown(6, format!("{}%", opacity.round() as i32));
    let radius = shown(7, format!("{}", radius.round() as i32));
    ui::chrome::prop_group(
        "ap",
        vec![
            row()
                .key("ap-row")
                .w_full()
                .gap(space::S3)
                .child(stepper(
                    "f-op",
                    &NumField {
                        lead: Lead::Glyph(&ui::icon::OPACITY),
                        value: &opacity,
                        focused: focused_now(6),
                        ..NumField::default()
                    },
                    Field::Opacity,
                    p,
                ))
                .child(stepper(
                    "f-rad",
                    &NumField {
                        lead: Lead::Glyph(&ui::icon::RADIUS),
                        value: &radius,
                        focused: focused_now(7),
                        ..NumField::default()
                    },
                    Field::Radius,
                    p,
                )),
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
    entry: Option<&str>,
) -> El {
    use ui::control::{Lead, NumField, num_field};
    let rows = crate::document::layout_fields(editor, node, active);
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

/// D-29's checkbox rows: the 14px tick and its label, one press target.
fn check_row(key: &'static str, label: &'static str, on: bool, p: Palette) -> El {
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

/// What the 63 static screens pass for focus.
///
/// Out of range on purpose, so no row draws a ring: those screens are captured
/// against artboards that have no focused field, and a focus they never had
/// would read as a design change in every one of them.
pub(crate) const NO_FOCUS: usize = usize::MAX;
