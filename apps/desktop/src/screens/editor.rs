//! The editor screens. All three are the same shell with one difference each,
//! which is exactly how `0013-v1-screens.md` describes them.

use client::Editor;
use client::tree::{self, Kind};
use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::{
    TabKind, artwork_frame, field_row, inspector, rail, rail_header, rail_tabs, section_header,
    section_row, tab, tab_bar,
};
use ui::control::{Emphasis, Layer, LayerKind, body_style, button, page_row, ui_style};
use ui::tokens::{Palette, radius, space};

use super::inspector_panel::NO_FOCUS;

/// `client`'s kind, as the one `ui` draws.
///
/// Two enums because `client` depends on `ui` and the arrow cannot point back.
/// One `match` is a cheap price for an acyclic graph.
const fn layer_kind(kind: Kind) -> LayerKind {
    match kind {
        Kind::Frame => LayerKind::Frame,
        Kind::Text => LayerKind::Text,
        Kind::Instance => LayerKind::Instance,
    }
}

pub(super) fn left_rail(
    p: Palette,
    rows: &[client::tree::Row],
    collapsed: &std::collections::HashSet<crdt::NodeId>,
    folded: &std::collections::HashSet<crate::Section>,
    file: &str,
) -> El {
    left_rail_renaming(p, rows, collapsed, folded, file, None, &[])
}

/// One row of the pages list.
///
/// A name and an id rather than a node, because `crates/ui` draws it and the
/// rail that builds it is the only thing that should be reading a document.
pub(crate) struct PageRow {
    pub node: crdt::NodeId,
    pub name: String,
    pub active: bool,
}

/// [`left_rail`], with one row's name being edited in place.
pub(super) fn left_rail_renaming(
    p: Palette,
    rows: &[client::tree::Row],
    collapsed: &std::collections::HashSet<crdt::NodeId>,
    folded: &std::collections::HashSet<crate::Section>,
    file: &str,
    renaming: Option<(crdt::NodeId, &rune::TextEdit)>,
    pages: &[PageRow],
) -> El {
    let mut layers = col().key("layers").w_full().px(space::S2);
    for (i, row) in rows.iter().enumerate() {
        // Only an expandable row gets a fold control; a leaf keeps the spacer
        // that holds its glyph in the same lane as its siblings'.
        let node = row.expandable.then_some(row.node);
        // The row being renamed draws a field where its name is, and nothing
        // else about it changes: the indent, the glyph lane and the height
        // stay put, so the row does not jump under the pointer that started
        // the edit.
        let field = renaming
            .filter(|(target, _)| *target == row.node)
            .map(|(_, edit)| {
                ui::control::field_shell(
                    "rename",
                    p,
                    ui::control::input(edit, "Name", p)
                        .on_edit(|st: &mut crate::State| &mut st.rename_field)
                        .on_submit(|st: &mut crate::State, _| st.commit_rename()),
                )
                .h(20.0)
            });
        let editing = field.is_some();
        layers = layers.child(
            ui::control::layer_row_named(
                &format!("l{i}"),
                &Layer {
                    label: row.label.as_str(),
                    depth: row.depth,
                    kind: layer_kind(row.kind),
                    selected: row.selected,
                    // Every tree is fully walked, so an expandable row is an
                    // open one. Collapsing is D-24's, and a triangle that
                    // pointed right while its children were plainly listed
                    // under it would be a control lying about its own state.
                    open: row.expandable.then(|| !collapsed.contains(&row.node)),
                    count: None,
                },
                node.map(|node| {
                    ui::chrome::fold_control(!collapsed.contains(&node), p)
                        .on_press(move |st: &mut crate::State| st.toggle_layer(node))
                }),
                field,
                p,
            )
            // The layers panel is a way to select, not only a way to look.
            // This is the one interaction the shell itself implies.
            // The row selects; its triangle folds. Two controls in one row,
            // which is why the triangle carries its own handler rather than
            // the row deciding from where the press landed.
            //
            // A press while this row is being renamed would steal the keyboard
            // back from the field it just opened.
            .on_press(move |st: &mut crate::State| {
                if !editing {
                    st.select_visible(i);
                }
            })
            // **Double-click renames**, which is where every tree in every
            // editor puts it.
            .on_double_press(move |st: &mut crate::State| st.rename_visible(i)),
        );
    }

    rail(
        p,
        vec![
            rail_header("file", file, p).on_press(|st: &mut crate::State| st.toggle_rail()),
            // The three panels the rail can show. Design is the only one built;
            // the other two are D-26 and D-27 and are not pretended to work.
            // Components is D-26 and Theme is D-27; neither panel exists, so
            // the two tabs are drawn because the artboard draws them and
            // dimmed because pressing them would show nothing.
            row()
                .key("rail-tabs-row")
                .w_full()
                .child(rail_tabs("rail-tabs", &[("Design", true)], p).w(76.0))
                .child(ui::chrome::unbuilt(
                    rail_tabs(
                        "rail-tabs-off",
                        &[("Components", false), ("Theme", false)],
                        p,
                    )
                    .grow(1.0),
                )),
            section_row(
                "pages-h",
                "Pages",
                Some(&ui::icon::PAGE),
                Some(!folded.contains(&crate::Section::Pages)),
                // **The only way to make one.** A section header with an `+`
                // is where every tool with pages puts it, and the alternative
                // was a list you could look at and not add to.
                Some(
                    ui::control::icon_cell("pg-add", &ui::icon::ADD, false, p)
                        .on_press(|st: &mut crate::State| st.new_page()),
                ),
                p,
            )
            .on_press(|st: &mut crate::State| st.toggle_section(crate::Section::Pages)),
            // **The document's pages** (D-100), one row each. A page is a
            // node under the root, so this list is the document rather than a
            // picture of one: the row that is lit is the page the layer tree
            // below it is showing.
            if folded.contains(&crate::Section::Pages) {
                col().key("pages")
            } else {
                let mut list = col().key("pages").w_full().px(space::S2);
                for (index, page) in pages.iter().enumerate() {
                    let node = page.node;
                    list = list.child(
                        page_row(&format!("pg{index}"), &page.name, page.active, p)
                            .on_press(move |st: &mut crate::State| st.choose_page(node))
                            .on_double_press(move |st: &mut crate::State| st.begin_rename(node)),
                    );
                }
                list
            },
            el().key("rule").w_full().h(1.0).fill(c(p.line)),
            section_row(
                "layers-h",
                "Layers",
                Some(&ui::icon::LAYERS),
                Some(!folded.contains(&crate::Section::Layers)),
                None,
                p,
            )
            .on_press(|st: &mut crate::State| st.toggle_section(crate::Section::Layers)),
            if folded.contains(&crate::Section::Layers) {
                col().key("layers-folded")
            } else {
                layers
            },
        ],
    )
}

/// The glyph for a node kind, shared by the rail and the inspector header.
pub(super) const fn kind_icon(kind: Kind) -> &'static rune::Icon {
    match kind {
        Kind::Frame => &ui::icon::FRAME,
        Kind::Text => &ui::icon::TYPE,
        Kind::Instance => &ui::icon::INSTANCE,
    }
}

pub(super) fn right_inspector(p: Palette, node: Option<&str>) -> El {
    let Some(name) = node else {
        return inspector(
            p,
            vec![
                section_header("none-h", "DESIGN", p),
                col().key("none").w_full().padding(space::S5).child(
                    text("Nothing selected")
                        .font(body_style())
                        .color(c(p.text_faint)),
                ),
            ],
        );
    };

    inspector(
        p,
        vec![
            row()
                .key("ins-top")
                .w_full()
                .h(40.0)
                .center_y()
                .gap(space::S4)
                .px(space::S5)
                .child(text("100%").font(body_style()).color(c(p.text_dim)))
                .child(button("share", "Share", Emphasis::Primary, p)),
            row()
                .key("node")
                .w_full()
                .h(32.0)
                .center_y()
                .gap(space::S3)
                .px(space::S5)
                .child(rune::icon(&ui::icon::INSTANCE, 14.0).color(c(p.accent)))
                .child(text(name).font(ui_style()).color(c(p.text))),
            row()
                .key("align")
                .w_full()
                .h(32.0)
                .center_y()
                .gap(space::S4)
                .px(space::S5)
                .child(rune::icon(&ui::icon::ALIGN_LEFT, 16.0).color(c(p.text_dim)))
                .child(rune::icon(&ui::icon::ALIGN_CENTER, 16.0).color(c(p.text_dim)))
                .child(rune::icon(&ui::icon::ALIGN_RIGHT, 16.0).color(c(p.text_dim)))
                .child(rune::icon(&ui::icon::DISTRIBUTE_H, 16.0).color(c(p.text_dim))),
            section_header("pos-h", "POSITION", p),
            col()
                .key("pos")
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .child(field_row("x", "X", "0", p))
                .child(field_row("y", "Y", "0", p)),
            section_header("al-h", "AUTO LAYOUT", p),
            col()
                .key("al")
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .child(field_row("gap", "Gap", "8", p))
                .child(field_row("pad", "Padding", "20", p)),
            section_header("ap-h", "APPEARANCE", p),
            col()
                .key("ap")
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .child(field_row("op", "Opacity", "100%", p))
                .child(field_row("rad", "Radius", "8", p)),
            section_header("fill-h", "FILL", p),
            col()
                .key("fill")
                .w_full()
                .gap(space::S2)
                .px(space::S5)
                .child(field_row("f", "Fill", "2563EB", p)),
        ],
    )
}

pub(super) fn canvas(p: Palette, selected: bool) -> El {
    col()
        .key("canvas")
        .grow(1.0)
        .h_full()
        .fill(c(p.canvas))
        .child(
            row()
                .key("art")
                .gap(space::S9)
                .padding(space::S9)
                .child(artwork_frame(
                    "desktop",
                    "Desktop · 1440",
                    300.0,
                    240.0,
                    p,
                    selected,
                ))
                .child(artwork_frame(
                    "mobile",
                    "Mobile · 390",
                    150.0,
                    240.0,
                    p,
                    false,
                )),
        )
        .child(
            row()
                .key("dock-wrap")
                .w_full()
                .grow(1.0)
                .center()
                .child(crate::tools::dock(crate::tools::Tool::Select, p)),
        )
}

/// The gallery's status bar: D-16's strip with the artboard's own values.
///
/// **One argument, because only one of the six differs between screens.** The
/// sync state, the breakpoint and the size are the same on every editor
/// artboard; what changes is the note in the middle, which is why that is what
/// the caller passes. The structured version is [`ui::chrome::status_bar`],
/// and live mode fills every field from the document.
pub(super) fn status_bar(p: Palette, note: &str) -> El {
    ui::chrome::status_bar(
        p,
        &ui::chrome::Status {
            tone: p.accept,
            sync: "Synced",
            saved: note,
            breakpoint: 2,
            size: "1440 × 900",
            agent: true,
        },
    )
}

/// **D-16** — the screen the product is judged on.
pub(super) fn node_selected(p: Palette) -> El {
    col()
        .key("d16")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(tab_bar(
            p,
            vec![
                tab("t0", "Dashboard", TabKind::Dashboard, false, p),
                tab("t1", "Checkout flow", TabKind::File, true, p),
            ],
        ))
        .child(
            row()
                .key("body")
                .w_full()
                .grow(1.0)
                .child(left_rail(
                    p,
                    &client::tree::rows(&crate::document::seeded()),
                    &std::collections::HashSet::new(),
                    &std::collections::HashSet::new(),
                    "Checkout flow",
                ))
                .child(canvas(p, true))
                .child(super::inspector_panel::live_inspector(
                    p,
                    &crate::document::seeded(),
                    NO_FOCUS,
                    doc::Active::light(),
                    1.0,
                )),
        )
        .child(status_bar(p, "Saved 3 min ago"))
}

/// **D-15** — same shell, nothing selected.
pub(super) fn nothing_selected(p: Palette) -> El {
    col()
        .key("d15")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(tab_bar(
            p,
            vec![tab("t1", "Checkout flow", TabKind::File, true, p)],
        ))
        .child(
            row()
                .key("body")
                .w_full()
                .grow(1.0)
                .child(left_rail(
                    p,
                    &client::tree::rows(&crate::document::seeded_unselected()),
                    &std::collections::HashSet::new(),
                    &std::collections::HashSet::new(),
                    "Checkout flow",
                ))
                .child(canvas(p, false))
                .child(right_inspector(p, None)),
        )
        .child(status_bar(p, "Saved 3 min ago"))
}

/// **D-16F** — focus mode: both side panels gone, canvas edge to edge.
pub(super) fn focus_mode(p: Palette) -> El {
    col()
        .key("d16f")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(tab_bar(
            p,
            vec![tab("t1", "Checkout flow", TabKind::File, true, p)],
        ))
        .child(row().key("body").w_full().grow(1.0).child(canvas(p, true)))
        .child(status_bar(p, "Focus mode · ⇧⌘\\ to exit"))
}

/// The editor shell with an arbitrary panel swapped in. Every remaining editor
/// screen in the design file is this plus one difference, which is why the
/// shell is built once rather than per screen.
pub(super) fn with_panels(
    p: Palette,
    key: &'static str,
    rail_override: Option<El>,
    inspector_override: Option<El>,
    status: &str,
    overlay: Option<El>,
) -> El {
    let body = row()
        .key("body")
        .w_full()
        .grow(1.0)
        .child(rail_override.unwrap_or_else(|| {
            left_rail(
                p,
                &client::tree::rows(&crate::document::seeded()),
                &std::collections::HashSet::new(),
                &std::collections::HashSet::new(),
                "Checkout flow",
            )
        }))
        .child(canvas(p, true))
        .child(inspector_override.unwrap_or_else(|| {
            super::inspector_panel::live_inspector(
                p,
                &crate::document::seeded(),
                NO_FOCUS,
                doc::Active::light(),
                1.0,
            )
        }));

    let mut stack = col()
        .key(key)
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(tab_bar(
            p,
            vec![tab("t1", "Checkout flow", TabKind::File, true, p)],
        ))
        .child(body)
        .child(status_bar(p, status));

    if let Some(o) = overlay {
        stack = stack.child(o);
    }
    stack
}

/// **The live screen.** D-16, rendered from a document the `Editor` owns.
///
/// Same shell as [`node_selected`], and that is the point: what changed is
/// where the layer tree and the inspector get their content, not how they look.
/// The status bar says so, because a screenshot of this and a screenshot of the
/// static D-16 are otherwise the same picture.
/// The live canvas: **one Rune element owning a custom GPU draw** (D-005).
///
/// The static screens draw `artwork_frame` placeholders here. This draws the
/// real document, laid out by `rune-layout` and rasterised by `crates/canvas` —
/// so when the inspector changes a gap, what moves on screen is the thing the
/// file describes rather than a picture of it.
/// How far the toolbar dock floats above the canvas region's foot.
const DOCK_FOOT: f32 = 28.0;

/// **D-21** -- what the canvas says before anything is on it.
///
/// Three sizes rather than one button, because "add a frame" has no useful
/// default: a designer opening a file already knows whether they are drawing a
/// phone or a desktop, and asking costs one click less than drawing the wrong
/// one and resizing it. The sizes are the breakpoints from `--breakpoint-*`,
/// so the frame you get is the one the document's own variants are written
/// against.
pub(crate) const FIRST_FRAMES: &[(&str, f32, f32)] = &[
    ("Desktop", 1440.0, 900.0),
    ("Tablet", 768.0, 1024.0),
    ("Mobile", 390.0, 844.0),
];

fn empty_canvas(p: Palette) -> El {
    let mut sizes = row().key("sizes").center_y().gap(space::S4);
    for (label, w, h) in FIRST_FRAMES {
        let (w, h) = (*w, *h);
        sizes = sizes.child(
            col()
                .key(*label)
                .center()
                .gap(space::S1)
                .px(space::S6)
                .py(space::S4)
                .radius(radius::CARD)
                .fill(c(p.well))
                .border(1.0, c(p.line))
                .child(text(*label).font(ui_style()).color(c(p.text)))
                .child(
                    text(format!("{} \u{00D7} {}", w as i64, h as i64))
                        .font(ui::control::micro_mono_style())
                        .color(c(p.text_faint)),
                )
                .on_press(move |st: &mut crate::State| st.insert_frame(w, h)),
        );
    }
    col()
        .key("empty")
        .w_full()
        .grow(1.0)
        .center()
        .gap(space::S5)
        .child(rune::icon(&ui::icon::FRAME, 40.0).color(c(p.line_strong)))
        .child(
            text("Add your first frame")
                .font(ui::control::title_style())
                .color(c(p.text)),
        )
        .child(
            text("Pick a size to get started.")
                .font(body_style())
                .color(c(p.text_faint)),
        )
        .child(sizes)
}

pub(super) fn live_canvas(p: Palette, dock: El, empty: bool) -> El {
    if empty {
        // The GPU slot is left out rather than drawn empty: there is nothing
        // to put in it, and the compositor already draws the UI alone when the
        // slot is absent.
        return col()
            .key("canvas")
            .grow(1.0)
            .h_full()
            .fill(c(p.canvas))
            .child(empty_canvas(p))
            .child(
                row()
                    .key("dock")
                    .w_full()
                    .center_y()
                    .pb(DOCK_FOOT)
                    .child(row().key("dl").grow(1.0))
                    .child(dock)
                    .child(row().key("dr").grow(1.0)),
            );
    }
    col()
        .key("canvas")
        .grow(1.0)
        .h_full()
        .fill(c(p.canvas))
        .child(
            rune::effect(crate::canvas_host::SLOT)
                .key(crate::canvas_host::KEY)
                .w_full()
                .grow(1.0)
                // **`live_only`, because this runs on every mouse move.**
                // Committing here would rebuild the whole element tree sixty
                // times a second to store two floats nothing draws.
                .on_pointer_move_local(|st: &mut crate::State, e: rune::PointerEvent, tx| {
                    st.pointer = Some((e.x, e.y));
                    // The event carries the element's own size, which is the
                    // only exact source for it: the view function never sees a
                    // layout result.
                    st.canvas_slot = (e.w, e.h);
                    tx.live_only();
                })
                .on_press(|st: &mut crate::State| st.press_canvas())
                // Shift adds to the selection rather than replacing it, which
                // is the one chord every tool binds the same way.
                .on_press_with(rune::Mods::SHIFT, |st: &mut crate::State| {
                    st.toggle_at_pointer();
                })
                // **Drag with the hand pans.** Until this the hand was a tool
                // you could pick that moved nothing, which is worse than one
                // that is visibly unavailable.
                // **What a drag means is decided at the press**, not per
                // move: deciding each step lets a drag change its mind because
                // the pointer wandered off the handle it started on, which is
                // the classic way a resize turns into a pan.
                .on_drag(
                    |st: &mut crate::State, d: &mut rune::Drag, tx: &mut rune::Tx| {
                        // Decided on the first event of the drag, from the
                        // press point the event itself carries.
                        if st.drag.is_none() {
                            st.begin_drag(d.start_x, d.start_y);
                        }
                        st.drag_by(d.dx, d.dy);
                        // A pan is `Live` state the compositor reads, so it
                        // does not rebuild the tree. A resize edits the
                        // document, which the inspector and the rail both
                        // read, so it must.
                        if matches!(st.drag, Some(crate::edit::Drag::Pan { .. })) {
                            tx.live_only();
                        }
                    },
                )
                .on_drag_end(
                    |st: &mut crate::State, _out: rune::DragOutcome, _tx: &mut rune::Tx| {
                        st.end_drag();
                    },
                ),
        )
        // **In the column, not floating over it.** D-16 draws the dock over
        // the canvas; Rune's overlay anchors to a side of a keyed element,
        // which would put it outside. In the column it lands at exactly the
        // artboard's y, because the artboard leaves the same strip clear, and
        // the only real difference is that the slot is 50 points shorter --
        // which culling notices and a person does not. It moves to an overlay
        // when panning can take artwork under it.
        .child(
            row()
                .key("dock")
                .w_full()
                .center_y()
                // 28 from the canvas region's foot, which is what the artboard
                // gives the dock. It is a literal rather than a scale step
                // because the artboard's is: 28 sits between `S8` and `S9`,
                // and rounding to either moves the dock visibly.
                .pb(DOCK_FOOT)
                .child(row().key("dl").grow(1.0))
                .child(dock)
                .child(row().key("dr").grow(1.0)),
        )
}

/// The editor, on a named file.
///
/// `file` is the name the server gave the document (D-086) rather than a
/// fixture's: the tab is how a person knows which of their files they are
/// looking at, and `Checkout flow` on every one of them is the version of this
/// screen that cannot be used.
/// Everything the live editor draws from, in one place.
///
/// **A struct because twelve positional arguments is not a signature.** Six of
/// these are references and three are booleans; a call site that transposed
/// two would compile and render something plausible.
pub(crate) struct Live<'a> {
    pub p: Palette,
    pub editor: &'a Editor,
    pub field: usize,
    pub active: doc::Active,
    pub file: &'a str,
    pub status: &'a ui::chrome::Status<'a>,
    pub dock: El,
    pub rail: bool,
    pub zoom: f32,
    pub rows: Vec<client::tree::Row>,
    pub collapsed: &'a std::collections::HashSet<crdt::NodeId>,
    pub folded: &'a std::collections::HashSet<crate::Section>,
    /// The layer being renamed in place, and the field holding the new name.
    pub renaming: Option<(crdt::NodeId, &'a rune::TextEdit)>,
    /// The document's pages, and which one is being shown.
    pub pages: Vec<PageRow>,
}

pub(crate) fn live(v: Live<'_>) -> El {
    let Live {
        p,
        editor,
        field,
        active,
        file,
        status,
        dock,
        rail,
        zoom,
        rows,
        collapsed,
        folded,
        renaming,
        pages,
    } = v;
    col()
        .key("live")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        // `window_tab_bar`, not `tab_bar`: this is a real window with real
        // traffic lights at (7, 6), and drawing ours too put two sets on
        // screen. The gallery screens above keep theirs, because an artboard
        // depicts a whole window and has no title bar to borrow.
        .child(ui::chrome::window_tab_bar(
            p,
            vec![
                // The way back, and a real one: the dashboard is a destination
                // reached from the editor, not a gate in front of it (D-086).
                tab("t0", "Dashboard", TabKind::Dashboard, false, p)
                    .on_press(|st: &mut crate::State| st.place = crate::Place::Dashboard),
                ui::chrome::tab_with(
                    "t1",
                    file,
                    TabKind::File,
                    true,
                    Some(
                        ui::chrome::tab_close("t1-x", p)
                            .on_press(|st: &mut crate::State| st.close_file()),
                    ),
                    p,
                ),
                // D-16 ends its bar with this, and it does the one thing the
                // glyph promises: makes a file and opens it. A `+` that opened
                // nothing would be the dead control this shell exists to stop
                // shipping.
                ui::chrome::tab_add("t-add", p).on_press(|st: &mut crate::State| st.new_file()),
            ],
        ))
        .child(
            row()
                .key("body")
                .w_full()
                .grow(1.0)
                .children(if rail {
                    vec![left_rail_renaming(
                        p, &rows, collapsed, folded, file, renaming, &pages,
                    )]
                } else {
                    vec![]
                })
                .child(live_canvas(p, dock, tree::rows(editor).is_empty()))
                .child(super::inspector_panel::live_inspector_renaming(
                    p, editor, field, active, zoom, renaming,
                )),
        )
        .child(ui::chrome::status_bar(p, status))
}
