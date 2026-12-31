//! What the flatten paints beyond fill: corners, clips and opacity.
//!
//! Split from `canvas_tests.rs` at the 800-line cap. The seam these share is
//! that each drives a class string through `document_scene::scene` and reads
//! the GPU words that come out: resolution tested on its own in
//! `crates/client` proves the lookup, and only this proves the scene actually
//! carries it.

pub(super) use crate::live::fixture::empty_file;

/// Insert a child of `parent` carrying `class`, and return its id.
fn add(s: &mut crate::State, parent: crdt::NodeId, class: &str) -> crdt::NodeId {
    s.doc
        .run(client::Command::Insert {
            parent,
            place: client::Place::Last,
            props: vec![
                (client::tree::NAME.to_string(), "Box".to_owned()),
                (client::tree::TAG.to_string(), "div".to_owned()),
                (client::layout::CLASS.to_string(), class.to_owned()),
            ],
        })
        .expect("insert")
        .ops
        .iter()
        .find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("an insert produces an InsertNode")
}

/// The scene, and the node's instance words out of it.
fn scene_of(s: &mut crate::State) -> canvas::Scene {
    let mut atlas = typeset::atlas::Atlas::new();
    crate::document_scene::scene(
        &s.doc.editor,
        s.active_page().expect("a page"),
        s.active(),
        [0.0; 4],
        &mut atlas,
        crate::document_scene::Overlay::default(),
    )
}

fn node_of(scene: &canvas::Scene, s: &crate::State, node: crdt::NodeId) -> Option<canvas::Node> {
    let page = s.active_page().expect("a page");
    let rect = crate::document_scene::rects(&s.doc.editor, page, s.active())
        .into_iter()
        .find(|r| r.node == node)?;
    let at = [
        rect.x + crate::document_scene::INSET,
        rect.y + crate::document_scene::INSET,
        rect.w,
        rect.h,
    ];
    scene.nodes().iter().copied().find(|n| n.rect == at)
}

/// A `rounded-*` stack reaches the GPU instance as four resolved corners.
///
/// **Through the document's own theme**: `rounded-lg` is 8px because the
/// seeded `--radius-lg` says so, not because anything here knows Tailwind's
/// table. The corner class refines the side, the side refines the uniform.
#[test]
fn rounded_classes_reach_the_scene_as_per_corner_radii() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    // `rounded-md`, not `rounded-sm`: the parser applies Tailwind's v3 to v4
    // renames, and v3 `rounded-sm` is v4 `rounded-xs`, which would make this
    // a test of the rename table instead of the resolution.
    let node = add(
        &mut s,
        frame,
        "w-10 h-10 rounded-md rounded-b-lg rounded-br-[13px]",
    );

    let scene = scene_of(&mut s);
    let drawn = node_of(&scene, &s, node).expect("the node is drawn");
    assert_eq!(
        drawn.radii,
        [6.0, 6.0, 13.0, 8.0],
        "uniform md, bottom side lg, bottom-right corner arbitrary",
    );
}

/// A node with no `rounded-*` class draws square.
///
/// This replaced a hardcoded `radius: 4.0` on every node: a corner nobody
/// asked for was a design decision made for the user, which is the same rule
/// that keeps an unresolvable colour transparent.
#[test]
fn an_unrounded_node_draws_square() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let node = add(&mut s, frame, "w-10 h-10");

    let scene = scene_of(&mut s);
    let drawn = node_of(&scene, &s, node).expect("the node is drawn");
    assert_eq!(drawn.radii, [0.0; 4]);
}

/// An `overflow-hidden` parent cuts its children to its own box, and the clip
/// rides down the subtree intersecting as it goes.
#[test]
fn overflow_hidden_clips_children_and_nested_clips_intersect() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let parent = add(
        &mut s,
        frame,
        "flex flex-col w-[40px] h-[40px] overflow-hidden",
    );
    let inner = add(
        &mut s,
        parent,
        "flex flex-col w-[60px] h-[20px] overflow-hidden",
    );
    let grand = add(&mut s, inner, "w-[100px] h-[10px]");

    let scene = scene_of(&mut s);
    let page = s.active_page().expect("a page");
    let boxes = crate::document_scene::rects(&s.doc.editor, page, s.active());
    let at = |node| {
        let r = boxes.iter().find(|r| r.node == node).expect("solved");
        [
            r.x + crate::document_scene::INSET,
            r.y + crate::document_scene::INSET,
            r.x + crate::document_scene::INSET + r.w,
            r.y + crate::document_scene::INSET + r.h,
        ]
    };
    let parent_box = at(parent);

    assert_eq!(
        node_of(&scene, &s, parent).expect("drawn").clip,
        None,
        "the clipping node is not itself clipped",
    );
    assert_eq!(
        node_of(&scene, &s, inner).expect("drawn").clip,
        Some(parent_box),
        "a child is cut to its overflow-hidden parent's box",
    );
    // The grandchild's clip is the parent's box intersected with the inner
    // clipping node's own: full width of the parent, but only the inner box's
    // 20px of height.
    let inner_box = at(inner);
    assert_eq!(
        node_of(&scene, &s, grand).expect("drawn").clip,
        Some([parent_box[0], parent_box[1], parent_box[2], inner_box[3]]),
        "nested clips intersect",
    );
}

/// A subtree whose clip intersects away to nothing is not emitted at all.
///
/// The GPU encodes "no clip" as the all-zero word, so an empty rectangle must
/// never reach it: the flatten skips the node instead, which is also one less
/// instance per invisible node.
#[test]
fn a_subtree_clipped_to_nothing_is_skipped() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let outer = add(
        &mut s,
        frame,
        "flex flex-col w-[40px] h-[40px] overflow-hidden",
    );
    // The filler pushes the second child wholly below the outer box.
    add(&mut s, outer, "w-[40px] h-[40px]");
    let below = add(
        &mut s,
        outer,
        "flex flex-col w-[40px] h-[40px] overflow-hidden",
    );
    let hidden = add(&mut s, below, "w-[13px] h-[7px]");

    let scene = scene_of(&mut s);
    assert!(
        node_of(&scene, &s, below).is_some(),
        "the out-of-view child still draws; the GPU cuts it",
    );
    assert_eq!(
        node_of(&scene, &s, hidden),
        None,
        "its subtree's clip is empty, so nothing is emitted for it",
    );
}

/// Nested `opacity-*` classes multiply down the subtree, and the editor's own
/// chrome does not fade with them.
#[test]
fn nested_opacities_multiply_down_the_subtree() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let outer = add(
        &mut s,
        frame,
        "flex flex-col w-[100px] h-[100px] bg-ink opacity-50",
    );
    let inner = add(&mut s, outer, "w-[50px] h-[50px] bg-ink opacity-50");
    let plain = add(&mut s, inner, "w-[20px] h-[20px] bg-ink");

    let scene = scene_of(&mut s);
    let fill_alpha = |node| node_of(&scene, &s, node).expect("drawn").fill[3];
    assert_eq!(fill_alpha(outer), 0.5, "the node's own opacity");
    assert_eq!(
        fill_alpha(inner),
        0.25,
        "its parent's 0.5 times its own 0.5"
    );
    assert_eq!(
        fill_alpha(plain),
        0.25,
        "a child with no opacity class inherits the product unchanged",
    );
}

/// `opacity-100` is the identity, exactly like no class at all.
#[test]
fn opacity_100_is_identity() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let node = add(&mut s, frame, "w-[40px] h-[40px] bg-ink opacity-100");

    let scene = scene_of(&mut s);
    assert_eq!(node_of(&scene, &s, node).expect("drawn").fill[3], 1.0);
}

/// A `mix-blend-*` class reaches the scene as the node's blend, and only the
/// node's: siblings keep composing source-over.
#[test]
fn mix_blend_classes_reach_the_scene_as_blend_modes() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    // Distinct sizes, because `node_of` finds a node by its solved rect and
    // four identical siblings in an unlaid frame would all match the first.
    let multiplied = add(&mut s, frame, "w-[31px] h-10 bg-ink mix-blend-multiply");
    let screened = add(&mut s, frame, "w-[32px] h-10 bg-ink mix-blend-screen");
    let plussed = add(&mut s, frame, "w-[33px] h-10 bg-ink mix-blend-plus-lighter");
    let plain = add(&mut s, frame, "w-[34px] h-10 bg-ink");

    let scene = scene_of(&mut s);
    let blend_of = |node| node_of(&scene, &s, node).expect("drawn").blend;
    assert_eq!(blend_of(multiplied), canvas::Blend::Multiply);
    assert_eq!(blend_of(screened), canvas::Blend::Screen);
    assert_eq!(blend_of(plussed), canvas::Blend::Plus);
    assert_eq!(blend_of(plain), canvas::Blend::Normal);
    assert_eq!(
        blend_of(frame),
        canvas::Blend::Normal,
        "a blend does not leak to the parent",
    );
}

/// A mode the pass cannot render draws as normal, not as the nearest thing
/// that compiles: overlay needs a destination read the pipeline does not have.
#[test]
fn an_unrenderable_blend_mode_draws_as_normal() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let node = add(&mut s, frame, "w-10 h-10 bg-ink mix-blend-overlay");

    let scene = scene_of(&mut s);
    assert_eq!(
        node_of(&scene, &s, node).expect("drawn").blend,
        canvas::Blend::Normal,
    );
}

/// The selection ring stays at full alpha on a faded node: the ring is the
/// editor speaking, and chrome that fades with the artwork stops reading.
#[test]
fn the_selection_ring_does_not_fade_with_the_node() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let node = add(&mut s, frame, "w-[40px] h-[40px] bg-ink opacity-50");
    s.doc.editor.selection_mut().select(node);

    let scene = scene_of(&mut s);
    let drawn = node_of(&scene, &s, node).expect("drawn");
    assert_eq!(drawn.fill[3], 0.5, "the fill fades");
    assert_eq!(drawn.border[3], 1.0, "the ring does not");
}

/// A gradient class stack reaches the GPU node as resolved paint: kind,
/// angle, stops through the document's own theme, and the defaults CSS
/// fills in (from at 0%, to at 100%).
#[test]
fn a_gradient_reaches_the_scene_resolved() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let node = add(&mut s, frame, "w-10 h-10 bg-linear-to-r from-ink to-page");

    let scene = scene_of(&mut s);
    let drawn = node_of(&scene, &s, node).expect("drawn");
    let gradient = drawn.gradient.expect("a gradient");
    assert_eq!(
        gradient.kind,
        canvas::GradientKind::Linear {
            angle: 90.0_f32.to_radians()
        },
        "to-r is exactly a quarter turn",
    );
    assert_eq!(gradient.count, 2);
    assert_eq!(gradient.positions[0], 0.0);
    assert_eq!(gradient.positions[1], 1.0);
    // `--color-ink` is #18181B and `--color-page` #FFFFFF, from the seed.
    let ink = [
        0x18 as f32 / 255.0,
        0x18 as f32 / 255.0,
        0x1B as f32 / 255.0,
        1.0,
    ];
    assert_eq!(gradient.stops[0], ink);
    assert_eq!(gradient.stops[1], [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(gradient.blend, canvas::LayerBlend::Normal);
    assert_eq!(gradient.opacity, 1.0);
}

/// A corner gradient's angle comes from the solved box, not from a constant:
/// CSS aims `to top right` perpendicular to the neighbouring diagonal, which
/// is 45 degrees only in a square.
#[test]
fn a_corner_gradient_takes_its_angle_from_the_solved_box() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let node = add(
        &mut s,
        frame,
        "w-[200px] h-[100px] bg-linear-to-tr from-ink to-page",
    );

    let scene = scene_of(&mut s);
    let gradient = node_of(&scene, &s, node)
        .expect("drawn")
        .gradient
        .expect("a gradient");
    let canvas::GradientKind::Linear { angle } = gradient.kind else {
        panic!("a corner resolves to a linear angle");
    };
    let want = 100.0_f32.atan2(200.0);
    assert!(
        (angle - want).abs() < 1e-5,
        "a 200 by 100 box aims to-tr at {want} rad, got {angle}",
    );
}

/// A faded gradient node fades **once**: the opacity rides in the record and
/// the fill word stays unfaded, because the shader composites the layers at
/// full strength and fades the result, which is what CSS does.
#[test]
fn a_gradient_node_fades_once_through_the_record() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let node = add(
        &mut s,
        frame,
        "w-10 h-10 bg-ink bg-linear-to-r from-ink to-page opacity-50",
    );

    let scene = scene_of(&mut s);
    let drawn = node_of(&scene, &s, node).expect("drawn");
    assert_eq!(
        drawn.fill[3], 1.0,
        "the underlay stays full strength; the record fades the composite",
    );
    assert_eq!(drawn.gradient.expect("a gradient").opacity, 0.5);
}

/// `bg-blend-*` rides beside the gradient, resolved like it; and a radial
/// keeps no angle.
#[test]
fn bg_blend_rides_with_the_gradient() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let node = add(
        &mut s,
        frame,
        "w-10 h-10 bg-muted bg-radial from-ink to-page bg-blend-multiply",
    );

    let scene = scene_of(&mut s);
    let gradient = node_of(&scene, &s, node)
        .expect("drawn")
        .gradient
        .expect("a gradient");
    assert_eq!(gradient.kind, canvas::GradientKind::Radial);
    assert_eq!(gradient.blend, canvas::LayerBlend::Multiply);
}

/// No gradient classes, no record rows: the common case stays the plain
/// solid it always was, and the zero record keeps the shader on its old path.
#[test]
fn a_solid_node_carries_no_gradient() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let node = add(&mut s, frame, "w-10 h-10 bg-ink");

    let scene = scene_of(&mut s);
    assert_eq!(node_of(&scene, &s, node).expect("drawn").gradient, None);
}

/// The index of a node's own instance in the scene, by its solved rect.
fn index_of(scene: &canvas::Scene, s: &crate::State, node: crdt::NodeId) -> Option<usize> {
    let page = s.active_page().expect("a page");
    let rect = crate::document_scene::rects(&s.doc.editor, page, s.active())
        .into_iter()
        .find(|r| r.node == node)?;
    let at = [
        rect.x + crate::document_scene::INSET,
        rect.y + crate::document_scene::INSET,
        rect.w,
        rect.h,
    ];
    scene.nodes().iter().position(|n| n.rect == at)
}

/// A `shadow-*` class emits drop-shadow quads immediately before its node:
/// under the node, over everything painted earlier.
///
/// **Through the document's own theme**: `shadow-md` is Tailwind's two-layer
/// value because the seeded `--shadow-md` says so. CSS paints the first layer
/// on top, so the quad nearest the node is the list's first.
#[test]
fn a_shadow_class_emits_quads_under_the_node() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let node = add(&mut s, frame, "w-[40px] h-[40px] shadow-md");

    let scene = scene_of(&mut s);
    let at = index_of(&scene, &s, node).expect("the node is drawn");
    assert!(at >= 2, "two quads must precede the node");
    let nodes = scene.nodes();

    // The quad nearest the node is --shadow-md's first layer:
    // 0 4px 6px -1px rgb(0 0 0 / 0.1), so sigma 3 and pad 9.
    let first = nodes[at - 1];
    assert_eq!(
        first.shadow,
        canvas::Shadow::Quad {
            sigma: 3.0,
            pad: 9.0
        },
    );
    assert_eq!(first.fill, [0.0, 0.0, 0.0, 0.1]);
    // The node is 40 by 40; the quad is that offset 4 down, shrunk by the
    // minus-one spread, grown by the pad on every side.
    let own = nodes[at].rect;
    assert_eq!(first.rect[2], 40.0 - 2.0 + 18.0);
    assert_eq!(first.rect[0], own[0] + 1.0 - 9.0);
    assert_eq!(first.rect[1], own[1] + 4.0 + 1.0 - 9.0);

    // The second layer sits under the first: 0 2px 4px -2px, sigma 2, pad 6.
    let second = nodes[at - 2];
    assert_eq!(
        second.shadow,
        canvas::Shadow::Quad {
            sigma: 2.0,
            pad: 6.0
        },
    );

    // And the node itself casts no inner shadow and keeps zero rows.
    assert_eq!(nodes[at].shadow, canvas::Shadow::None);
}

/// An `inset-shadow-*` class rides the node's own record rather than a quad:
/// the inner shadow shades the node's own fragment.
#[test]
fn an_inset_shadow_rides_the_nodes_own_record() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let node = add(&mut s, frame, "w-[40px] h-[40px] inset-shadow-sm");

    let scene = scene_of(&mut s);
    let at = index_of(&scene, &s, node).expect("the node is drawn");
    // --inset-shadow-sm: inset 0 2px 4px rgb(0 0 0 / 0.05): sigma 2.
    assert_eq!(
        scene.nodes()[at].shadow,
        canvas::Shadow::Inner([
            canvas::InnerShadow {
                offset: [0.0, 2.0],
                sigma: 2.0,
                spread: 0.0,
                colour: [0.0, 0.0, 0.0, 0.05],
            },
            canvas::InnerShadow::NONE,
        ]),
    );
    // No quad was emitted for it: the thing before the node is the frame.
    assert_eq!(scene.nodes()[at - 1].shadow, canvas::Shadow::None);
}

/// A clipped node's shadow is clipped by the same ancestor rect: a shadow
/// leaking out of an overflow-hidden frame its node cannot leave would be
/// paint outside the box the designer closed.
#[test]
fn a_clipped_nodes_shadow_is_cut_by_the_same_rect() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let parent = add(
        &mut s,
        frame,
        "flex flex-col w-[80px] h-[80px] overflow-hidden",
    );
    let node = add(&mut s, parent, "w-[40px] h-[40px] shadow-2xl");

    let scene = scene_of(&mut s);
    let at = index_of(&scene, &s, node).expect("the node is drawn");
    let nodes = scene.nodes();
    let quad = nodes[at - 1];
    assert!(matches!(quad.shadow, canvas::Shadow::Quad { .. }));
    assert!(nodes[at].clip.is_some(), "the node is clipped");
    assert_eq!(quad.clip, nodes[at].clip, "and its shadow is cut the same");
}

/// The blur classes reach the scene **unhalved**: `filter: blur()`'s value
/// is already a standard deviation, where a box-shadow's radius is twice
/// one. Resolution has its own tests in `crates/client`; this proves the
/// flatten carries the number into the GPU model without the halving that
/// would be correct for every other blur in the file.
#[test]
fn blur_classes_reach_the_scene_unhalved() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let node = add(&mut s, frame, "w-[40px] h-[40px] blur-sm backdrop-blur-md");

    let scene = scene_of(&mut s);
    let drawn = node_of(&scene, &s, node).expect("drawn");
    assert_eq!(drawn.blur, Some(8.0), "--blur-sm is 8px, and sigma is 8");
    assert_eq!(drawn.backdrop_blur, Some(12.0));

    // And the draw list carries their jobs, backdrop first.
    let list = scene.draw_list();
    assert_eq!(list.blurs.len(), 2);
    assert!(list.blurs[0].backdrop);

    // A plain node carries neither, and no job.
    let plain = add(&mut s, frame, "w-[40px] h-[40px] bg-ink");
    let scene = scene_of(&mut s);
    let drawn = node_of(&scene, &s, plain).expect("drawn");
    assert_eq!((drawn.blur, drawn.backdrop_blur), (None, None));
}

/// The border style keywords reach the scene as the GPU's own enum, and
/// only on the document's stroke: a bare `border` stays solid.
#[test]
fn border_style_classes_reach_the_scene() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let dashed = add(&mut s, frame, "w-[40px] h-[40px] border border-dashed");
    let dotted = add(&mut s, frame, "w-[40px] h-[40px] border-2 border-dotted");
    let plain = add(&mut s, frame, "w-[40px] h-[40px] border");

    let scene = scene_of(&mut s);
    let node = node_of(&scene, &s, dashed).expect("drawn");
    assert_eq!(node.stroke_style, canvas::StrokeStyle::Dashed);
    assert_eq!(node.border_widths, [1.0; 4]);
    let node = node_of(&scene, &s, dotted).expect("drawn");
    assert_eq!(node.stroke_style, canvas::StrokeStyle::Dotted);
    let node = node_of(&scene, &s, plain).expect("drawn");
    assert_eq!(node.stroke_style, canvas::StrokeStyle::Solid);
}

/// The selection ring is the editor speaking and stays solid whatever the
/// node's own border style says: a dashed ring would read as the node's
/// stroke changing when it is selected.
#[test]
fn the_selection_ring_stays_solid_on_a_dashed_node() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let node = add(&mut s, frame, "w-[40px] h-[40px] border border-dashed");
    s.doc.editor.selection_mut().select(node);

    let scene = scene_of(&mut s);
    let drawn = node_of(&scene, &s, node).expect("drawn");
    assert_eq!(drawn.border_widths, [2.0; 4], "the ring's width");
    assert_eq!(drawn.stroke_style, canvas::StrokeStyle::Solid);
}

/// The image-fill classes reach the scene as one `ImageFill`: the asset
/// name hashed to the renderer's key, the fit and position resolved, the
/// tile flag, and the composed group opacity riding the record the way a
/// gradient's does. Resolution has its own tests in `crates/client`; this
/// proves the flatten carries it into the GPU model.
#[test]
fn image_fill_classes_reach_the_scene() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let node = add(
        &mut s,
        frame,
        "w-[40px] h-[40px] bg-[url(assets/logo.png)] object-cover \
         object-top-right bg-repeat opacity-50",
    );

    let scene = scene_of(&mut s);
    let drawn = node_of(&scene, &s, node).expect("drawn");
    let image = drawn.image.expect("an image fill");
    assert_eq!(image.key, canvas::ImageKey::of("logo.png"));
    assert_eq!(image.fit, canvas::Fit::Cover);
    assert_eq!(image.position, [1.0, 0.0]);
    assert!(image.tile);
    assert!(
        (image.opacity - 0.5).abs() < 1e-5,
        "the composed group opacity rides the record: {}",
        image.opacity,
    );

    // The draw list carries the ref the renderer resolves at upload.
    let list = scene.draw_list();
    assert!(
        list.images
            .iter()
            .any(|r| r.key == canvas::ImageKey::of("logo.png")),
        "the draw list names the key",
    );

    // A plain node carries none, and no ref.
    let plain = add(&mut s, frame, "w-[40px] h-[40px] bg-ink");
    let scene = scene_of(&mut s);
    let drawn = node_of(&scene, &s, plain).expect("drawn");
    assert_eq!(drawn.image, None);
}

/// The flip classes reach the scene as the two booleans, per axis, in both
/// serialisations the subset accepts.
#[test]
fn flip_classes_reach_the_scene() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("a frame");
    let x = add(&mut s, frame, "w-[40px] h-[40px] -scale-x-100");
    let y = add(&mut s, frame, "w-[40px] h-[40px] scale-y-[-1]");
    let plain = add(&mut s, frame, "w-[40px] h-[40px]");

    let scene = scene_of(&mut s);
    assert_eq!(node_of(&scene, &s, x).expect("drawn").flip, [true, false]);
    assert_eq!(node_of(&scene, &s, y).expect("drawn").flip, [false, true]);
    assert_eq!(
        node_of(&scene, &s, plain).expect("drawn").flip,
        [false, false]
    );
}
