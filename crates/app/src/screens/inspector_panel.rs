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
use super::inspector_layout::auto_layout_group;
use super::inspector_position::position_group;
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
        None,
        1,
        None,
        None,
        false,
        false,
        None,
        false,
        None,
        false,
        false,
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
    proto_panel: Option<El>,
    export_scale: u8,
    presence: Option<El>,
    entry: Option<&str>,
    padding_unlinked: bool,
    corners_unlinked: bool,
    colour_row: Option<usize>,
    stroke_unlinked: bool,
    effect_open: Option<crate::effects::Effect>,
    gradient_open: bool,
    image_open: bool,
    alt: Option<&rune::TextEdit>,
    grid_open: Option<usize>,
) -> El {
    let Some(node) = editor.selection().key() else {
        return page_inspector(p, editor, active, zoom, presence);
    };
    let proto_open = proto_panel.is_some();
    // D-37: the Code tab replaces the whole panel below the top row. The
    // tabs stay, because they are the way back.
    if code_open {
        let mut sections = vec![
            inspector_top(p, zoom, presence),
            inspect_code_tabs(p, true, false),
        ];
        sections.extend(code);
        return inspector(p, sections);
    }
    // D-38: the Prototype tab replaces the panel below the tabs.
    if let Some(panel) = proto_panel {
        return inspector(
            p,
            vec![
                inspector_top(p, zoom, presence),
                inspect_code_tabs(p, false, true),
                panel,
            ],
        );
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
        inspect_code_tabs(p, false, proto_open),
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
    ];
    if let Some(badge) = crate::proto_state::a11y_badge(editor, node, p) {
        sections.push(badge);
    }
    sections.extend(vec![
        prop_header("pos-h", "Position", None, p),
        position_group(p, editor, node, field, offset, entry),
        inspector_rule("r-pos", p),
    ]);
    // D-32: Selection colours sits between Position and Auto layout, and
    // only when the selection spans more than one colour (or more than one
    // layer): a single-colour selection has nothing to cross-replace.
    if let Some((header, body)) =
        super::colour_panel::selection_colours_group(p, editor, colour_row)
    {
        sections.push(header);
        sections.push(body);
        sections.push(inspector_rule("r-sc", p));
    }
    sections.extend(vec![
        prop_header(
            "al-h",
            "Auto layout",
            Some(
                ui::control::icon_cell("al-add", &ui::icon::ADD, false, p)
                    .on_press(|st: &mut crate::State| st.add_auto_layout()),
            ),
            p,
        ),
        auto_layout_group(
            p,
            editor,
            node,
            active,
            field,
            offset,
            entry,
            padding_unlinked,
        ),
        inspector_rule("r-al", p),
    ]);
    // The Layout grid section, frames only: a grid describes the frame it
    // decorates (`prop:layout-grid`, D-103's shape), and a grid on a text
    // node would be a control that draws nothing.
    if node_kind == Kind::Frame {
        sections.push(prop_header(
            "lg-h",
            "Layout grid",
            Some(super::layout_grid_panel::grid_add(p)),
            p,
        ));
        if let Some(body) = super::layout_grid_panel::grid_group(p, editor, node, grid_open) {
            sections.push(body);
        }
        sections.push(inspector_rule("r-lg", p));
    }
    sections.extend(vec![
        prop_header("ap-h", "Appearance", None, p),
        appearance_group(p, editor, node, field, offset, entry, corners_unlinked),
        inspector_rule("r-ap", p),
        prop_header(
            "fill-h",
            "Fill",
            Some(
                ui::control::icon_cell("fill-add", &ui::icon::ADD, false, p)
                    .on_press(|st: &mut crate::State| st.add_gradient()),
            ),
            p,
        ),
        super::paint_panel::fill_group(p, editor, node, active, gradient_open, image_open, alt),
        inspector_rule("r-fill", p),
        // **Ours, not D-16's.** The artboard puts Stroke, Effects and Export
        // here; none of the three is in the document format yet, and three
        // headers with nothing under them would be furniture. The theme is
        // real, it is what the fills above resolve against, and `V` cycles it.
        prop_header(
            "st-h",
            "Stroke",
            super::stroke_panel::stroke_header_control(p, editor, node, active),
            p,
        ),
        super::stroke_panel::stroke_group(p, editor, node, active, stroke_unlinked),
        inspector_rule("r-st", p),
        // D-31's Effects, live: the renderer draws drop and inner shadows
        // now, so the section grew its rows and its + menu. Blur joins the
        // menu when its passes land.
        prop_header(
            "fx-h",
            "Effects",
            Some(super::effects_panel::effects_add(p)),
            p,
        ),
    ]);
    if let Some(body) = super::effects_panel::effects_group(p, editor, node, effect_open) {
        sections.push(body);
    }
    sections.extend(vec![
        inspector_rule("r-fx", p),
        prop_header("th-h", "Theme", None, p),
        super::paint_panel::theme_swatches(p, editor, active),
        inspector_rule("r-th", p),
        prop_header("ex-h", "Export", None, p),
        super::paint_panel::export_group(p, &name, export_scale),
    ]);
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

/// D-37 and D-38: Inspect | Code | Prototype tabs, under the share row.
fn inspect_code_tabs(p: Palette, code: bool, proto: bool) -> El {
    rune::row()
        .key("ins-tabs-pad")
        .w_full()
        .px(ui::tokens::space::S5)
        .pb(ui::tokens::space::S4)
        .child(
            ui::chrome::rail_tab_strip(
                "ins-tabs",
                vec![
                    ui::chrome::rail_tab("Inspect", !code && !proto, p).on_press(
                        |st: &mut crate::State| {
                            st.inspector_code = false;
                            st.inspector_proto = false;
                            st.edits += 1;
                        },
                    ),
                    ui::chrome::rail_tab("Code", code && !proto, p).on_press(
                        |st: &mut crate::State| {
                            st.inspector_code = true;
                            st.inspector_proto = false;
                            st.edits += 1;
                        },
                    ),
                    ui::chrome::rail_tab("Prototype", proto && !code, p).on_press(
                        |st: &mut crate::State| {
                            st.inspector_code = false;
                            st.inspector_proto = true;
                            st.edits += 1;
                        },
                    ),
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
        sections.push(super::paint_panel::fill_group(
            p, editor, page, active, false, false, None,
        ));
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
pub(crate) fn stepper(
    key: &str,
    field: &ui::control::NumField<'_>,
    which: Field,
    p: Palette,
) -> El {
    ui::control::num_field(key, field, p)
        .on_press(move |st: &mut crate::State| st.step_layout(which, true))
        // Scrub to change: a horizontal drag moves the value a unit per
        // point. The base rides in the gesture's own scratch, so a scrub
        // measures from where the value was at the press rather than from
        // wherever the last event left it: every event is idempotent, like
        // every other drag in the app.
        .on_drag(
            move |st: &mut crate::State, d: &mut rune::Drag, _tx: &mut rune::Tx| {
                if d.phase == rune::Phase::Down {
                    let base = st
                        .doc
                        .editor
                        .selection()
                        .key()
                        .and_then(|node| which.read(&st.doc.editor, node));
                    d.data = base.unwrap_or(f32::NAN);
                }
                if d.phase == rune::Phase::Move && d.data.is_finite() && d.dx != 0.0 {
                    st.set_field_to(which, (d.data + d.dx).round());
                }
            },
        )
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
        // D-39: start presentation mode over the selected or first frame.
        .child(
            button("present", "Present", Emphasis::Secondary, p)
                .on_press(|st: &mut crate::State| st.start_presentation()),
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
        // D-16's overflow, live (0046): the batch arrangements the row has
        // no cell for, as a native popup like every other menu. Tidy and
        // distribute apply to a free-form (absolute) multi-selection; a
        // selection they cannot apply to is left alone, quietly.
        .child(icon_cell("a-more", &ui::icon::MORE, false, p).on_press(
            |_st: &mut crate::State, tx: &mut rune::Tx| {
                let menu = rune::PopupMenu::new()
                    .item(rune::PopupItem::new("tidy", "Tidy up"))
                    .item(rune::PopupItem::new(
                        "dist-h",
                        "Distribute horizontal spacing",
                    ))
                    .item(rune::PopupItem::new(
                        "dist-v",
                        "Distribute vertical spacing",
                    ));
                tx.popup_menu(
                    menu,
                    "a-more",
                    |st: &mut crate::State, picked, _| match picked {
                        Some("tidy") => st.tidy_up(),
                        Some("dist-h") => st.distribute_spacing(true),
                        Some("dist-v") => st.distribute_spacing(false),
                        _ => {}
                    },
                );
            },
        ))
}

/// Opacity and corner radius.
#[allow(clippy::too_many_arguments)]
fn appearance_group(
    p: Palette,
    editor: &Editor,
    node: crdt::NodeId,
    field: usize,
    offset: usize,
    entry: Option<&str>,
    corners_unlinked: bool,
) -> El {
    use ui::control::{Lead, NumField};
    let (opacity, radius) = crate::document::appearance_of(editor, node);
    let radii = crate::document::radii_of(editor, node);
    let uniform = radii.iter().all(|r| (r - radii[0]).abs() < 0.5);
    let open = corners_unlinked || !uniform;
    let focused_now = |index: usize| index + offset == field;
    let shown = |index: usize, value: String| match (entry, focused_now(index)) {
        (Some(entry), true) => format!("{entry}_"),
        _ => value,
    };
    let opacity = shown(6, format!("{}%", opacity.round() as i32));
    let radius = shown(
        7,
        if uniform {
            format!("{}", radius.round() as i32)
        } else {
            // The word, not a number that is only one corner's truth.
            "Mixed".to_owned()
        },
    );

    // D-29b's corners toggle, lit while the popover is the editor.
    let mut corners_toggle = row()
        .key("f-corners")
        .center()
        .size(22.0, 22.0)
        .radius(ui::tokens::radius::CONTROL)
        .child(rune::icon(&ui::icon::CORNERS, 11.0).color(if open {
            c(p.text)
        } else {
            c(p.text_dim)
        }))
        .on_press(|st: &mut crate::State| st.toggle_corners());
    if open {
        corners_toggle = corners_toggle.fill(c(p.well));
    }

    // D-29b's blend menu: only what the canvas renders is offered, so a
    // mode that would silently draw as Normal is refused by absence. The
    // rest of the CSS set sits in the parity-gap table with its reason.
    let blend = crate::document::blend_word(editor, node);
    let blend_field = ui::control::num_field(
        "f-blend",
        &NumField {
            value: blend,
            dropdown: true,
            ..NumField::default()
        },
        p,
    )
    .on_press(move |_st: &mut crate::State, tx: &mut rune::Tx| {
        let menu = rune::PopupMenu::picker(
            [
                ("normal", "Normal"),
                ("multiply", "Multiply"),
                ("screen", "Screen"),
                ("plus-lighter", "Plus lighter"),
            ],
            blend,
        );
        tx.popup_menu(menu, "f-blend", |st: &mut crate::State, picked, _| {
            if let Some(choice) = picked {
                st.choose_blend(choice);
            }
        });
    });

    let mut rows = vec![
        row()
            .key("ap-row")
            .w_full()
            .gap(space::S3)
            .child(stepper(
                "f-op",
                &NumField {
                    lead: Lead::Glyph(&ui::icon::OPACITY),
                    value: &opacity,
                    mixed: crate::batch::mixed(editor, Field::Opacity)
                        && !(entry.is_some() && focused_now(6)),
                    focused: focused_now(6),
                    ..NumField::default()
                },
                Field::Opacity,
                p,
            ))
            .child(blend_field),
        row()
            .key("ap-rad-row")
            .w_full()
            .gap(space::S2)
            .child(stepper(
                "f-rad",
                &NumField {
                    lead: Lead::Glyph(&ui::icon::RADIUS),
                    value: &radius,
                    mixed: crate::batch::mixed(editor, Field::Radius)
                        && !(entry.is_some() && focused_now(7)),
                    focused: focused_now(7),
                    ..NumField::default()
                },
                Field::Radius,
                p,
            ))
            .child(corners_toggle),
    ];
    if open {
        let corner = |key: &'static str, letters: &'static str, which: Field, index: usize| {
            stepper(
                key,
                &NumField {
                    lead: Lead::Letter(letters),
                    value: &shown(
                        index,
                        format!("{}", radii[which.corner().unwrap_or(0)].round() as i32),
                    ),
                    focused: focused_now(index),
                    ..NumField::default()
                },
                which,
                p,
            )
        };
        rows.push(
            row()
                .key("ap-corners-top")
                .w_full()
                .gap(space::S3)
                .child(corner("f-ctl", "TL", Field::CornerTL, 20))
                .child(corner("f-ctr", "TR", Field::CornerTR, 21)),
        );
        rows.push(
            row()
                .key("ap-corners-bottom")
                .w_full()
                .gap(space::S3)
                .child(corner("f-cbl", "BL", Field::CornerBL, 23))
                .child(corner("f-cbr", "BR", Field::CornerBR, 22)),
        );
    }
    ui::chrome::prop_group("ap", rows)
}

/// What the 63 static screens pass for focus.
///
/// Out of range on purpose, so no row draws a ring: those screens are captured
/// against artboards that have no focused field, and a focus they never had
/// would read as a design change in every one of them.
pub(crate) const NO_FOCUS: usize = usize::MAX;
