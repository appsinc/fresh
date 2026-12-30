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
