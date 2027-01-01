#![cfg(not(target_arch = "wasm32"))]
//! The properties the editing loop has to hold for any sequence of edits, not
//! only the ones somebody thought to write down.
//!
//! **Native only, deliberately** — `proptest` forks and writes a persistence
//! file, neither of which exists on `wasm32`. What is missing there is the
//! generator, not coverage: `tests/editing.rs` runs the same code on both.

use client::{Command, Editor, Place, ROOT};
use crdt::{Document, NodeId, Op, Stamp};
use proptest::prelude::*;

const ME: u32 = 1;
const THEM: u32 = 2;

/// One generated edit, before it knows which nodes exist.
#[derive(Debug, Clone)]
enum Step {
    Insert,
    SetClass(usize, &'static str),
    SetName(usize, &'static str),
    Remove(usize),
    MoveInto(usize, usize),
    Undo,
    Redo,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => Just(Step::Insert),
        3 => (0usize..8, prop::sample::select(&["flex", "grid", "p-4"][..]))
            .prop_map(|(n, c)| Step::SetClass(n, c)),
        2 => (0usize..8, prop::sample::select(&["Card", "Row", "Header"][..]))
            .prop_map(|(n, c)| Step::SetName(n, c)),
        1 => (0usize..8).prop_map(Step::Remove),
        2 => (0usize..8, 0usize..8).prop_map(|(a, b)| Step::MoveInto(a, b)),
        2 => Just(Step::Undo),
        1 => Just(Step::Redo),
    ]
}

/// Run a generated sequence against an editor. Refusals are expected and
/// ignored — the generator does not know which nodes exist.
fn run(editor: &mut Editor, steps: &[Step]) {
    for step in steps {
        let live: Vec<NodeId> = editor.document().nodes().into_iter().collect();
        let pick = |i: usize| live.get(i % live.len().max(1)).copied();
        match step {
            Step::Insert => {
                let parent = pick(0).unwrap_or(ROOT);
                let _ = editor.run(Command::Insert {
                    parent,
                    place: Place::Last,
                    props: vec![("tag".into(), "div".into())],
                });
            }
            Step::SetClass(n, value) => {
                if let Some(node) = pick(*n) {
                    let _ = editor.run(Command::Set {
                        node,
                        key: "class".into(),
                        value: (*value).into(),
                    });
                }
            }
            Step::SetName(n, value) => {
                if let Some(node) = pick(*n) {
                    let _ = editor.run(Command::Set {
                        node,
                        key: "prop:name".into(),
                        value: (*value).into(),
                    });
                }
            }
            Step::Remove(n) => {
                if let Some(node) = pick(*n) {
                    let _ = editor.run(Command::Remove { nodes: vec![node] });
                }
            }
            Step::MoveInto(a, b) => {
                if let (Some(node), Some(parent)) = (pick(*a), pick(*b)) {
                    let _ = editor.run(Command::Move {
                        node,
                        parent,
                        place: Place::Last,
                    });
                }
            }
            Step::Undo => {
                editor.undo();
            }
            Step::Redo => {
                editor.redo();
            }
        }
    }
}

/// The document as something comparable that ignores node identity.
///
/// Undo cannot restore a removed node's id (D-035), so a shape comparison is
/// the only honest one: the same tree of tags and properties, whatever the ids
/// happen to be.
fn shape(document: &Document, node: NodeId) -> String {
    let mut out = String::new();
    let mut props = document.properties(node);
    props.sort();
    for (key, value) in props {
        out.push_str(&key);
        out.push('=');
        out.push_str(&value);
        out.push(';');
    }
    out.push('[');
    for child in document.children(node) {
        out.push_str(&shape(document, child));
        out.push(',');
    }
    out.push(']');
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(192))]

    /// Undo then redo returns the document to where it was.
    ///
    /// By *shape*, not by id: a redo after an undo of a delete re-creates under
    /// fresh ids, so demanding identical ids would be asserting the opposite of
    /// what D-035 decided.
    #[test]
    fn undo_then_redo_is_the_identity(steps in prop::collection::vec(step(), 0..24)) {
        let mut editor = Editor::new(ME);
        run(&mut editor, &steps);

        let before = shape(editor.document(), ROOT);
        let depth = editor.history().undo_depth();

        // Unwind everything, then wind back *exactly as far*. Redoing further
        // would replay steps that were already undone before the snapshot —
        // the generator emits `Undo` freely, so a pending redo is normal.
        let mut undone = 0;
        while editor.undo().is_some() {
            undone += 1;
            prop_assert!(undone <= depth + 1, "undo did not terminate");
        }
        for _ in 0..undone {
            prop_assert!(editor.redo().is_some(), "a step we undid would not redo");
        }

        prop_assert_eq!(
            shape(editor.document(), ROOT),
            before,
            "undo-all then redo-all changed the document"
        );
    }

    /// One undo immediately after one edit returns to the prior shape.
    #[test]
    fn one_undo_reverses_one_edit(steps in prop::collection::vec(step(), 0..16)) {
        let mut editor = Editor::new(ME);
        run(&mut editor, &steps);

        let before = shape(editor.document(), ROOT);
        let depth = editor.history().undo_depth();

        // One more edit, then undo it.
        let parent = editor.document().nodes().into_iter().next().unwrap_or(ROOT);
        if editor
            .run(Command::Insert {
                parent,
                place: Place::Last,
                props: vec![("tag".into(), "probe".into())],
            })
            .is_ok()
        {
            prop_assert_eq!(editor.history().undo_depth(), depth + 1);
            editor.undo().expect("the edit we just made");
            prop_assert_eq!(shape(editor.document(), ROOT), before);
        }
    }

    /// History never contains another actor's work.
    ///
    /// The generator interleaves received ops with our own edits; undoing
    /// everything we can must leave every received node standing.
    #[test]
    fn undo_never_touches_another_actors_nodes(steps in prop::collection::vec(step(), 0..20)) {
        let mut editor = Editor::new(ME);
        run(&mut editor, &steps);

        // Somebody else inserts three nodes at the root.
        let theirs: Vec<NodeId> = (1..=3).map(|i| (i << 32) | u64::from(THEM)).collect();
        let mut lamport = 10_000;
        for node in &theirs {
            lamport += 1;
            editor.receive(&[
                Op::InsertNode {
                    node: *node,
                    parent: ROOT,
                    index: crdt::FracIndex::middle(),
                    stamp: Stamp::new(lamport, THEM),
                },
                Op::SetProperty {
                    node: *node,
                    key: "tag".into(),
                    value: "theirs".into(),
                    stamp: Stamp::new(lamport + 1, THEM),
                },
            ]);
            lamport += 1;
        }

        // Undo everything we are able to.
        let mut guard = 0;
        while editor.undo().is_some() {
            guard += 1;
            prop_assert!(guard < 1_000, "undo did not terminate");
        }

        for node in &theirs {
            prop_assert!(
                editor.is_live(*node),
                "undoing our work removed node {} from actor {THEM}",
                node
            );
            prop_assert_eq!(editor.document().get(*node, "tag"), Some("theirs"));
        }
    }

    /// Selection never holds a node that is not in the document.
    ///
    /// A dangling id is how the inspector ends up reading properties off a
    /// tombstone and showing a blank panel nobody can explain.
    #[test]
    fn selection_is_always_live(steps in prop::collection::vec(step(), 0..24)) {
        let mut editor = Editor::new(ME);
        for step in &steps {
            run(&mut editor, core::slice::from_ref(step));
            // Select whatever exists, then keep editing.
            let live: Vec<NodeId> = editor.document().nodes().into_iter().collect();
            editor.selection_mut().set(live.iter().copied().take(3));

            for node in editor.selection().nodes() {
                prop_assert!(editor.is_live(*node), "selection holds a dead node {node}");
            }
        }
    }

    /// Every edit is reachable through a command, and every command either
    /// refuses or produces ops that the document accepts.
    #[test]
    fn a_command_either_refuses_or_changes_something(steps in prop::collection::vec(step(), 1..12)) {
        let mut editor = Editor::new(ME);
        run(&mut editor, &steps);

        let parent = editor.document().nodes().into_iter().next().unwrap_or(ROOT);
        match editor.run(Command::Insert {
            parent,
            place: Place::Last,
            props: vec![("tag".into(), "probe".into())],
        }) {
            Ok(applied) => {
                prop_assert!(!applied.ops.is_empty(), "an accepted command did nothing");
                // The ops it reported are the ops that landed.
                for op in &applied.ops {
                    if let Op::InsertNode { node, .. } = op {
                        prop_assert!(editor.is_live(*node));
                    }
                }
            }
            Err(_) => {
                // A refusal is fine; it must simply not have recorded anything,
                // which `tests/editing.rs` pins directly.
            }
        }
    }
}

/// A text node measures to the size of its text.
///
/// **This is what made the text tool look broken.** `measure_leaf` returned
/// zero for every leaf, so a `#text` node laid out at zero height and drew as
/// nothing: the tool put a row in the rail and nothing on the canvas.
#[test]
fn a_text_node_measures_to_its_text() {
    use client::layout::{CLASS, Space};
    use client::tree::{NAME, TAG};
    use client::{Command, Editor, Place, ROOT};

    let mut editor = Editor::new(1);
    let page = editor
        .run(Command::Insert {
            parent: ROOT,
            place: Place::Last,
            props: vec![
                (NAME.to_string(), "Page".to_owned()),
                (TAG.to_string(), "div".to_owned()),
                // **A row, so width is intrinsic.** In a column every child
                // stretches across the cross axis, so both texts would come
                // back the container's width and the measurement would be
                // invisible to the assertion rather than absent.
                (CLASS.to_string(), "flex flex-row items-start".to_owned()),
            ],
        })
        .expect("a page")
        .ops
        .iter()
        .find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("an insert makes a node");

    let mut add = |text: &str| {
        editor
            .run(Command::Insert {
                parent: page,
                place: Place::Last,
                props: vec![
                    (NAME.to_string(), "Text".to_owned()),
                    (TAG.to_string(), doc::jsx::node::TEXT_TAG.to_owned()),
                    (CLASS.to_string(), "text-base".to_owned()),
                    (doc::jsx::node::key::TEXT.to_string(), text.to_owned()),
                ],
            })
            .expect("a text node");
    };
    add("i");
    add("Order summary");

    let library = client::component::library(&editor);
    let theme = client::theme::of(&editor);
    let rects = client::layout::solve_with(
        &editor,
        page,
        Space::Fixed(800.0, 600.0),
        doc::resolve::Active::light(),
        &library,
        &theme,
    );
    let texts: Vec<&client::layout::Rect> = rects.iter().filter(|r| r.node != page).collect();
    assert_eq!(texts.len(), 2, "both text nodes are in the solve");
    assert!(
        texts.iter().all(|r| r.h > 1.0),
        "a line of text has a height: {texts:?}",
    );
    assert!(
        texts[1].w > texts[0].w * 5.0,
        "a sentence is wider than a letter: {} vs {}",
        texts[1].w,
        texts[0].w,
    );
}
