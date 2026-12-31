//! The editing loop, end to end.
//!
//! One test per command, plus the two behaviours that are consequences of
//! decisions made elsewhere and are easy to get quietly wrong: presence-aware
//! undo, and what happens when a delete is undone.

use client::{Command, Editor, Place, ROOT, Refusal};
use crdt::{Op, Stamp};

// The same suite on every target the crate claims.
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

const ME: u32 = 1;
const SOMEBODY_ELSE: u32 = 2;

fn editor() -> Editor {
    Editor::new(ME)
}

/// Insert a node under `parent` and return its id.
fn insert(editor: &mut Editor, parent: u64, tag: &str) -> u64 {
    let applied = editor
        .run(Command::Insert {
            parent,
            place: Place::Last,
            props: vec![("tag".into(), tag.into())],
        })
        .expect("insert");
    applied
        .ops
        .iter()
        .find_map(|op| match op {
            Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("an insert op")
}

fn tag(editor: &Editor, node: u64) -> Option<String> {
    editor.document().get(node, "tag").map(ToString::to_string)
}

// --- commands ---------------------------------------------------------------

#[test]
fn inserting_puts_a_node_in_the_document() {
    let mut editor = editor();
    let node = insert(&mut editor, ROOT, "div");
    assert_eq!(tag(&editor, node).as_deref(), Some("div"));
    assert_eq!(editor.children(ROOT), [node]);
}

#[test]
fn setting_a_property_changes_it() {
    let mut editor = editor();
    let node = insert(&mut editor, ROOT, "div");
    editor
        .run(Command::Set {
            node,
            key: "class".into(),
            value: "flex".into(),
        })
        .expect("set");
    assert_eq!(editor.document().get(node, "class"), Some("flex"));
}

#[test]
fn removing_takes_the_node_and_its_children() {
    let mut editor = editor();
    let parent = insert(&mut editor, ROOT, "div");
    let child = insert(&mut editor, parent, "span");

    editor
        .run(Command::Remove {
            nodes: vec![parent],
        })
        .expect("remove");

    assert!(!editor.is_live(parent));
    // The child goes with it: `children` reads placements, and the parent's is
    // gone, so nothing roots the subtree any more.
    assert!(editor.children(ROOT).is_empty());
    assert!(!editor.children(parent).contains(&child));
}

#[test]
fn moving_reparents_without_changing_identity() {
    let mut editor = editor();
    let a = insert(&mut editor, ROOT, "a");
    let b = insert(&mut editor, ROOT, "b");
    let child = insert(&mut editor, a, "child");

    editor
        .run(Command::Move {
            node: child,
            parent: b,
            place: Place::Last,
        })
        .expect("move");

    assert_eq!(editor.children(b), [child], "same id, new parent");
    assert!(editor.children(a).is_empty());
}

#[test]
fn ordering_is_respected_and_renumbers_nothing() {
    let mut editor = editor();
    let a = insert(&mut editor, ROOT, "a");
    let c = insert(&mut editor, ROOT, "c");

    let applied = editor
        .run(Command::Insert {
            parent: ROOT,
            place: Place::After(a),
            props: vec![("tag".into(), "b".into())],
        })
        .expect("insert between");
    let b = applied
        .ops
        .iter()
        .find_map(|op| match op {
            Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .unwrap();

    assert_eq!(editor.children(ROOT), [a, b, c]);
}

// --- refusals ---------------------------------------------------------------

#[test]
fn a_command_on_a_missing_node_is_refused_and_changes_nothing() {
    let mut editor = editor();
    let before = editor.document().clone();

    let refusal = editor
        .run(Command::Set {
            node: 999,
            key: "class".into(),
            value: "flex".into(),
        })
        .expect_err("no such node");
    assert_eq!(refusal, Refusal::NoSuchNode(999));

    assert_eq!(&before, editor.document(), "a refusal must not mutate");
    assert!(!editor.history().can_undo(), "a refusal must not record");
}

#[test]
fn moving_a_node_into_itself_is_refused() {
    let mut editor = editor();
    let parent = insert(&mut editor, ROOT, "div");
    let child = insert(&mut editor, parent, "span");

    // Into itself.
    assert_eq!(
        editor.run(Command::Move {
            node: parent,
            parent,
            place: Place::Last
        }),
        Err(Refusal::WouldCycle(parent))
    );
    // And into its own descendant, which is the case that actually happens when
    // somebody drags a layer onto one of its children.
    assert_eq!(
        editor.run(Command::Move {
            node: parent,
            parent: child,
            place: Place::Last
        }),
        Err(Refusal::WouldCycle(parent))
    );
}

#[test]
fn placing_relative_to_a_stranger_is_refused() {
    let mut editor = editor();
    let parent = insert(&mut editor, ROOT, "div");
    assert_eq!(
        editor.run(Command::Insert {
            parent,
            place: Place::After(999),
            props: vec![]
        }),
        Err(Refusal::NotASibling(999))
    );
}

#[test]
fn removing_nothing_is_refused() {
    let mut editor = editor();
    assert_eq!(
        editor.run(Command::Remove { nodes: vec![] }),
        Err(Refusal::Empty)
    );
}

// --- undo and redo ----------------------------------------------------------

#[test]
fn undo_restores_the_value_from_before_the_gesture() {
    let mut editor = editor();
    let node = insert(&mut editor, ROOT, "div");
    editor
        .run(Command::Set {
            node,
            key: "class".into(),
            value: "flex".into(),
        })
        .expect("set");
    editor
        .run(Command::Set {
            node,
            key: "class".into(),
            value: "grid".into(),
        })
        .expect("set again");

    // Two sets on one key are one gesture — typing into the class field — so a
    // single undo covers the run and lands before it started. Undoing to the
    // middle of a gesture would mean the user pressing undo once and watching
    // half their typing survive.
    assert_eq!(editor.history().undo_depth(), 2, "insert, then the gesture");
    editor.undo().expect("undo");
    assert_eq!(
        editor.document().get(node, "class"),
        Some(""),
        "the key did not exist before the gesture"
    );
}

#[test]
fn a_property_that_never_existed_undoes_to_empty_rather_than_unset() {
    // A limitation worth stating rather than hiding: the op set is closed at
    // four (D-035) and none of them is "unset", so the honest inverse of a
    // first write is the empty string. Adding a fifth op is a decision, not a
    // convenience to take here.
    let mut editor = editor();
    let node = insert(&mut editor, ROOT, "div");
    editor
        .run(Command::Set {
            node,
            key: "class".into(),
            value: "flex".into(),
        })
        .expect("set");
    editor.undo().expect("undo");
    assert_eq!(editor.document().get(node, "class"), Some(""));
}

#[test]
fn separate_gestures_undo_separately() {
    let mut editor = editor();
    let node = insert(&mut editor, ROOT, "div");
    editor
        .run(Command::Set {
            node,
            key: "class".into(),
            value: "flex".into(),
        })
        .expect("set class");
    editor
        .run(Command::Set {
            node,
            key: "prop:name".into(),
            value: "Card".into(),
        })
        .expect("set name");

    // Different keys are different gestures and must not merge.
    editor.undo().expect("undo the name");
    assert_eq!(editor.document().get(node, "class"), Some("flex"));
    assert_eq!(editor.document().get(node, "prop:name"), Some(""));
}

#[test]
fn undo_of_an_insert_removes_it_and_redo_brings_it_back() {
    let mut editor = editor();
    let node = insert(&mut editor, ROOT, "div");

    editor.undo().expect("undo");
    assert!(!editor.is_live(node));
    assert!(editor.children(ROOT).is_empty());

    let applied = editor.redo().expect("redo");
    // Redo cannot reuse the id — the undo tombstoned it, permanently.
    let again = applied
        .ops
        .iter()
        .find_map(|op| match op {
            Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("a fresh insert");
    assert_ne!(again, node, "a tombstoned id cannot be reused");
    assert_eq!(editor.children(ROOT), [again]);
    assert_eq!(tag(&editor, again).as_deref(), Some("div"));
}

#[test]
fn undo_of_a_delete_re_creates_the_subtree_under_new_ids() {
    // The consequence of a permanent tombstone (D-035), stated as a test so it
    // cannot quietly stop being true.
    let mut editor = editor();
    let parent = insert(&mut editor, ROOT, "div");
    let child = insert(&mut editor, parent, "span");
    editor
        .run(Command::Set {
            node: child,
            key: "class".into(),
            value: "text-ui".into(),
        })
        .expect("set");

    editor
        .run(Command::Remove {
            nodes: vec![parent],
        })
        .expect("remove");

    let applied = editor.undo().expect("undo the delete");

    // The shape is back.
    let roots = editor.children(ROOT);
    assert_eq!(roots.len(), 1, "the parent returned");
    let new_parent = roots[0];
    assert_eq!(tag(&editor, new_parent).as_deref(), Some("div"));

    let kids = editor.children(new_parent);
    assert_eq!(kids.len(), 1, "the child returned too");
    assert_eq!(
        editor.document().get(kids[0], "class"),
        Some("text-ui"),
        "and its properties"
    );

    // But the ids are new, and the mapping says so rather than leaving the
    // caller to discover it.
    assert_ne!(new_parent, parent);
    assert!(!editor.is_live(parent), "the old id stays a tombstone");
    assert!(
        applied
            .remap
            .iter()
            .any(|(old, new)| *old == parent && *new == new_parent),
        "the remap must report the new id: {:?}",
        applied.remap
    );
}

#[test]
fn selection_follows_a_node_re_created_by_undo() {
    let mut editor = editor();
    let node = insert(&mut editor, ROOT, "div");
    editor.selection_mut().select(node);

    editor
        .run(Command::Remove { nodes: vec![node] })
        .expect("remove");
    assert!(editor.selection().is_empty(), "a removed node is dropped");

    editor.undo().expect("undo");
    let live = editor.children(ROOT);
    assert_eq!(live.len(), 1);
    // Without the remap the shape returns and nothing is selected, which looks
    // like the undo half-worked.
    assert_eq!(
        editor.selection().nodes(),
        [live[0]],
        "selection must follow the re-created node"
    );
}

#[test]
fn redo_is_discarded_by_a_new_edit() {
    let mut editor = editor();
    let node = insert(&mut editor, ROOT, "div");
    editor
        .run(Command::Set {
            node,
            key: "class".into(),
            value: "flex".into(),
        })
        .expect("set");
    editor.undo().expect("undo");
    assert!(editor.history().can_redo());

    editor
        .run(Command::Set {
            node,
            key: "prop:name".into(),
            value: "Card".into(),
        })
        .expect("a new edit");
    assert!(
        !editor.history().can_redo(),
        "the forward path must be gone"
    );
}

#[test]
fn undo_with_nothing_to_undo_is_none() {
    let mut editor = editor();
    assert!(editor.undo().is_none());
    assert!(editor.redo().is_none());
}

// --- presence-aware undo ----------------------------------------------------

#[test]
fn another_actors_op_is_applied_and_never_undone_by_us() {
    // The guarantee from `0008-collaboration.md`, and the reason `receive` does
    // not record: undo must affect *your* edits.
    let mut editor = editor();
    let mine = insert(&mut editor, ROOT, "mine");

    let theirs: u64 = (1 << 32) | u64::from(SOMEBODY_ELSE);
    editor.receive(&[
        Op::InsertNode {
            node: theirs,
            parent: ROOT,
            index: crdt::FracIndex::middle(),
            stamp: Stamp::new(100, SOMEBODY_ELSE),
        },
        Op::SetProperty {
            node: theirs,
            key: "tag".into(),
            value: "theirs".into(),
            stamp: Stamp::new(101, SOMEBODY_ELSE),
        },
    ]);
    assert_eq!(tag(&editor, theirs).as_deref(), Some("theirs"));

    // One undo available — ours. Theirs was never on the stack.
    assert_eq!(editor.history().undo_depth(), 1);
    editor.undo().expect("undo mine");

    assert!(!editor.is_live(mine), "my insert was undone");
    assert!(editor.is_live(theirs), "their node must be untouched");
    assert!(!editor.history().can_undo(), "nothing of theirs to undo");
}

#[test]
fn receiving_keeps_our_clock_ahead() {
    // Our next edit has to sort after anything we have seen, or it loses a
    // last-writer-wins race it should win.
    let mut editor = editor();
    let node = insert(&mut editor, ROOT, "div");

    editor.receive(&[Op::SetProperty {
        node,
        key: "class".into(),
        value: "theirs".into(),
        stamp: Stamp::new(1_000, SOMEBODY_ELSE),
    }]);
    assert_eq!(editor.document().get(node, "class"), Some("theirs"));

    editor
        .run(Command::Set {
            node,
            key: "class".into(),
            value: "mine".into(),
        })
        .expect("set after theirs");
    assert_eq!(
        editor.document().get(node, "class"),
        Some("mine"),
        "our later edit must win"
    );
}

#[test]
fn two_actors_cannot_mint_the_same_id() {
    // Ids carry the actor in their low bits, so a concurrent insert on two
    // machines cannot collide — which is what makes an insert safe offline.
    let mut mine = Editor::new(ME);
    let mut theirs = Editor::new(SOMEBODY_ELSE);
    let a = insert(&mut mine, ROOT, "a");
    let b = insert(&mut theirs, ROOT, "b");
    assert_ne!(a, b);
}

// --- the document is only reachable through commands ------------------------

#[test]
fn a_refused_command_leaves_history_untouched() {
    let mut editor = editor();
    insert(&mut editor, ROOT, "div");
    let depth = editor.history().undo_depth();

    let _ = editor.run(Command::Move {
        node: 999,
        parent: ROOT,
        place: Place::Last,
    });
    assert_eq!(editor.history().undo_depth(), depth);
}

#[test]
fn redo_restores_a_node_as_it_was_taken_not_as_it_was_created() {
    // Found by the property suite. Redo used to replay the ops that *first*
    // created the node, so anything written to it afterwards vanished — and
    // "afterwards" includes a collaborator's edit, which is their work
    // disappearing into our undo stack.
    let mut editor = editor();
    let node = insert(&mut editor, ROOT, "div");

    // Somebody else styles our node.
    editor.receive(&[Op::SetProperty {
        node,
        key: "class".into(),
        value: "theirs".into(),
        stamp: Stamp::new(5_000, SOMEBODY_ELSE),
    }]);

    // We undo our insert, which takes the node and their property with it...
    editor.undo().expect("undo the insert");
    assert!(!editor.is_live(node));

    // ...and redo has to bring back what was actually there.
    editor.redo().expect("redo");
    let live = editor.children(ROOT);
    assert_eq!(live.len(), 1);
    assert_eq!(
        editor.document().get(live[0], "class"),
        Some("theirs"),
        "redo dropped a property written after the insert"
    );
}

#[test]
fn redo_after_undoing_a_nested_insert_keeps_the_nesting() {
    // Also found by the property suite, on the minimal case `[Insert, Insert]`.
    // Undo re-creates under fresh ids, and every *other* history entry still
    // named the dead ones — so redo put the child back as a sibling.
    let mut editor = editor();
    let parent = insert(&mut editor, ROOT, "parent");
    let _child = insert(&mut editor, parent, "child");

    editor.undo().expect("undo the child");
    editor.undo().expect("undo the parent");
    editor.redo().expect("redo the parent");
    editor.redo().expect("redo the child");

    let roots = editor.children(ROOT);
    assert_eq!(roots.len(), 1, "one root, not two siblings");
    assert_eq!(
        editor.children(roots[0]).len(),
        1,
        "the child must be nested again"
    );
}

/// D-37: the selection as source is the printer's own output, bare.
#[test]
fn jsx_of_prints_the_subtree_byte_for_byte() {
    let mut editor = client::Editor::new(1);
    let frame = editor
        .run(client::Command::Insert {
            parent: client::ROOT,
            place: client::Place::Last,
            props: vec![
                ("tag".to_string(), "section".to_string()),
                ("class".to_string(), "flex flex-col gap-4".to_string()),
            ],
        })
        .expect("insert")
        .ops
        .iter()
        .find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("a node");

    let source = client::component::jsx_of(&editor, frame);
    assert_eq!(
        source, "<section className=\"flex flex-col gap-4\" />\n",
        "bare, double-quoted, self-closing: the printer's rules, not new ones",
    );
}

/// Two editors typing into the same text node converge whichever order
/// their ops arrive (D-010, D-035): content is a property write, so the
/// stamp decides, and both replicas decide the same way.
#[test]
fn concurrent_text_content_converges_both_ways() {
    let mut a = Editor::new(1);
    let seeded = a
        .run(Command::Insert {
            parent: ROOT,
            place: Place::Last,
            props: vec![
                ("tag".to_string(), doc::jsx::TEXT_TAG.to_string()),
                (doc::jsx::node::key::TEXT.to_string(), "Hello".to_string()),
            ],
        })
        .expect("insert");
    let seed_ops = seeded.ops.clone();
    let node = seed_ops
        .iter()
        .find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("a node");
    let mut b = Editor::new(2);
    b.receive(&seed_ops);

    let from_a = a
        .run(Command::Set {
            node,
            key: doc::jsx::node::key::TEXT.to_string(),
            value: "Hello from A".to_string(),
        })
        .expect("a's edit")
        .ops;
    let from_b = b
        .run(Command::Set {
            node,
            key: doc::jsx::node::key::TEXT.to_string(),
            value: "Hello from B".to_string(),
        })
        .expect("b's edit")
        .ops;

    a.receive(&from_b);
    b.receive(&from_a);
    assert_eq!(
        a.document().get(node, doc::jsx::node::key::TEXT),
        b.document().get(node, doc::jsx::node::key::TEXT),
        "both replicas read the same winner",
    );
}
