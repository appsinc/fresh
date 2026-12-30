//! What the canvas draws, and what a point on it hits.
//!
//! Split from `document.rs` at the 800-line cap, and the seam is a real one:
//! everything here is about *geometry* -- where a node lands, what is under
//! the pointer, where a selection's handles go -- and nothing here knows what
//! the document says. What stays behind is the document itself: its seed, its
//! theme, and the values the panels read.
//!
//! **[`hit`] and [`scene`] run the same solve and share [`INSET`]**, which is
//! the one invariant worth stating. A hit test that used a different inset
//! would select the node 48 points away from the one under the pointer, which
//! looks like a selection bug and is an arithmetic one.

use canvas::{Node, Scene};
use client::Editor;
use client::layout::Space;
use crdt::NodeId;
use doc::resolve::Active;

use crate::document::{PAGE, theme};

/// The inset between the canvas slot's corner and the page's.
///
/// Shared by [`scene`] and [`hit`] because they have to agree: a hit test that
/// used a different inset would select the node 48 points away from the one
/// under the pointer, which looks like a selection bug and is an arithmetic
/// one.
pub(crate) const INSET: f32 = 48.0;

/// Every node's solved rectangle, in document space.
///
/// **One solve, shared.** The hit test, the readout and the drop target all
/// need the same rectangles, and three copies of the call is three chances for
/// one of them to be laid out into a different box than the canvas was.
#[must_use]
pub(crate) fn rects(editor: &Editor, page: NodeId, active: Active) -> Vec<client::layout::Rect> {
    let theme = theme(editor);
    let library = client::component::library(editor);
    client::layout::solve_with(
        editor,
        page,
        Space::Fixed(PAGE.0, PAGE.1),
        active,
        &library,
        &theme,
    )
}

/// Which node is under a point, in canvas space.
///
/// **The last containing rect wins.** `solve_with` returns parents before
/// children, so the deepest node under the pointer is the last one that
/// contains it. Taking the first would select the page every time, since the
/// page contains everything.
#[must_use]
pub(crate) fn hit(editor: &Editor, page: NodeId, active: Active, x: f32, y: f32) -> Option<NodeId> {
    hit_excluding_inner(editor, page, active, x, y, None)
}

/// [`hit`], ignoring one node and everything inside it.
///
/// **For a drag, which must not drop a node onto itself.** Without the
/// exclusion the node being dragged is always the topmost thing under the
/// pointer, so every drag finds itself and nothing ever moves.
#[must_use]
pub(crate) fn hit_excluding(
    editor: &Editor,
    page: NodeId,
    active: Active,
    x: f32,
    y: f32,
    skip: NodeId,
) -> Option<NodeId> {
    hit_excluding_inner(editor, page, active, x, y, Some(skip))
}

fn hit_excluding_inner(
    editor: &Editor,
    page: NodeId,
    active: Active,
    x: f32,
    y: f32,
    skip: Option<NodeId>,
) -> Option<NodeId> {
    let boxes = rects(editor, page, active);
    let theme = theme(editor);
    let library = client::component::library(editor);
    // The same spins the scene draws with: a hit test that undid a different
    // rotation than the render applied would select the node that *was* under
    // the pointer before anything turned.
    let spins = crate::rotate::spins(editor, &boxes, &library, &theme, None);
    boxes
        .iter()
        .rfind(|rect| {
            if skip == Some(rect.node) {
                return false;
            }
            // A locked layer is not clickable: the rail is the way to select
            // it, which is what locking is *for* — the background stops
            // swallowing every click meant for what sits on it.
            if editor.document().get(rect.node, client::tree::LOCKED) == Some("true") {
                return false;
            }
            // Into the node's own unrotated frame, relative to the centre its
            // box is drawn about; containment is then a plain half-extent test
            // whether the node turned or not.
            let local = spins.get(&rect.node).map_or_else(
                || {
                    [
                        x - (rect.x + INSET + rect.w / 2.0),
                        y - (rect.y + INSET + rect.h / 2.0),
                    ]
                },
                |spin| crate::rotate::to_local(spin, x, y),
            );
            local[0].abs() <= rect.w / 2.0 && local[1].abs() <= rect.h / 2.0
        })
        .map(|rect| rect.node)
}

/// Where a dragged node should land: which parent, and where among its
/// children.
///
/// **Every frame is auto layout (D-033), so there is no free position inside
/// one and moving *is* reordering.** A drop that always appended was useless
/// for the thing dragging is most used for: putting a row above the row that
/// is already there.
///
/// Two readings of the same gesture, and the edge is what separates them. Near
/// a node's leading or trailing edge, along its parent's axis, the drop is
/// *beside* it. Anywhere else inside a frame, the drop is *into* it, at the
/// index the pointer names against its children's midpoints. Every `div` is a
/// frame in this document model, so without the edge band a drop onto a row
/// could only ever mean "inside that row", and a list could not be reordered
/// at all.
///
/// `None` when the pointer is over nothing, or over the dragged node itself.
#[must_use]
pub(crate) fn drop_target(
    editor: &Editor,
    page: NodeId,
    active: Active,
    x: f32,
    y: f32,
    skip: NodeId,
) -> Option<(NodeId, client::Place)> {
    let target = hit_excluding(editor, page, active, x, y, skip)?;
    let boxes = rects(editor, page, active);
    let theme = theme(editor);
    let at = |node: NodeId| boxes.iter().find(|rect| rect.node == node).copied();

    // Beside the target, when the pointer is in the band at either end of it.
    if let Some((parent, _)) = editor.document().placement(target)
        && let Some(rect) = at(target)
    {
        let column = is_column(editor, parent, active, &theme);
        let (pos, start, extent) = if column {
            (y, rect.y + INSET, rect.h)
        } else {
            (x, rect.x + INSET, rect.w)
        };
        let band = (extent * EDGE_BAND).clamp(EDGE_MIN, EDGE_MAX);
        if pos < start + band {
            return Some((parent, client::Place::Before(target)));
        }
        if pos > start + extent - band {
            return Some((parent, client::Place::After(target)));
        }
    }

    // Otherwise into the frame under the pointer, at the index it names; or
    // beside a leaf, which is the same question asked of the leaf's parent.
    let frame = client::tree::Kind::from_tag(
        editor
            .document()
            .get(target, client::tree::TAG)
            .unwrap_or_default(),
    ) == client::tree::Kind::Frame;
    let parent = if frame {
        target
    } else {
        editor.document().placement(target).map(|(p, _)| p)?
    };
    let column = is_column(editor, parent, active, &theme);
    let place = editor
        .children(parent)
        .into_iter()
        .filter(|child| *child != skip)
        .find(|child| {
            at(*child).is_some_and(|rect| {
                if column {
                    y < rect.y + INSET + rect.h / 2.0
                } else {
                    x < rect.x + INSET + rect.w / 2.0
                }
            })
        })
        .map_or(client::Place::Last, client::Place::Before);
    Some((parent, place))
}

/// How much of a node's extent, at each end, reads as "beside it".
///
/// **Generous on purpose.** Every `div` is a frame in this document model, so
/// the only thing separating "drop into this row" from "drop above this row"
/// is where in the row the pointer is. A mean band makes reordering a list
/// feel like a knack; a wide one makes dropping *into* a small node hard, and
/// dropping into a small node is the rarer of the two.
const EDGE_BAND: f32 = 0.3;

/// A floor, so a thin node is not all interior, and a cap, so a tall frame is
/// not mostly edge.
const EDGE_MIN: f32 = 4.0;
const EDGE_MAX: f32 = 24.0;

/// Whether a frame stacks its children down the screen rather than across it.
fn is_column(editor: &Editor, node: NodeId, active: Active, theme: &doc::Theme) -> bool {
    matches!(
        client::layout::layout_of(
            editor,
            node,
            client::layout::parent_axis(editor, node, theme),
            active,
            theme,
        )
        .axis,
        doc::layout::Axis::Column | doc::layout::Axis::ColumnReverse
    )
}

/// The selected node's solved size, for the status bar's readout.
///
/// **Solved, not declared.** A node whose width is `Fill` has no width of its
/// own, and a readout that printed the class string would say `Fill` where the
/// person can plainly see a number of pixels on the canvas. This runs the same
/// layout the canvas runs, so the two cannot disagree.
#[must_use]
pub(crate) fn selected_size(editor: &Editor, page: NodeId, active: Active) -> Option<(f32, f32)> {
    let node = editor.selection().key()?;
    rects(editor, page, active)
        .into_iter()
        .find(|rect| rect.node == node)
        .map(|rect| (rect.w, rect.h))
}

/// Which breakpoint a width falls into, from `--breakpoint-*`.
///
/// A **readout** rather than a control: `doc::resolve` does not apply
/// breakpoint variants yet (that is D-35), so what the chips report is the
/// breakpoint the selection is already sitting at, not one you can pick. A lit
/// chip you cannot change is honest; a chip that accepts a click and changes
/// nothing is not.
#[must_use]
pub(crate) fn breakpoint_of(width: f32) -> usize {
    if width >= 1440.0 {
        2
    } else if width >= 768.0 {
        1
    } else {
        0
    }
}

/// The seeded document as a canvas scene, in the mode in force.
///
/// The whole pipeline in one function: the document's class strings are
/// resolved against the mode, read as layout, solved by `rune-layout`, and the
/// rectangles that come back become GPU instances with colours the document's
/// own variables supply. Nothing between the token panel and the pixels is
/// faked, which is what makes a mode switch in a screenshot evidence rather
/// than a claim.
///
/// Canvas content is **not Rune elements** (D-005): these are instances in one
/// Rune element owning a custom draw.
#[must_use]
pub(crate) fn scene(
    editor: &Editor,
    page: NodeId,
    active: Active,
    chrome_line: [f32; 4],
    atlas: &mut typeset::atlas::Atlas,
    overlay: Overlay,
) -> Scene {
    let theme = theme(editor);
    let mut scene = Scene::new();

    let library = client::component::library(editor);
    let single = editor.selection().len() == 1;
    let solved = client::layout::solve_with(
        editor,
        page,
        Space::Fixed(PAGE.0, PAGE.1),
        active,
        &library,
        &theme,
    );
    // Rotation is a post-transform over the solve: each node gets the angle
    // its classes and its ancestors' compose to, and the centre its box is
    // drawn about once every ancestor has turned (`crate::rotate`).
    let spins = crate::rotate::spins(editor, &solved, &library, &theme, None);
    for rect in &solved {
        let spin = spins.get(&rect.node).copied().unwrap_or_else(|| {
            crate::rotate::Spin::flat([
                rect.x + INSET + rect.w / 2.0,
                rect.y + INSET + rect.h / 2.0,
            ])
        });
        let selected = editor.selection().contains(rect.node);
        // **The page gets an edge from the chrome, not from the artwork.**
        // `AGENTS.md` records this one: a dark page on a dark canvas is within
        // a shade of it, so an unbordered plate has no edge and the design
        // reads as bars floating on nothing. The fill is the document's and
        // does not flip with the app theme; the edge is the editor's and does,
        // exactly like the selection ring beside it.
        let edge = rect.node == page && !selected;
        // The node's own stroke (D-31). The selection ring and the page's
        // chrome edge outrank it, because both are the editor speaking; the
        // stroke is the document's.
        let stroke = client::paint::stroke_with(editor, rect.node, active, &library, &theme);
        scene.push(Node {
            // Centred where the composition put it; the shader turns the quad
            // about this very centre, so the two agree by construction.
            rect: [
                spin.centre[0] - rect.w / 2.0,
                spin.centre[1] - rect.h / 2.0,
                rect.w,
                rect.h,
            ],
            radius: 4.0,
            angle: spin.angle,
            fill: client::paint::fill_with(editor, rect.node, rect.active, &library, &theme),
            // The selected node gets a ring, which is the only thing on the
            // canvas that follows the *editor* rather than the artwork.
            border_width: if selected {
                2.0
            } else if edge {
                1.0
            } else {
                stroke.map_or(0.0, |(_, width)| width)
            },
            border: if selected {
                SELECTION_RING
            } else if edge {
                chrome_line
            } else {
                stroke.map_or(chrome_line, |(colour, _)| colour)
            },
            glyph: None,
        });
        // The node's text, laid out along its own unrotated box; the spin
        // carries each glyph to where the turned node actually paints.
        if let Some(run) = client::layout::text_of(editor, rect.node, rect.active, &library, &theme)
        {
            glyphs(
                &mut scene,
                atlas,
                &run,
                rect.x + INSET,
                rect.y + INSET,
                rect.w,
                client::paint::text_colour(editor, rect.node, rect.active, &library, &theme),
                &spin,
            );
        }
        // **Handles on one selection only.** Eight grips around each of five
        // nodes is forty squares and no way to tell which belongs to what; a
        // multi-selection shows its ring and nothing to grab, which is also
        // the truth, since resizing several at once is not built.
        if selected && single {
            handles(
                &mut scene,
                spin.centre[0] - rect.w / 2.0,
                spin.centre[1] - rect.h / 2.0,
                rect.w,
                rect.h,
            );
        }
    }
    if let Some((x, y, w, h)) = overlay.marquee {
        scene.push(Node {
            rect: [x, y, w, h],
            radius: 0.0,
            angle: 0.0,
            // A wash rather than a fill: the marquee has to be visible over
            // artwork without hiding what it is about to catch.
            fill: [
                SELECTION_RING[0],
                SELECTION_RING[1],
                SELECTION_RING[2],
                0.12,
            ],
            border_width: 1.0,
            border: SELECTION_RING,
            glyph: None,
        });
    }
    // **What the resize snapped to.** A size that jumped without saying why
    // reads as the drag being imprecise; the line is the whole difference
    // between a snap and a glitch.
    if let Some(x) = overlay.guides.0 {
        scene.push(guide([x + INSET - GUIDE / 2.0, INSET, GUIDE, PAGE.1]));
    }
    if let Some(y) = overlay.guides.1 {
        scene.push(guide([INSET, y + INSET - GUIDE / 2.0, PAGE.0, GUIDE]));
    }
    // **Where the drop will land.** A reorder a person cannot see coming is
    // one they have to try and undo; the line is what makes dragging a list
    // into an edit rather than a guess.
    if let Some((x, y, w, h)) = overlay.insertion {
        scene.push(Node {
            rect: [x, y, w, h],
            radius: h.min(w) / 2.0,
            angle: 0.0,
            fill: SELECTION_RING,
            border_width: 0.0,
            border: SELECTION_RING,
            glyph: None,
        });
    }
    scene
}

/// What a gesture in progress draws over the document.
///
/// **One argument rather than three**, because the list only grows: a scene
/// taking seven positionals is one where a caller swaps two of them and
/// nothing complains.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Overlay {
    /// The selection rectangle being swept, if one is.
    pub marquee: Option<(f32, f32, f32, f32)>,
    /// Where a drop would land, if something is being dragged.
    pub insertion: Option<(f32, f32, f32, f32)>,
    /// The edges a resize has snapped to.
    pub guides: (Option<f32>, Option<f32>),
}

/// The line that says where a drop will land, in canvas space.
///
/// Returned as a rectangle rather than drawn here so the hit test and the
/// scene keep agreeing about geometry: this runs the same [`drop_target`] the
/// drop itself runs, so the line cannot promise one place and the edit do
/// another.
#[must_use]
pub(crate) fn insertion_line(
    editor: &Editor,
    page: NodeId,
    active: Active,
    x: f32,
    y: f32,
    dragged: NodeId,
) -> Option<(f32, f32, f32, f32)> {
    let (parent, place) = drop_target(editor, page, active, x, y, dragged)?;
    let boxes = rects(editor, page, active);
    let at = |node: NodeId| boxes.iter().find(|rect| rect.node == node).copied();
    let theme = theme(editor);
    let column = is_column(editor, parent, active, &theme);
    let frame = at(parent)?;

    // The edge the line sits on: before a child is that child's leading edge,
    // after one is its trailing edge, and last is the parent's inside end.
    let edge = match place {
        client::Place::Before(node) => {
            let rect = at(node)?;
            if column {
                rect.y + INSET
            } else {
                rect.x + INSET
            }
        }
        client::Place::After(node) => {
            let rect = at(node)?;
            if column {
                rect.y + INSET + rect.h
            } else {
                rect.x + INSET + rect.w
            }
        }
        client::Place::First => {
            if column {
                frame.y + INSET
            } else {
                frame.x + INSET
            }
        }
        client::Place::Last => {
            let last = editor
                .children(parent)
                .into_iter()
                .rfind(|child| *child != dragged)
                .and_then(at);
            match last {
                Some(rect) if column => rect.y + INSET + rect.h,
                Some(rect) => rect.x + INSET + rect.w,
                None if column => frame.y + INSET,
                None => frame.x + INSET,
            }
        }
    };
    Some(if column {
        (frame.x + INSET, edge - LINE / 2.0, frame.w, LINE)
    } else {
        (edge - LINE / 2.0, frame.y + INSET, LINE, frame.h)
    })
}

/// How thick the insertion line is drawn.
const LINE: f32 = 2.0;

/// And a snap guide, which is a hairline rather than a bar: it says where an
/// edge landed, it is not something you can grab.
const GUIDE: f32 = 1.0;

/// One snap guide.
fn guide(rect: [f32; 4]) -> Node {
    Node {
        rect,
        radius: 0.0,
        angle: 0.0,
        fill: SNAP_GUIDE,
        border_width: 0.0,
        border: SNAP_GUIDE,
        glyph: None,
    }
}

/// Lay one run of text out as glyph quads, left to right along the baseline.
///
/// **The pen advances by the font's advance width**, which is where the next
/// character starts; stepping by the inked box instead crowds every pair of
/// letters by a fraction that compounds across a word.
///
/// `spin` is the owning node's composed rotation: the run is laid out in the
/// node's unrotated frame, then each glyph's centre rides the node's world map
/// to where the turned text actually paints. [`rotate::Spin::flat`] leaves
/// everything exactly where the layout put it.
pub(crate) fn glyphs(
    scene: &mut Scene,
    atlas: &mut typeset::atlas::Atlas,
    run: &client::layout::TextRun,
    x: f32,
    y: f32,
    width: f32,
    fill: [f32; 4],
    spin: &crate::rotate::Spin,
) {
    let Some(font) = typeset::face_of(run.face) else {
        return;
    };
    let Ok(cmap) = font.cmap() else { return };
    // The baseline sits an ascent below the box's top, which is what makes a
    // line of text align with the box the layout gave it.
    let baseline = y + typeset::ascent(run.face, run.size);
    // Alignment positions the pen's start inside the box the layout gave the
    // node: the run's measured width against the box's. `text-left` is zero
    // offset and the absence.
    let measured =
        typeset::measure(&run.text, run.face, run.size).map_or(0.0, |extent| extent.width);
    let mut pen = x + match run.align {
        client::layout::TextAlign::Left => 0.0,
        client::layout::TextAlign::Center => ((width - measured) / 2.0).max(0.0),
        client::layout::TextAlign::Right => (width - measured).max(0.0),
    };
    for ch in run.text.chars() {
        let Some(gid) = cmap.map_codepoint(ch as u32) else {
            continue;
        };
        if let Some(placed) = atlas.glyph(run.face, run.size, gid.0) {
            // The glyph's own centre is what turns about the node: the quad
            // rotates about itself in the shader, so moving its centre through
            // the node's map and giving it the node's angle is the whole
            // transform, with no matrix on the instance.
            let centre = spin.map.apply([
                pen + placed.left + placed.size[0] / 2.0,
                baseline - placed.top + placed.size[1] / 2.0,
            ]);
            scene.push(Node {
                rect: [
                    centre[0] - placed.size[0] / 2.0,
                    centre[1] - placed.size[1] / 2.0,
                    placed.size[0],
                    placed.size[1],
                ],
                radius: 0.0,
                angle: spin.angle,
                fill,
                border_width: 0.0,
                border: [0.0; 4],
                glyph: Some(placed.uv),
            });
        }
        pen += font.advance_width(gid, Some(run.size), &[]).unwrap_or(0.0);
    }
}

/// A selection handle's side, in canvas units.
///
/// Small enough to sit on the ring rather than swallow it, big enough to be a
/// pointer target. Figma's is 7 at 100%; this matches it.
pub(crate) const HANDLE: f32 = 7.0;

/// The eight handles around a selection.
///
/// **Centred on the corners, not inside them.** A handle drawn inside its
/// corner reads as a decoration sitting near the selection; one centred on the
/// corner reads as something you can take hold of, which is the whole point of
/// drawing it. They are scene nodes rather than chrome because they have to
/// move with the artwork at the artwork's zoom.
/// Which handle, as the two axes it moves.
///
/// **Named by what it does, not by where it is.** A `BottomRight` tells you
/// nothing about whether dragging it changes width, height or both; `(+1, +1)`
/// is the arithmetic the resize actually needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Grip {
    /// -1 moves the left edge, +1 the right, 0 neither.
    pub x: i8,
    /// -1 moves the top edge, +1 the bottom, 0 neither.
    pub y: i8,
}

/// The eight handles' centres, as offsets within the selection's box.
///
/// **One list, read by both the drawing and the hit test.** Two lists is how a
/// handle ends up drawn somewhere you cannot grab it, which looks like the
/// pointer missing rather than like two tables disagreeing.
fn grips(w: f32, h: f32) -> [(Grip, f32, f32); 8] {
    let (midx, midy) = (w / 2.0, h / 2.0);
    [
        (Grip { x: -1, y: -1 }, 0.0, 0.0),
        (Grip { x: 0, y: -1 }, midx, 0.0),
        (Grip { x: 1, y: -1 }, w, 0.0),
        (Grip { x: 1, y: 0 }, w, midy),
        (Grip { x: 1, y: 1 }, w, h),
        (Grip { x: 0, y: 1 }, midx, h),
        (Grip { x: -1, y: 1 }, 0.0, h),
        (Grip { x: -1, y: 0 }, 0.0, midy),
    ]
}

/// Which handle is under a point, if any.
///
/// **A larger target than the handle is drawn**, because a 7-point square is
/// smaller than most people can hit on the first try and a resize that needs
/// two attempts reads as a broken grab.
#[must_use]
pub(crate) fn grip_at(x: f32, y: f32, rect: (f32, f32, f32, f32), reach: f32) -> Option<Grip> {
    grips(rect.2, rect.3)
        .into_iter()
        .find(|(_, gx, gy)| {
            (x - (rect.0 + gx)).abs() <= reach && (y - (rect.1 + gy)).abs() <= reach
        })
        .map(|(grip, _, _)| grip)
}

fn handles(scene: &mut Scene, x: f32, y: f32, w: f32, h: f32) {
    let half = HANDLE / 2.0;
    for (_, gx, gy) in grips(w, h) {
        let (cx, cy) = (x + gx, y + gy);
        scene.push(Node {
            rect: [cx - half, cy - half, HANDLE, HANDLE],
            // Barely rounded: a square handle on a rounded ring looks like a
            // mistake, and a round one reads as a rotation grip.
            radius: 1.5,
            angle: 0.0,
            fill: HANDLE_FILL,
            border_width: 1.0,
            border: SELECTION_RING,
            glyph: None,
        });
    }
}

/// A handle's body. White in both modes, like the ring's companion in every
/// editor: it has to read against the artwork, which does not follow the app
/// theme (`0013-design-conventions.md`).
const HANDLE_FILL: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// The accent ring drawn around the selected node.
///
/// A literal because artwork does not follow the app theme, and this is drawn
/// into the artwork's own space. It is the editor's accent at both themes.
const SELECTION_RING: [f32; 4] = [0.145, 0.388, 0.922, 1.0];

/// The colour a snap guide is drawn in.
///
/// **Not the selection's blue.** A guide and a selection ring mean different
/// things, and at a hairline against artwork the eye needs the difference to
/// be a hue rather than a weight. Magenta is the convention every tool that
/// draws guides has settled on, for the same reason: almost nothing a person
/// designs is that colour.
const SNAP_GUIDE: [f32; 4] = [0.914, 0.118, 0.388, 1.0];

/// A width and height snapped to the edges around them, with the guides to
/// draw for whichever snapped.
///
/// **What snapping means in an auto-layout document.** D-033 gives a node no
/// free position, so there is nothing to snap a *move* to: the position is the
/// order. What a person is actually trying to line up is a *size* -- this card
/// as wide as that one, this panel filling its parent's content box -- so that
/// is what snaps. The candidates are the siblings' edges and the parent's own
/// content box, which are the only edges on screen that mean anything.
///
/// The tolerance arrives in canvas units, so the caller divides a screen
/// distance by the zoom: a snap that got harder to hit as you zoomed out would
/// be a snap nobody could rely on.
#[must_use]
pub(crate) fn snap_size(
    editor: &Editor,
    page: NodeId,
    active: Active,
    node: NodeId,
    size: (f32, f32),
    grip: Grip,
    tolerance: f32,
) -> Snapped {
    let (w, h) = size;
    let boxes = rects(editor, page, active);
    let Some(own) = boxes.iter().find(|rect| rect.node == node).copied() else {
        return Snapped::none(w, h);
    };
    let Some((parent, _)) = editor.document().placement(node) else {
        return Snapped::none(w, h);
    };

    // Every edge worth lining up with: each sibling's two, and the parent's
    // content box, which is where its padding ends.
    let mut vertical = Vec::new();
    let mut horizontal = Vec::new();
    if let Some(frame) = boxes.iter().find(|rect| rect.node == parent) {
        vertical.extend([frame.x, frame.x + frame.w]);
        horizontal.extend([frame.y, frame.y + frame.h]);
    }
    for sibling in editor.children(parent) {
        if sibling == node {
            continue;
        }
        if let Some(rect) = boxes.iter().find(|r| r.node == sibling) {
            vertical.extend([rect.x, rect.x + rect.w]);
            horizontal.extend([rect.y, rect.y + rect.h]);
        }
    }

    // The edge a resize moves is the trailing one: this shell writes `w` and
    // `h`, and auto layout decides where the node starts.
    let snap = |edge: f32, candidates: &[f32]| -> Option<f32> {
        candidates
            .iter()
            .copied()
            .filter(|candidate| (candidate - edge).abs() <= tolerance)
            .min_by(|a, b| {
                (a - edge)
                    .abs()
                    .partial_cmp(&(b - edge).abs())
                    .unwrap_or(core::cmp::Ordering::Equal)
            })
    };
    // **Only the axes the grip moves.** An edge handle changes one side, and
    // a guide for the side that is standing still is a line pointing at
    // something the drag is not doing.
    let right = (grip.x != 0).then(|| snap(own.x + w, &vertical)).flatten();
    let bottom = (grip.y != 0)
        .then(|| snap(own.y + h, &horizontal))
        .flatten();
    Snapped {
        w: right.map_or(w, |edge| (edge - own.x).max(1.0)),
        h: bottom.map_or(h, |edge| (edge - own.y).max(1.0)),
        guide_x: right,
        guide_y: bottom,
    }
}

/// What [`snap_size`] decided.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Snapped {
    pub w: f32,
    pub h: f32,
    /// Where to draw the vertical guide, in document space, when the width
    /// snapped.
    pub guide_x: Option<f32>,
    /// And the horizontal one, when the height did.
    pub guide_y: Option<f32>,
}

impl Snapped {
    const fn none(w: f32, h: f32) -> Self {
        Self {
            w,
            h,
            guide_x: None,
            guide_y: None,
        }
    }
}

/// How close an edge has to come, on screen, before it snaps.
pub(crate) const SNAP_REACH: f32 = 6.0;
