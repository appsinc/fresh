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

use canvas::{Blend, Node, Scene, Shadow};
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
pub(crate) use crate::hit::{drop_target, hit};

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

/// Whether a frame stacks its children down the screen rather than across it.
pub(crate) fn is_column(editor: &Editor, node: NodeId, active: Active, theme: &doc::Theme) -> bool {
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

/// A node's blend mode as the GPU enum, resolved like its fill.
///
/// The map between `client::paint::Blend` and `canvas::Blend` lives here
/// because it can live nowhere lower: `client` may not depend on `canvas`
/// and `canvas` knows no documents, so the flatten is where the two meet.
/// Both flattens use it: the canvas scene and the export.
#[must_use]
pub(crate) fn blend_of(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &doc::Theme,
) -> Blend {
    match client::paint::blend_with(editor, node, active, library, theme) {
        client::paint::Blend::Normal => Blend::Normal,
        client::paint::Blend::Multiply => Blend::Multiply,
        client::paint::Blend::Screen => Blend::Screen,
        client::paint::Blend::Plus => Blend::Plus,
    }
}

/// A node's image fill as the GPU struct, resolved like its fill.
///
/// The map between `client::image` and `canvas::images` lives here for the
/// same reason [`blend_of`]'s does: `client` may not depend on `canvas` and
/// `canvas` knows no documents, so the flatten is where the two meet. The
/// key is [`canvas::ImageKey::of`] the asset name, which is exactly what
/// `Renderer::upload_image` hashes on the other side of the seam.
#[must_use]
pub(crate) fn image_of(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &doc::Theme,
    opacity: f32,
) -> Option<canvas::ImageFill> {
    let fill = client::image::fill_with(editor, node, active, library, theme)?;
    Some(canvas::ImageFill {
        key: canvas::ImageKey::of(&fill.asset),
        fit: match fill.fit {
            client::image::Fit::Fill => canvas::Fit::Fill,
            client::image::Fit::Contain => canvas::Fit::Contain,
            client::image::Fit::Cover => canvas::Fit::Cover,
            client::image::Fit::None => canvas::Fit::None,
            client::image::Fit::ScaleDown => canvas::Fit::ScaleDown,
        },
        position: fill.position,
        tile: fill.tile,
        opacity,
    })
}

/// The overlap of two `[x0, y0, x1, y1]` rectangles. May come out empty
/// (max <= min), which callers treat as "clipped away" rather than drawing.
fn intersect(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ]
}

/// The seeded document as a canvas scene, in the mode in force.
///
/// The whole pipeline in one function: the document's class strings are
/// resolved against the mode, read as layout, solved by `rune-layout`, and the/// resolved against the mode, read as layout, solved by `rune-layout`, and the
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
    // What each node passes down to its *content*, in canvas space. Parents
    // come out of the solve before their children, so a child's answer is
    // always one lookup. The clip is the parent's content clip intersected
    // with its own box when it is `overflow-hidden` (`None` is unclipped);
    // the opacity is the product of every `opacity-*` from the page down.
    let mut inherited: std::collections::HashMap<NodeId, (Option<[f32; 4]>, f32)> =
        std::collections::HashMap::new();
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
    // drawn about once every ancestor has turned (`crate::rotate`). A
    // rotation mid-gesture rides in as the overlay's preview.
    let spins = crate::rotate::spins(editor, &solved, &library, &theme, overlay.spin);
    let solved = crate::stacking::stacked(editor, solved, active, &library, &theme);
    for rect in &solved {
        let mut spin = spins.get(&rect.node).copied().unwrap_or_else(|| {
            crate::rotate::Spin::flat([
                rect.x + INSET + rect.w / 2.0,
                rect.y + INSET + rect.h / 2.0,
            ])
        });
        let motion_pose = overlay
            .motion_time_ms
            .and_then(|t| client::vector_motion::evaluate_motion(editor, rect.node, t));
        let (mut node_w, mut node_h) = (rect.w, rect.h);
        if let Some(pose) = motion_pose {
            if let Some(w) = pose.width {
                node_w = w.max(1.0);
            }
            if let Some(h) = pose.height {
                node_h = h.max(1.0);
            }
            node_w = (node_w * pose.scale).max(1.0);
            node_h = (node_h * pose.scale).max(1.0);
            spin.centre[0] += pose.dx;
            spin.centre[1] += pose.dy;
            spin.angle += pose.rotation_deg.to_radians();
        }
        // What this node is cut to and dimmed by: whatever its parent hands
        // its content.
        let (clip, outer_alpha) = editor
            .document()
            .placement(rect.node)
            .and_then(|(parent, _)| inherited.get(&parent).copied())
            .unwrap_or((None, 1.0));
        let own = [
            rect.x + INSET,
            rect.y + INSET,
            rect.x + INSET + rect.w,
            rect.y + INSET + rect.h,
        ];
        let content_clip = if client::paint::clips_content_with(
            editor,
            rect.node,
            rect.active,
            &library,
            &theme,
        ) {
            Some(clip.map_or(own, |outer| intersect(outer, own)))
        } else {
            clip
        };
        // **Group opacity, approximated by multiplication.** The node's own
        // `opacity-*` multiplies into everything it draws and everything its
        // subtree draws, which is CSS's answer for a subtree whose children
        // do not overlap. Where they do overlap, CSS composites the group
        // offscreen once and fades the *result*, while this double-blends the
        // overlap. The exact answer needs offscreen compositing; until the
        // renderer has layers, this is the approximation the fast path ships.
        let mut alpha = outer_alpha
            * client::paint::opacity_with(editor, rect.node, rect.active, &library, &theme);
        if let Some(pose) = motion_pose
            && let Some(op) = pose.opacity
        {
            alpha *= op.clamp(0.0, 1.0);
        }
        inherited.insert(rect.node, (content_clip, alpha));
        // A node whose clip has no area is entirely cut away, and so is
        // everything under it: the shader's "no clip" encoding is the empty
        // word, so an empty rect must never reach it.
        if clip.is_some_and(|c| c[2] <= c[0] || c[3] <= c[1]) {
            continue;
        }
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
        let fill = client::paint::fill_with(editor, rect.node, rect.active, &library, &theme);
        // The node's gradient, resolved like its fill. It carries the
        // composed group opacity itself, because the layers composite at
        // full strength and the result fades once, in the shader; so a
        // gradient node's fill word stays unfaded too, being the layer
        // under the gradient rather than the finished colour.
        let gradient = crate::gradient::gradient_of(
            editor,
            rect.node,
            rect.active,
            &library,
            &theme,
            rect.w,
            rect.h,
            alpha,
        );
        // The node's image fill (0045's `bg-[url(assets/<name>)]`), resolved
        // like its gradient and carrying the same composed opacity for the
        // same reason. The flatten passes the asset's *key* only: the byte
        // upload rides the `HasView` image-asset seam in `canvas_host`, and
        // until those bytes arrive the renderer draws this node's plain
        // fill, which is the documented loading state. An svg node is the
        // same mechanism keyed to its raster (`crate::svg_raster`), and the
        // same loading state until the scan has rasterised it.
        let image =
            image_of(editor, rect.node, rect.active, &library, &theme, alpha).or_else(|| {
                crate::svg_raster::fill_of(editor, rect.node, rect.active, &library, &theme, alpha)
            });
        let shader = client::creative::read_shader(editor, rect.node).and_then(|spec| {
            let id = spec.preset_gpu_id();
            (id > 0).then(|| canvas::ShaderFill {
                preset_id: id,
                params: spec.pack_uniforms(),
            })
        });
        let photo_grade = image.as_ref().and_then(|_| {
            let g = client::creative::read_photo_grade(editor, rect.node);
            (!g.is_identity()).then(|| g.pack_uniforms())
        });
        // The node's own flips (`-scale-x-100` / `-scale-y-100`), per node:
        // a flip mirrors this node's content about its own centre and is
        // not composed down the tree the way rotation is.
        let flip = {
            let (x, y) =
                client::image::flips_with(editor, rect.node, rect.active, &library, &theme);
            [x, y]
        };
        // The node's own `mix-blend-*`, resolved like its fill. Deliberately
        // not inherited: CSS blends an element against what is beneath it,
        // and its children blend for themselves.
        let blend = blend_of(editor, rect.node, rect.active, &library, &theme);
        let mut radii =
            client::radius::radii_with(editor, rect.node, rect.active, &library, &theme);
        if let Some(pose) = motion_pose
            && let Some(r) = pose.radius
        {
            radii = [r.max(0.0); 4];
        }
        let vector_path = client::vector_motion::read_path(editor, rect.node);
        let node_rect = [
            spin.centre[0] - node_w / 2.0,
            spin.centre[1] - node_h / 2.0,
            node_w,
            node_h,
        ];
        // The node's drop shadows, as quads under it: emitted first so they
        // sit beneath the node and over everything painted earlier. Cut by
        // the same clip the node is, faded by the same group opacity.
        if vector_path.is_none() {
            crate::shadow_scene::drop_shadows(
                &mut scene,
                editor,
                rect.node,
                rect.active,
                &library,
                &theme,
                &spin,
                (node_w, node_h),
                radii,
                clip,
                alpha,
            );
        }
        if let Some(ref vpath) = vector_path {
            crate::vector_overlay::push_vector_meshes(
                &mut scene,
                editor,
                rect.node,
                vpath,
                [node_rect[0], node_rect[1]],
                fill,
                alpha,
                shader,
                stroke,
                clip,
            );
            if selected {
                scene.push(Node {
                    rect: node_rect,
                    angle: spin.angle,
                    fill: [0.0; 4],
                    border_widths: [1.5; 4],
                    border: SELECTION_RING,
                    clip,
                    ..Node::default()
                });
            }
        } else {
            scene.push(Node {
                rect: node_rect,
                radii,
                angle: spin.angle,
                fill: if gradient.is_some() || image.is_some() || shader.is_some() {
                    fill
                } else {
                    [fill[0], fill[1], fill[2], fill[3] * alpha]
                },
                gradient,
                border_widths: if selected {
                    [2.0; 4]
                } else if edge {
                    [1.0; 4]
                } else {
                    stroke.map_or([0.0; 4], |(_, widths)| widths)
                },
                border: if selected {
                    SELECTION_RING
                } else if edge {
                    chrome_line
                } else {
                    stroke.map_or(chrome_line, |(c, _)| [c[0], c[1], c[2], c[3] * alpha])
                },
                clip,
                glyph: None,
                blend,
                shadow: crate::shadow_scene::inner_of(
                    editor,
                    rect.node,
                    rect.active,
                    &library,
                    &theme,
                    alpha,
                ),
                stroke_style: if selected || edge || stroke.is_none() {
                    canvas::StrokeStyle::Solid
                } else {
                    match client::paint::stroke_style_with(
                        editor,
                        rect.node,
                        rect.active,
                        &library,
                        &theme,
                    ) {
                        client::paint::StrokeStyle::Solid => canvas::StrokeStyle::Solid,
                        client::paint::StrokeStyle::Dashed => canvas::StrokeStyle::Dashed,
                        client::paint::StrokeStyle::Dotted => canvas::StrokeStyle::Dotted,
                    }
                },
                blur: motion_pose
                    .and_then(|pose| pose.blur)
                    .filter(|b| *b > 0.01)
                    .or_else(|| {
                        client::blur::layer_with(editor, rect.node, rect.active, &library, &theme)
                    }),
                image,
                flip,
                backdrop_blur: client::blur::backdrop_with(
                    editor,
                    rect.node,
                    rect.active,
                    &library,
                    &theme,
                ),
                shader,
                photo_grade,
            });
        }
        if overlay.editing != Some(rect.node)
            && let Some(run) =
                client::layout::text_of(editor, rect.node, rect.active, &library, &theme)
        {
            let ink = client::paint::text_colour(editor, rect.node, rect.active, &library, &theme);
            let text_origin = [
                rect.x + INSET + motion_pose.map_or(0.0, |p| p.dx),
                rect.y + INSET + motion_pose.map_or(0.0, |p| p.dy),
            ];
            glyphs(
                &mut scene,
                atlas,
                &run,
                text_origin,
                [node_w, node_h],
                [ink[0], ink[1], ink[2], ink[3] * alpha],
                content_clip,
                &spin,
                blend,
            );
        }
        if selected && single && vector_path.is_none() {
            handles(&mut scene, &spin, node_w, node_h);
        }
    }
    if let Some((x, y, w, h)) = overlay.marquee {
        scene.push(Node {
            rect: [x, y, w, h],
            radii: [0.0; 4],
            angle: 0.0,
            // A wash rather than a fill: the marquee has to be visible over
            // artwork without hiding what it is about to catch.
            fill: [
                SELECTION_RING[0],
                SELECTION_RING[1],
                SELECTION_RING[2],
                0.12,
            ],
            gradient: None,
            border_widths: [1.0; 4],
            border: SELECTION_RING,
            clip: None,
            glyph: None,
            blend: Blend::Normal,
            shadow: Shadow::None,
            ..Node::default()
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
            radii: [h.min(w) / 2.0; 4],
            angle: 0.0,
            fill: SELECTION_RING,
            gradient: None,
            border_widths: [0.0; 4],
            border: SELECTION_RING,
            clip: None,
            glyph: None,
            blend: Blend::Normal,
            shadow: Shadow::None,
            ..Node::default()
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
    /// A rotation in progress: the node and the degrees it is being turned
    /// to, standing in for its class until the gesture writes it.
    pub spin: Option<(NodeId, f32)>,
    /// The text node being edited in place (D-18): its glyphs stay out of
    /// the scene so the overlay's field is the only copy on screen.
    pub editing: Option<NodeId>,
    /// Active Motion timeline playhead in milliseconds, when evaluating poses.
    pub motion_time_ms: Option<f32>,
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
        radii: [0.0; 4],
        angle: 0.0,
        fill: SNAP_GUIDE,
        gradient: None,
        border_widths: [0.0; 4],
        border: SNAP_GUIDE,
        clip: None,
        glyph: None,
        blend: Blend::Normal,
        shadow: Shadow::None,
        ..Node::default()
    }
}

/// Text became `glyph_scene.rs` at the 800-line cap; the name stays reachable
/// here so both flattens keep one import path.
pub(crate) use crate::glyph_scene::glyphs;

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
///
/// `angle` is the selection's composed rotation: the point is carried into the
/// box's unrotated frame first, so the zones sit exactly on the handles
/// [`handles`] draws, however the node is turned. The square test runs in that
/// local frame, which keeps the target the same shape the drawn handle has.
#[must_use]
pub(crate) fn grip_at(
    x: f32,
    y: f32,
    rect: (f32, f32, f32, f32),
    angle: f32,
    reach: f32,
) -> Option<Grip> {
    let centre = [rect.0 + rect.2 / 2.0, rect.1 + rect.3 / 2.0];
    let local = crate::rotate::Rigid::about(-angle, centre).apply([x, y]);
    grips(rect.2, rect.3)
        .into_iter()
        .find(|(_, gx, gy)| {
            (local[0] - (rect.0 + gx)).abs() <= reach && (local[1] - (rect.1 + gy)).abs() <= reach
        })
        .map(|(grip, _, _)| grip)
}

/// The eight handles, drawn turned with their node.
///
/// Each handle's centre is the grip offset carried through the selection's
/// rotation about the box's centre, and the little square itself tilts to the
/// same angle so it sits flush on the turned ring. [`grip_at`] undoes exactly
/// this rotation, which is what keeps the hit zones on the drawn handles.
fn handles(scene: &mut Scene, spin: &crate::rotate::Spin, w: f32, h: f32) {
    let half = HANDLE / 2.0;
    let turn = crate::rotate::Rigid::about(spin.angle, spin.centre);
    for (_, gx, gy) in grips(w, h) {
        let [cx, cy] = turn.apply([spin.centre[0] - w / 2.0 + gx, spin.centre[1] - h / 2.0 + gy]);
        scene.push(Node {
            rect: [cx - half, cy - half, HANDLE, HANDLE],
            // Barely rounded: a square handle on a rounded ring looks like a
            // mistake, and a round one reads as a rotation grip.
            radii: [1.5; 4],
            angle: spin.angle,
            fill: HANDLE_FILL,
            gradient: None,
            border_widths: [1.0; 4],
            border: SELECTION_RING,
            clip: None,
            glyph: None,
            blend: Blend::Normal,
            shadow: Shadow::None,
            ..Node::default()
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

/// A resize's snapping moved to `snap.rs` at the 800-line cap; the names stay
/// reachable here so geometry keeps one import path.
pub(crate) use crate::snap::{SNAP_REACH, snap_size};
