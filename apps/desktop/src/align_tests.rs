//! Align and distribute: that each cell writes the right utility, on the right
//! node, for the parent's direction.

use crate::align::{Axis, Edge};

/// A page with a row in it, and a child selected inside the row.
fn row_fixture() -> (crate::State, crdt::NodeId) {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(600.0, 400.0);
    let frame = s.doc.editor.selection().key().expect("the frame");
    let row = insert(&mut s, frame, "flex flex-row w-[600px] h-[200px]");
    let child = insert(&mut s, row, "w-[100px] h-[100px] bg-ink");
    s.doc.editor.selection_mut().select(child);
    (s, row)
}

fn insert(s: &mut crate::State, parent: crdt::NodeId, class: &str) -> crdt::NodeId {
    s.doc
        .run(client::Command::Insert {
            parent,
            place: client::Place::Last,
            props: vec![
                (client::tree::TAG.to_string(), "div".to_owned()),
                (client::layout::CLASS.to_string(), class.to_owned()),
            ],
        })
        .expect("the insert lands")
        .ops
        .iter()
        .find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("a node id")
}

fn class_of(s: &crate::State, node: crdt::NodeId) -> String {
    s.doc
        .editor
        .document()
        .get(node, client::layout::CLASS)
        .unwrap_or_default()
        .to_owned()
}

/// In a row, horizontal is the main axis: left is `justify-start`.
///
/// **The whole difficulty of this control.** `items-start` is "left" in a
/// column and "top" in a row, so a cell that always wrote one of them would
/// align correctly in one direction and do something else in the other —
/// which reads as the button being broken rather than as a bug.
#[test]
fn in_a_row_horizontal_is_the_main_axis() {
    let (mut s, row) = row_fixture();

    s.align(Axis::Horizontal, Edge::Centre);
    assert!(
        class_of(&s, row).contains("justify-center"),
        "{}",
        class_of(&s, row)
    );

    s.align(Axis::Vertical, Edge::End);
    let class = class_of(&s, row);
    assert!(class.contains("items-end"), "{class}");
    assert!(
        class.contains("justify-center"),
        "and the other axis stayed: {class}"
    );
}

/// In a column they swap: left is `items-start`.
#[test]
fn in_a_column_horizontal_is_the_cross_axis() {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(600.0, 400.0);
    let frame = s.doc.editor.selection().key().expect("the frame");
    let column = insert(&mut s, frame, "flex flex-col w-[600px] h-[200px]");
    let child = insert(&mut s, column, "w-[100px] h-[100px] bg-ink");
    s.doc.editor.selection_mut().select(child);

    s.align(Axis::Horizontal, Edge::Start);
    assert!(
        class_of(&s, column).contains("items-start"),
        "{}",
        class_of(&s, column)
    );

    s.align(Axis::Vertical, Edge::Centre);
    assert!(
        class_of(&s, column).contains("justify-center"),
        "{}",
        class_of(&s, column)
    );
}

/// The edit lands on the parent, never on the node that was selected.
#[test]
fn the_edit_lands_on_the_parent() {
    let (mut s, row) = row_fixture();
    let child = s.doc.editor.selection().key().expect("a selection");
    let before = class_of(&s, child);

    s.align(Axis::Horizontal, Edge::End);

    assert_eq!(class_of(&s, child), before, "the child was not touched");
    assert!(class_of(&s, row).contains("justify-end"));
}

/// Distribute is `justify-between`, the only distribution auto layout has.
#[test]
fn distribute_spreads_the_parent() {
    let (mut s, row) = row_fixture();
    s.distribute();
    assert!(
        class_of(&s, row).contains("justify-between"),
        "{}",
        class_of(&s, row)
    );
}

/// With nothing selected, nothing is written.
#[test]
fn aligning_nothing_writes_nothing() {
    let (mut s, row) = row_fixture();
    s.doc.editor.selection_mut().clear();
    let before = class_of(&s, row);
    s.align(Axis::Horizontal, Edge::Centre);
    s.distribute();
    assert_eq!(class_of(&s, row), before);
}

/// One press is one undo step.
#[test]
fn an_alignment_is_one_undo() {
    let (mut s, row) = row_fixture();
    let before = class_of(&s, row);
    s.align(Axis::Horizontal, Edge::Centre);
    assert_ne!(class_of(&s, row), before);
    s.undo();
    assert_eq!(class_of(&s, row), before, "one press, one undo");
}

/// Three absolute boxes in a frame, hand-placed for the spacing tests:
/// A at (0, 10), B at (60, 30), C at (200, 20), each 50 by 50.
fn scattered() -> (crate::State, crdt::NodeId, crdt::NodeId, crdt::NodeId) {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(600.0, 400.0);
    let frame = s.doc.editor.selection().key().expect("the frame");
    let abs =
        |x: i32, y: i32| format!("absolute left-[{x}px] top-[{y}px] w-[50px] h-[50px] bg-ink");
    let a = insert(&mut s, frame, &abs(0, 10));
    let b = insert(&mut s, frame, &abs(60, 30));
    let c = insert(&mut s, frame, &abs(200, 20));
    s.doc.editor.selection_mut().set([a, b, c]);
    (s, a, b, c)
}

/// Tidy up: sorted along the dominant axis, gaps evened, cross axis
/// levelled to the first node. Hand-computed: span 250, sizes 150, free
/// 100, gap 50, so mains land at 0, 100, 200 and every top becomes 10.
#[test]
fn tidy_up_evens_the_spacing_and_levels_the_cross_axis() {
    let (mut s, a, b, c) = scattered();
    let depth = s.doc.editor.history().undo_depth();
    s.tidy_up();

    assert!(
        class_of(&s, a).contains("left-[0px]"),
        "{}",
        class_of(&s, a)
    );
    assert!(
        class_of(&s, a).contains("top-[10px]"),
        "{}",
        class_of(&s, a)
    );
    assert!(
        class_of(&s, b).contains("left-[100px]"),
        "{}",
        class_of(&s, b)
    );
    assert!(
        class_of(&s, b).contains("top-[10px]"),
        "levelled to a's top"
    );
    assert!(
        class_of(&s, c).contains("left-[200px]"),
        "{}",
        class_of(&s, c)
    );
    assert!(
        class_of(&s, c).contains("top-[10px]"),
        "{}",
        class_of(&s, c)
    );

    // One gesture, one step, and one undo puts all three back.
    assert_eq!(s.doc.editor.history().undo_depth(), depth + 1);
    s.undo();
    assert!(
        class_of(&s, b).contains("left-[60px]"),
        "{}",
        class_of(&s, b)
    );
    assert!(
        class_of(&s, b).contains("top-[30px]"),
        "{}",
        class_of(&s, b)
    );
}

/// Distribute horizontal spacing: first and last stay, the middle evens,
/// and every vertical position survives untouched.
#[test]
fn distribute_spacing_evens_the_gaps_and_keeps_the_cross_axis() {
    let (mut s, a, b, c) = scattered();
    s.distribute_spacing(true);

    assert!(
        class_of(&s, a).contains("left-[0px]"),
        "{}",
        class_of(&s, a)
    );
    assert!(class_of(&s, a).contains("top-[10px]"), "a never moved");
    assert!(
        class_of(&s, b).contains("left-[100px]"),
        "{}",
        class_of(&s, b)
    );
    assert!(
        class_of(&s, b).contains("top-[30px]"),
        "only the gap evened"
    );
    assert!(
        class_of(&s, c).contains("left-[200px]"),
        "the last stayed: {}",
        class_of(&s, c)
    );
    assert!(
        class_of(&s, c).contains("top-[20px]"),
        "{}",
        class_of(&s, c)
    );
}

/// Distribute vertical spacing: sorted by top (A 10, C 20, B 30), first
/// and last stay, the middle evens. Span 70, sizes 150... the boxes
/// overlap, so the gap is negative and the arithmetic still lands the
/// last box exactly where it started: tops 10, 20, 30.
#[test]
fn distribute_vertical_handles_overlapping_boxes() {
    let (mut s, a, b, c) = scattered();
    s.distribute_spacing(false);

    assert!(
        class_of(&s, a).contains("top-[10px]"),
        "{}",
        class_of(&s, a)
    );
    assert!(
        class_of(&s, c).contains("top-[20px]"),
        "{}",
        class_of(&s, c)
    );
    assert!(
        class_of(&s, b).contains("top-[30px]"),
        "{}",
        class_of(&s, b)
    );
    for (node, left) in [(a, "left-[0px]"), (b, "left-[60px]"), (c, "left-[200px]")] {
        assert!(class_of(&s, node).contains(left), "{}", class_of(&s, node));
    }
}

/// A selection the arrangements cannot apply to is left alone: flow
/// children have no position of their own, and half-moving a mixed
/// selection would be worse than refusing.
#[test]
fn tidy_refuses_flow_children_quietly() {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(600.0, 400.0);
    let frame = s.doc.editor.selection().key().expect("the frame");
    let a = insert(&mut s, frame, "w-[50px] h-[50px] bg-ink");
    let b = insert(&mut s, frame, "w-[50px] h-[50px] bg-ink");
    s.doc.editor.selection_mut().set([a, b]);
    let before_a = class_of(&s, a);
    let depth = s.doc.editor.history().undo_depth();

    s.tidy_up();
    s.distribute_spacing(true);
    assert_eq!(class_of(&s, a), before_a, "nothing moved");
    assert_eq!(s.doc.editor.history().undo_depth(), depth, "no empty step");
}
