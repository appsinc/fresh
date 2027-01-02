//! The editor screens. All three are the same shell with one difference each,
//! which is exactly how `0013-v1-screens.md` describes them.

use client::Editor;
use client::tree::{self, Kind};
use rune::{El, col, row, text};
use ui::c;
use ui::chrome::{TabKind, artwork_frame, field_row, inspector, section_header, tab, tab_bar};
use ui::control::{Emphasis, LayerKind, body_style, button, ui_style};
use ui::tokens::{Palette, radius, space};

use super::inspector_panel::NO_FOCUS;

/// `client`'s kind, as the one `ui` draws.
///
/// Two enums because `client` depends on `ui` and the arrow cannot point back.
/// One `match` is a cheap price for an acyclic graph.
pub(super) const fn layer_kind(kind: Kind) -> LayerKind {
    match kind {
        Kind::Frame => LayerKind::Frame,
        Kind::Text => LayerKind::Text,
        Kind::Instance => LayerKind::Instance,
    }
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
                .child(crate::tools::dock(
                    crate::tools::Tool::Select,
                    crate::tools::ShapeKind::default(),
                    p,
                )),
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
                .child(super::rail::left_rail(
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
                .child(super::rail::left_rail(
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
            super::rail::left_rail(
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

pub(super) fn live_canvas(p: Palette, dock: Option<El>, states: Option<El>, empty: bool) -> El {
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
            .children(dock.map(|d| {
                row()
                    .key("dock")
                    .w_full()
                    .center_y()
                    .pb(DOCK_FOOT)
                    .child(row().key("dl").grow(1.0))
                    .child(d)
                    .child(row().key("dr").grow(1.0))
            }));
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
                // Where the canvas sits in the window, so a peer's
                // document-space cursor can be put back into points (D-47).
                .on_layout(|st: &mut crate::State, rect| st.doc.measured(rect))
                .on_pointer_move_local(|st: &mut crate::State, e: rune::PointerEvent, tx| {
                    st.pointer = Some((e.x, e.y));
                    // The event carries the element's own size, which is the
                    // only exact source for it: the view function never sees a
                    // layout result.
                    st.canvas_slot = (e.w, e.h);
                    // Everyone else learns where this pointer is. The
                    // announcer throttles; the per-move cost is arithmetic.
                    st.announce_pointer(e.x, e.y);
                    tx.live_only();
                })
                .on_press(|st: &mut crate::State, tx: &mut rune::Tx| st.press_canvas(tx))
                // D-18: the second click of a double on a text node opens
                // the in-place editor; anywhere else it stays two clicks.
                .on_double_press(|st: &mut crate::State| st.edit_text_under_pointer())
                // **Right-click: D-57 over nothing, D-58 over a node.**
                .on_secondary_press_local(
                    |st: &mut crate::State, e: rune::PointerEvent, tx: &mut rune::Tx| {
                        crate::context_menu::canvas_secondary(st, &e, tx);
                    },
                )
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
                        // Shift snaps a rotation to 15-degree steps, read live
                        // off the transaction so holding or releasing it
                        // mid-turn takes effect on this very event.
                        st.set_rotation_snap(tx.mods().shift);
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
        // D-36's pill sits at the canvas top, as the artboard hangs it, and
        // only while the page gives it something to preview. Pinned, so it
        // overlays artwork rather than pushing the slot shorter.
        .children(states.map(|pill| {
            row()
                .key("states")
                .w_full()
                .center_y()
                .child(row().key("sl").grow(1.0))
                .child(pill)
                .child(row().key("sr").grow(1.0))
                .pin(Some(0.0), Some(14.0), Some(0.0), None)
        }))
        .children(dock.map(|d| {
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
                .child(d)
                .child(row().key("dr").grow(1.0))
        }))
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
    pub dock: Option<El>,
    pub rail: bool,
    pub zoom: f32,
    pub rows: Vec<client::tree::Row>,
    pub collapsed: &'a std::collections::HashSet<crdt::NodeId>,
    pub folded: &'a std::collections::HashSet<crate::Section>,
    /// The layer being renamed in place, and the field holding the new name.
    pub renaming: Option<(crdt::NodeId, &'a rune::TextEdit)>,
    /// The document's pages, and which one is being shown.
    pub pages: Vec<super::rail::PageRow>,
    /// Which of the rail's panels is showing.
    pub rail_tab: crate::RailTab,
    /// The document's components, for the library cards.
    pub components: Vec<super::rail::Component>,
    /// What the library's search field holds.
    pub search: &'a rune::TextEdit,
    /// The document's theme, which the thumbnails resolve colours against.
    pub document_theme: doc::theme::Theme,
    /// The Theme panel's rows, prebuilt (D-27). Empty on the other tabs.
    pub theme_body: Vec<El>,
    /// The search results' rows, prebuilt (D-28). Empty unless searching.
    pub search_body: Vec<El>,
    /// The in-file search field, when it is open.
    pub find: Option<rune::TextEdit>,
    /// D-30's Typography section, prebuilt. Empty unless a text node is
    /// selected.
    pub typography: Vec<El>,
    /// D-37's Code tab body, prebuilt for the reason Typography is. Empty
    /// while the Inspect tab is showing.
    pub jsx: Vec<El>,
    /// Whether the inspector's Code tab is the one lit.
    pub inspector_code: bool,
    /// D-38: the Prototype tab body, prebuilt when `inspector_proto` is true.
    pub proto_panel: Option<El>,
    /// A number mid-entry in the focused inspector field.
    pub field_entry: Option<String>,
    /// Whether D-29's padding diamond is held open by hand.
    pub padding_unlinked: bool,
    /// Whether D-29b's corner popover is held open by hand.
    pub corners_unlinked: bool,
    /// D-32: the chosen Selection colours row.
    pub colour_row: Option<usize>,
    /// D-29b: whether the stroke's per-side popover is held open.
    pub stroke_unlinked: bool,
    /// D-31: which shadow family's part editor is open.
    pub effect_open: Option<crate::effects::Effect>,
    /// D-31: whether the gradient editor is open.
    pub gradient_open: bool,
    /// 0045: whether the image fill's editor is open.
    pub image_open: bool,
    /// Which Layout grid row's part editor is open.
    pub grid_open: Option<usize>,
    /// 0045: the Alt text field, mounted when the selection is an image.
    pub alt: Option<&'a rune::TextEdit>,
    /// D-50: the comments sidebar, which takes the inspector's slot while
    /// it is up. Prebuilt by the caller for the reason Typography is.
    pub comments_panel: Option<El>,
    /// D-47's avatar stack, prebuilt: who else is in the file, or `None`
    /// while alone.
    pub presence: Option<El>,
    /// D-36's state switcher, prebuilt by the caller. `None` while the page
    /// has no interaction variant to preview: a switcher over a document
    /// with no states is five chips that all draw the same picture.
    pub states: Option<El>,
    /// The export scale the inspector shows (D-34).
    pub export_scale: u8,
    /// Top-bar segmented mode switcher (`Design | Vector | Photo | Shaders | Motion | Code`).
    pub mode_bar: El,
    /// Active creative-mode inspector panel when outside Design mode.
    pub creative_panel: Option<El>,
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
        rail_tab,
        components,
        search,
        document_theme,
        theme_body,
        search_body,
        find,
        typography,
        export_scale,
        states,
        jsx,
        inspector_code,
        proto_panel,
        comments_panel,
        field_entry,
        padding_unlinked,
        corners_unlinked,
        colour_row,
        stroke_unlinked,
        effect_open,
        gradient_open,
        image_open,
        grid_open,
        alt,
        presence,
        mode_bar,
        creative_panel,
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
                rune::el().key("tab-mode-sp").grow(1.0),
                mode_bar,
            ],
        ))
        .child(
            row()
                .key("body")
                .w_full()
                .grow(1.0)
                .children(if rail {
                    vec![super::rail::left_rail_with(
                        &super::rail::Rail {
                            p,
                            rows: &rows,
                            collapsed,
                            folded,
                            file,
                            renaming,
                            pages: &pages,
                            tab: rail_tab,
                            components: &components,
                            search,
                            document_theme: &document_theme,
                            find: find.as_ref(),
                        },
                        theme_body,
                        search_body,
                    )]
                } else {
                    vec![]
                })
                .child(live_canvas(p, dock, states, tree::rows(editor).is_empty()))
                .child(match comments_panel.or(creative_panel) {
                    // D-50 and creative modes take the inspector's slot cleanly
                    // so the canvas keeps its width.
                    Some(panel) => panel,
                    None => super::inspector_panel::live_inspector_full(
                        p,
                        editor,
                        field,
                        active,
                        zoom,
                        renaming,
                        typography,
                        jsx,
                        inspector_code,
                        proto_panel,
                        export_scale,
                        presence,
                        field_entry.as_deref(),
                        padding_unlinked,
                        corners_unlinked,
                        colour_row,
                        stroke_unlinked,
                        effect_open,
                        gradient_open,
                        image_open,
                        alt,
                        grid_open,
                    ),
                }),
        )
        .child(ui::chrome::status_bar_with(p, status, {
            // **The chips are a control here (D-35).** Each one resizes the
            // frame being previewed to its device width, and the lit chip is
            // still the readout of the width that frame actually has — so a
            // click whose resize failed (no frame) lights nothing new.
            let chips = ["sm", "md", "lg"]
                .into_iter()
                .enumerate()
                .map(|(i, label)| {
                    ui::chrome::breakpoint_chip(label, i == status.breakpoint, p)
                        .on_press(move |st: &mut crate::State| st.choose_breakpoint(i))
                })
                .collect();
            ui::chrome::breakpoint_pill(chips, p)
        }))
}
