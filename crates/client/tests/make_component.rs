//! Making a component out of a selection, and placing instances of it.
//!
//! D-26's library. The piece that did not exist was the *first* half: a
//! document could carry components and resolve instances of them, but nothing
//! could turn a subtree a designer had drawn into one.

use client::command::{Command, Place};
use client::editor::{Editor, ROOT};
use client::{component, tree};

fn editor() -> Editor {
    Editor::new(1)
}

fn insert(editor: &mut Editor, parent: crdt::NodeId, props: &[(&str, &str)]) -> crdt::NodeId {
    editor
        .run(Command::Insert {
            parent,
            place: Place::Last,
            props: props
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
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

/// A subtree becomes a component, and what stood there becomes an instance.
///
/// **The identity is kept on purpose.** The node a designer selected stays the
/// node they selected: its id, its place among its siblings and anything
/// referring to it all survive, which is what makes this undoable as one step
/// and what stops a comment pinned to it from being orphaned.
#[test]
fn a_subtree_becomes_a_component_and_an_instance() {
    let mut editor = editor();
    let card = insert(
        &mut editor,
        ROOT,
        &[
            (tree::TAG, "div"),
            (tree::NAME, "Card"),
            ("class", "flex flex-col gap-[8px] bg-page"),
        ],
    );
    insert(
        &mut editor,
        card,
        &[
            (tree::TAG, "#text"),
            ("text", "Hello"),
            ("class", "text-ink"),
        ],
    );

    let commands = component::create(&editor, card, "Card").expect("a name nobody has");
    for command in commands {
        editor.run(command).expect("the command applies");
    }

    // The definition is there, and it is parseable JSX.
    let library = component::library(&editor);
    let tree = library
        .get("Card")
        .expect("the component is in the library");
    assert_eq!(tree.name, "Card");
    assert_eq!(tree.root.children().len(), 1, "the text layer came with it",);

    // And the node that was selected is now an instance of it.
    assert_eq!(editor.document().get(card, tree::TAG), Some("Card"));
    assert_eq!(
        component::component_of(&editor, card, &library).map(|t| t.name.as_str()),
        Some("Card"),
        "the instance resolves to the component it was made from",
    );
}

/// The source carries the classes, so an instance paints like the thing it
/// was made from.
///
/// **The test that would have caught a printer that dropped attributes.** A
/// component whose source lost its classes resolves, draws nothing, and looks
/// like a layout bug rather than a serialisation one.
#[test]
fn the_source_carries_what_was_drawn() {
    let mut editor = editor();
    let card = insert(
        &mut editor,
        ROOT,
        &[
            (tree::TAG, "div"),
            (tree::NAME, "Card"),
            ("class", "flex flex-col gap-[8px] bg-page"),
        ],
    );
    let source = component::source_of(&editor, card, "Card");
    assert!(
        source.contains("flex flex-col gap-[8px] bg-page"),
        "{source}"
    );
    assert!(
        !source.contains("prop:name"),
        "a layer's name is not a component's: {source}",
    );
}

/// A name already in the library is refused.
#[test]
fn two_components_cannot_share_a_name() {
    let mut editor = editor();
    let first = insert(&mut editor, ROOT, &[(tree::TAG, "div"), (tree::NAME, "A")]);
    for command in component::create(&editor, first, "Card").expect("the first") {
        editor.run(command).expect("applies");
    }
    let second = insert(&mut editor, ROOT, &[(tree::TAG, "div"), (tree::NAME, "B")]);
    assert_eq!(
        component::create(&editor, second, "Card"),
        None,
        "an instance could not say which one it meant",
    );
    assert_eq!(component::create(&editor, second, ""), None);
}

/// Placing an instance puts a node that resolves to the component.
#[test]
fn an_instance_is_placed_and_resolves() {
    let mut editor = editor();
    let card = insert(
        &mut editor,
        ROOT,
        &[
            (tree::TAG, "div"),
            (tree::NAME, "Card"),
            ("class", "bg-page"),
        ],
    );
    for command in component::create(&editor, card, "Card").expect("a component") {
        editor.run(command).expect("applies");
    }

    let frame = insert(&mut editor, ROOT, &[(tree::TAG, "div")]);
    editor
        .run(component::place(frame, "Card"))
        .expect("the instance lands");

    let placed = *editor.children(frame).first().expect("an instance");
    let library = component::library(&editor);
    assert_eq!(
        component::component_of(&editor, placed, &library).map(|t| t.name.as_str()),
        Some("Card"),
    );
    assert_eq!(component::names(&editor), vec!["Card".to_owned()]);
}

/// The instance is a leaf: the subtree it was made from is the component's,
/// not the document's.
///
/// **Otherwise the card draws twice** — once from the children still under the
/// node and once from the definition it now resolves to — and the layer rail
/// lists the inside of a component, which is the one thing an instance exists
/// to not do.
#[test]
fn the_instance_keeps_no_children_of_its_own() {
    let mut editor = editor();
    let card = insert(
        &mut editor,
        ROOT,
        &[
            (tree::TAG, "div"),
            (tree::NAME, "Card"),
            ("class", "bg-page"),
        ],
    );
    let inner = insert(
        &mut editor,
        card,
        &[(tree::TAG, "#text"), ("text", "Hello")],
    );

    for command in component::create(&editor, card, "Card").expect("a component") {
        editor.run(command).expect("applies");
    }

    assert_eq!(
        editor.children(card),
        Vec::<crdt::NodeId>::new(),
        "the instance is a leaf",
    );
    assert!(!editor.is_live(inner), "and the original child is gone");
    // The component still carries it.
    let library = component::library(&editor);
    assert_eq!(
        library
            .get("Card")
            .expect("the component")
            .root
            .children()
            .len(),
        1,
    );
}
