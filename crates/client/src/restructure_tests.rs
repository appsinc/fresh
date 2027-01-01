//! The compound command: one restructure, one history step, whole both ways.
//!
//! Convert to auto layout leans on every fact pinned here: the wrapper, the
//! moves into it, the reorders beside it and the class writes land together;
//! one undo removes all of it; one redo brings all of it back, including the
//! parts a naive redo loses (the class writes on nodes the undo never
//! removed).

use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use crate::command::{Command, NodeRef, Place, Refusal};
use crate::editor::{Editor, ROOT};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn insert(editor: &mut Editor, parent: crdt::NodeId, class: &str) -> crdt::NodeId {
    let applied = editor
        .run(Command::Insert {
            parent,
            place: Place::Last,
            props: vec![("class".to_string(), class.to_string())],
        })
        .expect("an insert");
    applied
        .ops
        .iter()
        .find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("an id")
}

/// A frame holding two absolute children, history cleared.
fn frame_of_two() -> (Editor, crdt::NodeId, crdt::NodeId, crdt::NodeId) {
    let mut editor = Editor::new(1);
    let frame = insert(&mut editor, ROOT, "w-[200px] h-[100px]");
    let a = insert(&mut editor, frame, "absolute left-[10px] top-[10px]");
    let b = insert(&mut editor, frame, "absolute left-[60px] top-[10px]");
    editor.clear_history();
    (editor, frame, a, b)
}

/// The restructure convert-to-auto-layout produces for the fixture: one
/// wrapper under the frame, both children into it, flex classes written.
fn convert(frame: crdt::NodeId, a: crdt::NodeId, b: crdt::NodeId) -> Command {
    Command::Restructure {
        inserts: vec![(
            frame,
            vec![
                ("prop:name".to_string(), "Row".to_string()),
                ("tag".to_string(), "div".to_string()),
                ("class".to_string(), "flex flex-row gap-[10px]".to_string()),
            ],
        )],
        moves: vec![
            (NodeRef::Existing(a), NodeRef::Inserted(0)),
            (NodeRef::Existing(b), NodeRef::Inserted(0)),
        ],
        sets: vec![
            (
                frame,
                "class".to_string(),
                "w-[200px] h-[100px] flex".to_string(),
            ),
            (a, "class".to_string(), "".to_string()),
            (b, "class".to_string(), "".to_string()),
        ],
    }
}

fn wrapper_of(editor: &Editor, frame: crdt::NodeId) -> crdt::NodeId {
    *editor
        .children(frame)
        .first()
        .expect("the frame holds the wrapper")
}

#[test]
fn a_restructure_applies_whole() {
    let (mut editor, frame, a, b) = frame_of_two();
    editor.run(convert(frame, a, b)).expect("the batch applies");

    let wrapper = wrapper_of(&editor, frame);
    assert_eq!(editor.children(frame), vec![wrapper]);
    assert_eq!(editor.children(wrapper), vec![a, b], "both moved, in order");
    assert_eq!(
        editor.document().get(wrapper, "class"),
        Some("flex flex-row gap-[10px]"),
    );
    assert_eq!(
        editor.document().get(frame, "class"),
        Some("w-[200px] h-[100px] flex"),
    );
    assert_eq!(editor.history().undo_depth(), 1, "one gesture, one step");
}

#[test]
fn one_undo_leaves_no_trace() {
    let (mut editor, frame, a, b) = frame_of_two();
    editor.run(convert(frame, a, b)).expect("the batch applies");
    editor.undo().expect("one undo");

    assert_eq!(
        editor.children(frame),
        vec![a, b],
        "children back, in order"
    );
    assert_eq!(
        editor.document().get(a, "class"),
        Some("absolute left-[10px] top-[10px]"),
        "the class write came back with the move",
    );
    assert_eq!(
        editor.document().get(frame, "class"),
        Some("w-[200px] h-[100px]"),
    );
}

#[test]
fn redo_restores_the_wrapper_and_the_class_writes() {
    let (mut editor, frame, a, b) = frame_of_two();
    editor.run(convert(frame, a, b)).expect("the batch applies");
    editor.undo().expect("one undo");
    editor.redo().expect("one redo");

    // The wrapper is back under a fresh id (a tombstone is permanent), with
    // both children inside it.
    let wrapper = wrapper_of(&editor, frame);
    assert_eq!(editor.children(frame), vec![wrapper]);
    assert_eq!(editor.children(wrapper), vec![a, b]);
    assert_eq!(
        editor.document().get(wrapper, "class"),
        Some("flex flex-row gap-[10px]"),
    );
    // The part a naive redo loses: the frame was never removed, so its class
    // write is not in the capture and must be replayed.
    assert_eq!(
        editor.document().get(frame, "class"),
        Some("w-[200px] h-[100px] flex"),
        "the class write on the surviving frame redid too",
    );

    // And the cycle keeps working: undo it all again.
    editor.undo().expect("a second undo");
    assert_eq!(editor.children(frame), vec![a, b]);
    assert_eq!(
        editor.document().get(frame, "class"),
        Some("w-[200px] h-[100px]"),
    );
}

#[test]
fn reorders_beside_the_wrapper_land_and_undo() {
    // Three children; the restructure wraps the first two and reorders the
    // third in front by moving wrapper then c: final order [c, wrapper].
    let (mut editor, frame, a, b) = frame_of_two();
    let c = insert(&mut editor, frame, "absolute left-[110px] top-[10px]");
    editor.clear_history();

    editor
        .run(Command::Restructure {
            inserts: vec![(frame, vec![("tag".to_string(), "div".to_string())])],
            moves: vec![
                (NodeRef::Existing(a), NodeRef::Inserted(0)),
                (NodeRef::Existing(b), NodeRef::Inserted(0)),
                (NodeRef::Existing(c), NodeRef::Existing(frame)),
                (NodeRef::Inserted(0), NodeRef::Existing(frame)),
            ],
            sets: Vec::new(),
        })
        .expect("the batch applies");
    let children = editor.children(frame);
    assert_eq!(children.len(), 2);
    assert_eq!(children[0], c, "c reordered in front");
    assert_eq!(editor.children(children[1]), vec![a, b]);

    editor.undo().expect("one undo");
    assert_eq!(editor.children(frame), vec![a, b, c], "original order");
}

#[test]
fn an_empty_restructure_refuses() {
    let (mut editor, ..) = frame_of_two();
    assert_eq!(
        editor.run(Command::Restructure {
            inserts: Vec::new(),
            moves: Vec::new(),
            sets: Vec::new(),
        }),
        Err(Refusal::Empty),
    );
}

#[test]
fn moving_one_node_twice_refuses() {
    let (mut editor, frame, a, _) = frame_of_two();
    assert_eq!(
        editor.run(Command::Restructure {
            inserts: vec![(frame, vec![("tag".to_string(), "div".to_string())])],
            moves: vec![
                (NodeRef::Existing(a), NodeRef::Inserted(0)),
                (NodeRef::Existing(a), NodeRef::Existing(frame)),
            ],
            sets: Vec::new(),
        }),
        Err(Refusal::MovedTwice(a)),
    );
}

#[test]
fn moving_a_frame_into_its_own_wrapper_refuses() {
    // The wrapper's parent is the frame, so the frame moving into it would
    // be a cycle through a node that does not exist yet. The shadow sees it.
    let (mut editor, frame, ..) = frame_of_two();
    assert_eq!(
        editor.run(Command::Restructure {
            inserts: vec![(frame, vec![("tag".to_string(), "div".to_string())])],
            moves: vec![(NodeRef::Existing(frame), NodeRef::Inserted(0))],
            sets: Vec::new(),
        }),
        Err(Refusal::WouldCycle(frame)),
    );
}

#[test]
fn a_reference_past_the_inserts_refuses_and_applies_nothing() {
    let (mut editor, frame, a, b) = frame_of_two();
    let before = editor.children(frame);
    assert!(
        editor
            .run(Command::Restructure {
                inserts: Vec::new(),
                moves: vec![(NodeRef::Existing(a), NodeRef::Inserted(3))],
                sets: vec![(b, "class".to_string(), "flex".to_string())],
            })
            .is_err(),
    );
    assert_eq!(editor.children(frame), before, "nothing applied");
    assert_eq!(editor.history().undo_depth(), 0, "nothing recorded");
}

#[test]
fn redo_after_banded_undo_preserves_collaborator_edits_on_moved_children() {
    let (mut editor, frame, a, b) = frame_of_two();
    editor.run(convert(frame, a, b)).expect("the batch applies");
    editor.undo().expect("one undo");

    // While the conversion is undone, a collaborator edits a child that had
    // been moved out of the wrapper before the wrapper was removed.
    let collaborator = crdt::Stamp::new(5_000, 2);
    editor.receive(&[crdt::Op::SetProperty {
        node: a,
        key: "prop:name".to_string(),
        value: "Collaborator chip".to_string(),
        stamp: collaborator,
    }]);

    let applied = editor.redo().expect("one redo");
    // No spurious InsertNode or stale SetProperty ops for the live children.
    assert!(
        !applied.ops.iter().any(|op| matches!(
            op,
            crdt::Op::InsertNode { node, .. } if *node == a || *node == b
        )),
        "redo must not re-insert live moved children",
    );
    assert_eq!(
        editor.document().get(a, "prop:name"),
        Some("Collaborator chip"),
        "collaborator edit on moved child survived redo",
    );
    let wrapper = wrapper_of(&editor, frame);
    assert_eq!(editor.children(wrapper), vec![a, b]);
}
