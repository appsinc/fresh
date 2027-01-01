//! The multi-node write: one command, one undo step, every node together.
//!
//! `Command::SetMany` exists so a multi-selection edit is a single gesture in
//! history. These tests pin the three facts the inspector leans on: the write
//! lands on every node, one undo restores every node, and a scrub across a
//! selection coalesces instead of stacking a step per notch.

use alloc::string::ToString;
use alloc::vec;

use crate::command::{Command, Place, Refusal, coalesces};
use crate::editor::{Editor, ROOT};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// An editor holding two sibling frames, their ids returned.
fn two_frames() -> (Editor, crdt::NodeId, crdt::NodeId) {
    let mut editor = Editor::new(1);
    let mut insert = |class: &str| {
        let applied = editor
            .run(Command::Insert {
                parent: ROOT,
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
    };
    let a = insert("flex gap-2");
    let b = insert("flex gap-8 p-4");
    editor.clear_history();
    (editor, a, b)
}

fn class_of(editor: &Editor, node: crdt::NodeId) -> &str {
    editor.document().get(node, "class").unwrap_or_default()
}

#[test]
fn a_set_many_lands_on_every_node() {
    let (mut editor, a, b) = two_frames();
    editor
        .run(Command::SetMany {
            sets: vec![
                (a, "class".to_string(), "flex gap-4".to_string()),
                (b, "class".to_string(), "flex gap-4 p-4".to_string()),
            ],
        })
        .expect("the batch applies");
    assert_eq!(class_of(&editor, a), "flex gap-4");
    assert_eq!(class_of(&editor, b), "flex gap-4 p-4", "b kept its padding");
}

#[test]
fn one_undo_restores_the_whole_batch() {
    let (mut editor, a, b) = two_frames();
    editor
        .run(Command::SetMany {
            sets: vec![
                (a, "class".to_string(), "flex gap-4".to_string()),
                (b, "class".to_string(), "flex gap-4 p-4".to_string()),
            ],
        })
        .expect("the batch applies");
    assert_eq!(editor.history().undo_depth(), 1, "one gesture, one step");

    editor.undo().expect("one undo");
    assert_eq!(class_of(&editor, a), "flex gap-2", "a came back");
    assert_eq!(class_of(&editor, b), "flex gap-8 p-4", "b came back too");

    // And redo replays both, because the batch is one entry both ways.
    editor.redo().expect("one redo");
    assert_eq!(class_of(&editor, a), "flex gap-4");
    assert_eq!(class_of(&editor, b), "flex gap-4 p-4");
}

#[test]
fn a_batch_scrub_coalesces_and_a_different_selection_does_not() {
    let (mut editor, a, b) = two_frames();
    let step = |value: &str| Command::SetMany {
        sets: vec![
            (a, "class".to_string(), value.to_string()),
            (b, "class".to_string(), value.to_string()),
        ],
    };
    assert!(coalesces(&step("gap-3"), &step("gap-4")));

    // A different node set is a different gesture.
    let elsewhere = Command::SetMany {
        sets: vec![(a, "class".to_string(), "gap-4".to_string())],
    };
    assert!(!coalesces(&step("gap-3"), &elsewhere));

    // And the editor folds a run into one step, like typing does.
    editor.run(step("flex gap-3")).expect("first notch");
    editor.run(step("flex gap-4")).expect("second notch");
    assert_eq!(editor.history().undo_depth(), 1, "a scrub is one step");
    editor.undo().expect("one undo");
    assert_eq!(class_of(&editor, a), "flex gap-2", "undo reaches the start");
}

#[test]
fn an_empty_batch_and_a_dead_node_both_refuse() {
    let (mut editor, a, _) = two_frames();
    assert_eq!(
        editor.run(Command::SetMany { sets: vec![] }),
        Err(Refusal::Empty),
    );
    editor
        .run(Command::Remove { nodes: vec![a] })
        .expect("the remove");
    let refused = editor.run(Command::SetMany {
        sets: vec![(a, "class".to_string(), "flex".to_string())],
    });
    assert_eq!(refused, Err(Refusal::NoSuchNode(a)), "all or nothing");
}

#[test]
fn change_all_writes_each_nodes_own_merge() {
    let (editor, a, b) = two_frames();
    // A spacing scale, so 16px serialises as its token and the merge
    // recognises `gap-2` as the same family it replaces.
    let theme = doc::theme::Theme::parse(
        r"
@theme {
  --spacing-2: 8px;
  --spacing-4: 16px;
  --spacing-8: 32px;
}
",
    );
    let command =
        crate::layout::change_all(&editor, &[a, b], crate::layout::Change::Gap(16.0), &theme);
    let Command::SetMany { sets } = &command else {
        panic!("change_all lowers to a batch");
    };
    assert_eq!(sets.len(), 2);
    assert!(sets[0].2.contains("gap-4"), "16px is gap-4: {}", sets[0].2);
    assert!(
        sets[1].2.contains("p-4") && sets[1].2.contains("gap-4"),
        "b keeps its own padding beside the shared gap: {}",
        sets[1].2,
    );
}
