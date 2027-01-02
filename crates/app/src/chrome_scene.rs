//! The precision chrome the canvas draws over the artwork: rulers, guides,
//! layout grids, the pixel grid, and frame labels.
//!
//! All of it rides the same scene the selection ring does (D-005): instances
//! in the one Rune element owning a custom GPU draw, never Rune elements.
//! Everything here is screen-anchored or screen-sized, so the geometry is
//! built against the view: a slot-pinned rect is `pan + slot/zoom`, and a
//! fixed-size label divides by the zoom. That is also why the scene
//! generation hashes the view while the editor is live: a pan moves the
//! rulers' content, so a pan rebuilds the scene there. The demo canvas keeps
//! its uniform-only pan, which is where the budget is measured.

use canvas::{Node, Scene};
use client::Editor;
use crdt::NodeId;
use doc::chrome::{self, Axis, GridKind};

use crate::document_scene::INSET;
use crate::guides::{LAYOUT_GRID_KEY, RULER};

/// The zoom at or past which the pixel grid appears. Stated as ours: the
/// parity spec does not record Figma's threshold, and 800% is where a page
/// pixel is eight on screen, which is the first zoom at which the lattice
/// reads as a grid rather than as noise.
pub(crate) const PIXEL_GRID_ZOOM: f32 = 8.0;

/// A guide's ink. Figma's convention: red-orange, so a guide can never be
/// mistaken for the magenta snap line or the blue selection ring beside it.
pub(crate) const GUIDE_INK: [f32; 4] = [0.96, 0.29, 0.26, 1.0];
/// The same guide while a drag holds it over the ruler, about to delete.
const GUIDE_DIM: [f32; 4] = [0.96, 0.29, 0.26, 0.4];

/// The pixel grid's ink: grey at low alpha, legible over light and dark
/// artwork alike, because artwork does not follow the app theme.
pub(crate) const PIXEL_GRID_INK: [f32; 4] = [0.5, 0.5, 0.5, 0.22];

/// Alt-measure redline ink (`#F54180`, reject-bright).
pub(crate) const MEASURE_INK: [f32; 4] = [245.0 / 255.0, 65.0 / 255.0, 128.0 / 255.0, 1.0];
const MEASURE_TEXT: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// Frame labels' type sizes, in screen points.
const LABEL_SIZE: f32 = 11.0;
const CHIP_SIZE: f32 = 9.0;
/// The label row's height and its gap above the frame, screen points.
const LABEL_H: f32 = 16.0;
const LABEL_GAP: f32 = 4.0;
/// The chip's horizontal padding, and the gap between name and chip.
const CHIP_PAD: f32 = 6.0;
const NAME_GAP: f32 = 6.0;

/// Everything the chrome draws with, converted once from the editor palette.
pub(crate) struct Ink {
    pub panel: [f32; 4],
    pub line: [f32; 4],
    pub text: [f32; 4],
    pub faint: [f32; 4],
}

impl Ink {
    pub(crate) fn of(p: &ui::tokens::Palette) -> Self {
        let c = |c: ui::tokens::Color| {
            [
                f32::from(c.r) / 255.0,
                f32::from(c.g) / 255.0,
                f32::from(c.b) / 255.0,
                f32::from(c.a) / 255.0,
            ]
        };
        Self {
            panel: c(p.panel),
            line: c(p.line_strong),
            text: c(p.text_dim),
            faint: c(p.text_faint),
        }
    }
}

/// A plain translucent quad, which is most of what chrome is.
fn quad(rect: [f32; 4], fill: [f32; 4], clip: Option<[f32; 4]>) -> Node {
    Node {
        rect,
        fill,
        clip,
        ..Node::default()
    }
}

/// Draw the whole of the live editor's chrome over `scene`.
///
/// Order is paint order: layout grids sit over the artwork, labels over
/// those, guides over everything in the world, the pixel grid over the
/// guides, and the rulers last, because they are the frame everything else
/// is measured against.
pub(crate) fn draw(scene: &mut Scene, s: &crate::State, page: NodeId, p: &ui::tokens::Palette) {
    let ink = Ink::of(p);
    let view = s.view;
    let zoom = view.zoom.max(0.01);
    let (sw, sh) = s.canvas_slot;
    let editor = &s.doc.editor;
    let active = s.active();
    let rects = crate::document_scene::rects(editor, page, active);

    if s.grids_shown {
        layout_grids(scene, editor, &rects, zoom);
    }
    if let Some(pending) = &s.convert {
        ghosts(scene, &pending.ghosts, zoom);
    }
    if s.inspector_proto {
        proto_noodles(scene, editor, &rects, zoom);
    }
    crate::vector_overlay::draw(scene, s, &rects, zoom);
    frame_labels(
        scene,
        editor,
        page,
        &rects,
        &mut s.atlas.borrow_mut(),
        zoom,
        &ink,
    );
    guides(scene, s, zoom, (sw, sh));
    alt_measure(scene, s, &rects, &mut s.atlas.borrow_mut(), zoom);
    if s.pixel_grid && zoom >= PIXEL_GRID_ZOOM {
        pixel_grid(scene, view, zoom, (sw, sh));
    }
    rulers(scene, s, &mut s.atlas.borrow_mut(), zoom, (sw, sh), &ink);
}

/// Live Option-hover distance redlines between the selected node and the
/// hovered sibling/target node.
fn alt_measure(
    scene: &mut Scene,
    s: &crate::State,
    rects: &[client::layout::Rect],
    atlas: &mut typeset::atlas::Atlas,
    zoom: f32,
) {
    if !s.alt_held {
        return;
    }
    let Some(selected) = s.doc.editor.selection().key() else {
        return;
    };
    let Some(hovered) = s.hovered_node else {
        return;
    };
    if selected == hovered {
        return;
    }
    let rect_of = |id: NodeId| {
        rects
            .iter()
            .find(|r| r.node == id)
            .map(|r| [r.x + INSET, r.y + INSET, r.w, r.h])
    };
    let (Some(sel_rect), Some(hov_rect)) = (rect_of(selected), rect_of(hovered)) else {
        return;
    };
    let hair = 1.0 / zoom;
    let cap = 5.0 / zoom;
    // Highlight the hovered target box with a crisp 1px redline outline.
    scene.push(Node {
        rect: hov_rect,
        border_widths: [hair; 4],
        border: MEASURE_INK,
        ..Node::default()
    });
    let measured = crate::measure::compute(sel_rect, hov_rect);
    let show_zero = matches!(
        measured.relation,
        crate::measure::Relation::Touching | crate::measure::Relation::Nested
    );
    for seg in &measured.segments {
        if seg.distance <= 0.01 && !show_zero {
            continue;
        }
        match seg.axis {
            crate::measure::Axis::Horizontal => {
                let w = (seg.end[0] - seg.start[0]).abs().max(hair);
                scene.push(quad(
                    [seg.start[0], seg.start[1] - hair * 0.5, w, hair],
                    MEASURE_INK,
                    None,
                ));
                for x in [seg.start[0], seg.end[0]] {
                    scene.push(quad(
                        [x - hair * 0.5, seg.start[1] - cap * 0.5, hair, cap],
                        MEASURE_INK,
                        None,
                    ));
                }
            }
            crate::measure::Axis::Vertical => {
                let h = (seg.end[1] - seg.start[1]).abs().max(hair);
                scene.push(quad(
                    [seg.start[0] - hair * 0.5, seg.start[1], hair, h],
                    MEASURE_INK,
                    None,
                ));
                for y in [seg.start[1], seg.end[1]] {
                    scene.push(quad(
                        [seg.start[0] - cap * 0.5, y - hair * 0.5, cap, hair],
                        MEASURE_INK,
                        None,
                    ));
                }
            }
        }
        let mid_x = (seg.start[0] + seg.end[0]) * 0.5;
        let mid_y = (seg.start[1] + seg.end[1]) * 0.5;
        let label_size = 10.0;
        let tw = typeset::measure(&seg.label, typeset::Face::Medium, label_size)
            .map_or(seg.label.len() as f32 * 6.0, |e| e.width);
        let pw = (tw + 10.0).max(20.0) / zoom;
        let ph = 16.0 / zoom;
        scene.push(Node {
            rect: [mid_x - pw * 0.5, mid_y - ph * 0.5, pw, ph],
            radii: [4.0 / zoom; 4],
            fill: MEASURE_INK,
            ..Node::default()
        });
        chrome_text(
            scene,
            atlas,
            &seg.label,
            typeset::Face::Medium,
            label_size,
            [mid_x - (tw * 0.5) / zoom, mid_y - ph * 0.5 + 2.5 / zoom],
            zoom,
            MEASURE_TEXT,
        );
    }
}

/// Prototype connection noodles drawn while the Prototype inspector tab is open.
fn proto_noodles(scene: &mut Scene, editor: &Editor, rects: &[client::layout::Rect], zoom: f32) {
    let rect_of = |id: NodeId| {
        rects
            .iter()
            .find(|r| r.node == id)
            .map(|r| [r.x + INSET, r.y + INSET, r.w, r.h])
    };
    let graph = client::proto::Graph::from_document(editor.document());
    let selected = editor.selection().key();
    let edges: Vec<crate::proto_noodles::Edge> = graph
        .edges()
        .iter()
        .filter_map(|edge| {
            let source_rect = rect_of(edge.source)?;
            crate::proto_noodles::edge_from_interaction(
                edge.source,
                source_rect,
                &edge.interaction,
                rect_of,
                selected == Some(edge.source),
            )
        })
        .collect();
    if edges.is_empty() {
        return;
    }
    for noodle in crate::proto_noodles::compute(&edges) {
        let thickness = (if noodle.selected { 2.0 } else { 1.5 }) / zoom;
        let pts = crate::proto_noodles::sample(&noodle, 20);
        for (idx, pair) in pts.windows(2).enumerate() {
            if noodle.dashed && idx % 2 == 1 {
                continue;
            }
            push_segment(scene, pair[0], pair[1], thickness, noodle.stroke);
        }
        let dot = 6.0 / zoom;
        scene.push(Node {
            rect: [
                noodle.start[0] - dot * 0.5,
                noodle.start[1] - dot * 0.5,
                dot,
                dot,
            ],
            radii: [dot * 0.5; 4],
            fill: noodle.stroke,
            ..Node::default()
        });
        push_segment(
            scene,
            noodle.arrowhead.left,
            noodle.arrowhead.tip,
            thickness,
            noodle.stroke,
        );
        push_segment(
            scene,
            noodle.arrowhead.right,
            noodle.arrowhead.tip,
            thickness,
            noodle.stroke,
        );
    }
}

/// Draw one rotated hairline quad from `a` to `b`.
fn push_segment(scene: &mut Scene, a: [f32; 2], b: [f32; 2], thickness: f32, fill: [f32; 4]) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 0.01 {
        return;
    }
    let mid_x = (a[0] + b[0]) * 0.5;
    let mid_y = (a[1] + b[1]) * 0.5;
    scene.push(Node {
        rect: [
            mid_x - len * 0.5,
            mid_y - thickness * 0.5,
            len + thickness * 0.35,
            thickness,
        ],
        angle: dy.atan2(dx),
        fill,
        ..Node::default()
    });
}

/// The Add auto layout preview (0047): each planned box as a ghost outline,
/// drawn where flex will put it rather than where the box sits. Selection
/// blue, 1px on screen, so it reads as editor chrome beside the ring and is
/// unmistakable the moment a plan would move something.
fn ghosts(scene: &mut Scene, boxes: &[[f32; 4]], zoom: f32) {
    let ink = [0.145, 0.388, 0.922, 0.9];
    for b in boxes {
        scene.push(Node {
            rect: [b[0] + INSET, b[1] + INSET, b[2], b[3]],
            border_widths: [1.0 / zoom; 4],
            border: ink,
            ..Node::default()
        });
    }
}

/// A rect pinned to the slot: `(x, y, w, h)` in slot points, as canvas space.
fn pinned(view: canvas::View, zoom: f32, x: f32, y: f32, w: f32, h: f32) -> [f32; 4] {
    [
        view.pan[0] + x / zoom,
        view.pan[1] + y / zoom,
        w / zoom,
        h / zoom,
    ]
}

/// One run of chrome text, at a fixed screen size.
///
/// The glyphs are rasterised at `size` and the quads divided by the zoom, so
/// the label stays `size` points on screen at every magnification without
/// filling the atlas with one entry per zoom level.
fn chrome_text(
    scene: &mut Scene,
    atlas: &mut typeset::atlas::Atlas,
    text: &str,
    face: typeset::Face,
    size: f32,
    origin: [f32; 2],
    zoom: f32,
    fill: [f32; 4],
) {
    let options = typeset::line::Options::new(face, size);
    let flow = typeset::line::flow(
        text,
        &options,
        None,
        10_000.0,
        size * 2.0,
        typeset::line::Align::Left,
        typeset::line::VAlign::Top,
        typeset::line::Decorations {
            underline: false,
            overline: false,
            strike: false,
        },
    );
    for glyph in &flow.glyphs {
        let Some(placed) = atlas.glyph(face, size, glyph.gid) else {
            continue;
        };
        scene.push(Node {
            rect: [
                origin[0] + (glyph.x + placed.left) / zoom,
                origin[1] + (glyph.baseline - placed.top) / zoom,
                placed.size[0] / zoom,
                placed.size[1] / zoom,
            ],
            fill,
            glyph: Some(placed.uv),
            ..Node::default()
        });
    }
}

/// The ruler tick steps, in page units. The chosen step is the smallest
/// whose ticks sit at least 60 screen points apart.
const STEPS: [f32; 13] = [
    1.0, 2.0, 5.0, 10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1000.0, 2500.0, 5000.0, 10000.0,
];

fn step_for(zoom: f32) -> f32 {
    STEPS
        .into_iter()
        .find(|step| step * zoom >= 60.0)
        .unwrap_or(10000.0)
}

/// The rulers along the slot's top and left edges, with ticks and numbers.
fn rulers(
    scene: &mut Scene,
    s: &crate::State,
    atlas: &mut typeset::atlas::Atlas,
    zoom: f32,
    slot: (f32, f32),
    ink: &Ink,
) {
    let view = s.view;
    let (sw, sh) = slot;
    let hair = 1.0 / zoom;
    // The strips, then their inner-edge hairlines.
    scene.push(quad(
        pinned(view, zoom, 0.0, 0.0, sw, RULER),
        ink.panel,
        None,
    ));
    scene.push(quad(
        pinned(view, zoom, 0.0, 0.0, RULER, sh),
        ink.panel,
        None,
    ));
    scene.push(quad(
        pinned(view, zoom, 0.0, RULER - 1.0, sw, 1.0),
        ink.line,
        None,
    ));
    scene.push(quad(
        pinned(view, zoom, RULER - 1.0, 0.0, 1.0, sh),
        ink.line,
        None,
    ));

    let step = step_for(zoom);
    // Top ruler: ticks at page x multiples of the step, across what is
    // visible. The page coordinate at the slot's left edge is the pan minus
    // the page inset.
    let first = ((view.pan[0] - INSET) / step).floor() * step;
    let mut t = first;
    let mut count = 0;
    while t <= view.pan[0] - INSET + sw / zoom && count < 512 {
        let slot_x = (t + INSET - view.pan[0]) * zoom;
        if slot_x >= RULER {
            scene.push(Node {
                rect: [
                    view.pan[0] + slot_x / zoom,
                    view.pan[1] + (RULER - 6.0) / zoom,
                    hair,
                    6.0 / zoom,
                ],
                fill: ink.line,
                ..Node::default()
            });
            chrome_text(
                scene,
                atlas,
                &format!("{}", t as i64),
                typeset::Face::Regular,
                CHIP_SIZE,
                [
                    view.pan[0] + (slot_x + 4.0) / zoom,
                    view.pan[1] + 2.0 / zoom,
                ],
                zoom,
                ink.faint,
            );
        }
        t += step;
        count += 1;
    }
    // Left ruler, transposed. The numbers stay horizontal: a rotated glyph
    // run would need per-quad rotation about the strip, and a readable
    // number beats a faithful one here.
    let first = ((view.pan[1] - INSET) / step).floor() * step;
    let mut t = first;
    let mut count = 0;
    while t <= view.pan[1] - INSET + sh / zoom && count < 512 {
        let slot_y = (t + INSET - view.pan[1]) * zoom;
        if slot_y >= RULER {
            scene.push(Node {
                rect: [
                    view.pan[0] + (RULER - 6.0) / zoom,
                    view.pan[1] + slot_y / zoom,
                    6.0 / zoom,
                    hair,
                ],
                fill: ink.line,
                ..Node::default()
            });
            chrome_text(
                scene,
                atlas,
                &format!("{}", t as i64),
                typeset::Face::Regular,
                CHIP_SIZE,
                [
                    view.pan[0] + 2.0 / zoom,
                    view.pan[1] + (slot_y + 3.0) / zoom,
                ],
                zoom,
                ink.faint,
            );
        }
        t += step;
        count += 1;
    }
}

/// The page's guides, and the one a drag is holding.
fn guides(scene: &mut Scene, s: &crate::State, zoom: f32, slot: (f32, f32)) {
    let view = s.view;
    let (sw, sh) = slot;
    let hair = 1.0 / zoom;
    // The guide a gesture holds, and which stored guide it stands in for.
    let held = match s.drag {
        Some(crate::edit::Drag::Guide {
            axis,
            index,
            at,
            delete,
        }) => Some((axis, index, at, delete)),
        _ => None,
    };
    let line = |axis: Axis, at: f32, fill: [f32; 4]| {
        let rect = match axis {
            Axis::Vertical => [at + INSET - hair / 2.0, view.pan[1], hair, sh / zoom],
            Axis::Horizontal => [view.pan[0], at + INSET - hair / 2.0, sw / zoom, hair],
        };
        quad(rect, fill, None)
    };
    for (i, guide) in s.page_guides().iter().enumerate() {
        // The stored guide a drag picked up draws at the drag, not at rest.
        if matches!(held, Some((_, Some(index), _, _)) if index == i) {
            continue;
        }
        scene.push(line(guide.axis, guide.at as f32, GUIDE_INK));
    }
    if let Some((axis, _, at, delete)) = held {
        scene.push(line(axis, at, if delete { GUIDE_DIM } else { GUIDE_INK }));
    }
}

/// The 1px lattice at high zoom: a hairline at every page pixel.
fn pixel_grid(scene: &mut Scene, view: canvas::View, zoom: f32, slot: (f32, f32)) {
    let (sw, sh) = slot;
    let hair = 1.0 / zoom;
    let (x1, y1) = (view.pan[0] + sw / zoom, view.pan[1] + sh / zoom);
    let mut x = view.pan[0].ceil();
    while x <= x1 {
        scene.push(quad(
            [x - hair / 2.0, view.pan[1], hair, sh / zoom],
            PIXEL_GRID_INK,
            None,
        ));
        x += 1.0;
    }
    let mut y = view.pan[1].ceil();
    while y <= y1 {
        scene.push(quad(
            [view.pan[0], y - hair / 2.0, sw / zoom, hair],
            PIXEL_GRID_INK,
            None,
        ));
        y += 1.0;
    }
}

/// Every frame's layout grids, from `prop:layout-grid`.
///
/// Drawn on the solved, unrotated boxes: a turned frame keeps its grid
/// axis-aligned, documented rather than approximated.
fn layout_grids(scene: &mut Scene, editor: &Editor, rects: &[client::layout::Rect], zoom: f32) {
    let hair = 1.0 / zoom;
    for rect in rects {
        let Some(value) = editor.document().get(rect.node, LAYOUT_GRID_KEY) else {
            continue;
        };
        let frame = [
            rect.x + INSET,
            rect.y + INSET,
            rect.x + INSET + rect.w,
            rect.y + INSET + rect.h,
        ];
        for grid in chrome::parse_layout_grids(&doc::jsx::unquote(value)) {
            let fill = [
                f32::from(grid.colour[0]) / 255.0,
                f32::from(grid.colour[1]) / 255.0,
                f32::from(grid.colour[2]) / 255.0,
                f32::from(grid.colour[3]) / 255.0,
            ];
            let margin = f32::from(grid.margin);
            let gutter = f32::from(grid.gutter);
            match grid.kind {
                GridKind::Columns(n) => {
                    let n = u32::from(n);
                    let content = rect.w - 2.0 * margin;
                    let width = (content - (n - 1) as f32 * gutter) / n as f32;
                    if width <= 0.5 {
                        continue;
                    }
                    for i in 0..n {
                        let x = frame[0] + margin + i as f32 * (width + gutter);
                        scene.push(quad([x, frame[1], width, rect.h], fill, Some(frame)));
                    }
                }
                GridKind::Rows(n) => {
                    let n = u32::from(n);
                    let content = rect.h - 2.0 * margin;
                    let height = (content - (n - 1) as f32 * gutter) / n as f32;
                    if height <= 0.5 {
                        continue;
                    }
                    for i in 0..n {
                        let y = frame[1] + margin + i as f32 * (height + gutter);
                        scene.push(quad([frame[0], y, rect.w, height], fill, Some(frame)));
                    }
                }
                GridKind::Uniform(size) => {
                    let size = f32::from(size);
                    let mut x = frame[0];
                    let mut count = 0;
                    while x <= frame[2] && count < 1024 {
                        scene.push(quad(
                            [x - hair / 2.0, frame[1], hair, rect.h],
                            fill,
                            Some(frame),
                        ));
                        x += size;
                        count += 1;
                    }
                    let mut y = frame[1];
                    let mut count = 0;
                    while y <= frame[3] && count < 1024 {
                        scene.push(quad(
                            [frame[0], y - hair / 2.0, rect.w, hair],
                            fill,
                            Some(frame),
                        ));
                        y += size;
                        count += 1;
                    }
                }
            }
        }
    }
}

/// One frame label's geometry: the row's box in canvas space, and where the
/// chip starts inside it, all screen-sized.
pub(crate) struct Label {
    pub node: NodeId,
    /// `[x, y, w, h]`, canvas space.
    pub rect: [f32; 4],
    pub name: String,
    pub chip: String,
    /// The chip's x offset within the row, canvas units.
    pub chip_x: f32,
    /// The chip's width, canvas units.
    pub chip_w: f32,
}

/// The breakpoint a width reads as, for the chip.
fn breakpoint_word(width: f32) -> &'static str {
    match crate::document_scene::breakpoint_of(width) {
        0 => "Mobile",
        1 => "Tablet",
        _ => "Desktop",
    }
}

/// Name and chip boxes above every top-level frame.
///
/// **One list, read by the drawing and the hit test**, exactly like the
/// selection handles: two lists is how a label ends up drawn somewhere you
/// cannot click.
pub(crate) fn label_boxes(
    editor: &Editor,
    page: NodeId,
    rects: &[client::layout::Rect],
    zoom: f32,
) -> Vec<Label> {
    editor
        .children(page)
        .into_iter()
        .filter_map(|frame| {
            let rect = rects.iter().find(|r| r.node == frame)?;
            let name = editor
                .document()
                .get(frame, client::tree::NAME)
                .unwrap_or("Frame")
                .to_owned();
            let chip = format!(
                "{} \u{00B7} {}",
                breakpoint_word(rect.w),
                rect.w.round() as i64
            );
            let name_w =
                typeset::measure(&name, typeset::Face::Medium, LABEL_SIZE).map_or(0.0, |e| e.width);
            let chip_text_w =
                typeset::measure(&chip, typeset::Face::Regular, CHIP_SIZE).map_or(0.0, |e| e.width);
            let chip_w = chip_text_w + 2.0 * CHIP_PAD;
            let chip_x = name_w + NAME_GAP;
            let total = chip_x + chip_w;
            Some(Label {
                node: frame,
                rect: [
                    rect.x + INSET,
                    rect.y + INSET - (LABEL_H + LABEL_GAP) / zoom,
                    total / zoom,
                    LABEL_H / zoom,
                ],
                name,
                chip,
                chip_x: chip_x / zoom,
                chip_w: chip_w / zoom,
            })
        })
        .collect()
}

/// The frame under a canvas point's label, if any.
pub(crate) fn label_at(
    editor: &Editor,
    page: NodeId,
    rects: &[client::layout::Rect],
    zoom: f32,
    x: f32,
    y: f32,
) -> Option<NodeId> {
    label_boxes(editor, page, rects, zoom)
        .into_iter()
        .find(|label| {
            x >= label.rect[0]
                && x <= label.rect[0] + label.rect[2]
                && y >= label.rect[1]
                && y <= label.rect[1] + label.rect[3]
        })
        .map(|label| label.node)
}

/// Draw the labels: name in the chrome's dim ink, the chip as a bordered
/// pill with the breakpoint readout.
fn frame_labels(
    scene: &mut Scene,
    editor: &Editor,
    page: NodeId,
    rects: &[client::layout::Rect],
    atlas: &mut typeset::atlas::Atlas,
    zoom: f32,
    ink: &Ink,
) {
    for label in label_boxes(editor, page, rects, zoom) {
        let [x, y, _, h] = label.rect;
        chrome_text(
            scene,
            atlas,
            &label.name,
            typeset::Face::Medium,
            LABEL_SIZE,
            [x, y + 1.0 / zoom],
            zoom,
            ink.text,
        );
        scene.push(Node {
            rect: [x + label.chip_x, y, label.chip_w, h],
            radii: [h / 2.0; 4],
            fill: ink.panel,
            border_widths: [1.0 / zoom; 4],
            border: ink.line,
            ..Node::default()
        });
        chrome_text(
            scene,
            atlas,
            &label.chip,
            typeset::Face::Regular,
            CHIP_SIZE,
            [x + label.chip_x + CHIP_PAD / zoom, y + 3.0 / zoom],
            zoom,
            ink.faint,
        );
    }
}
