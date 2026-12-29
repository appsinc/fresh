//! The components library in the shell: making one, placing one, detaching.
//!
//! D-26. The document could already carry components and resolve instances of
//! them; what did not exist was turning a subtree a designer had drawn into
//! one, and turning it back.

use super::*;

fn insert(s: &mut State, parent: crdt::NodeId, props: &[(&str, &str)]) -> crdt::NodeId {
    s.doc
        .run(client::Command::Insert {
            parent,
            place: client::Place::Last,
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

/// A card drawn by hand, inside a page.
fn card() -> (State, crdt::NodeId) {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(600.0, 400.0);
    let frame = s.doc.editor.selection().key().expect("the frame");
    let card = insert(
        &mut s,
        frame,
        &[
            (client::tree::TAG, "div"),
            (client::tree::NAME, "Card"),
            (client::layout::CLASS, "flex flex-col gap-[8px] bg-page"),
        ],
    );
    insert(
        &mut s,
        card,
        &[(client::tree::TAG, "#text"), ("text", "Hello")],
    );
    s.doc.editor.selection_mut().select(card);
    (s, card)
}

/// The selection becomes a component, and an instance of it stays in place.
#[test]
fn a_selection_becomes_a_component() {
    let (mut s, card) = card();
    s.make_component();

    assert_eq!(client::component::names(&s.doc.editor), vec!["Card"]);
    assert_eq!(
        s.doc.editor.document().get(card, client::tree::TAG),
        Some("Card")
    );
    assert_eq!(
        s.doc.editor.children(card),
        Vec::<crdt::NodeId>::new(),
        "an instance is a leaf",
    );
}

/// A name already taken gets a number rather than a refusal.
///
/// **A dialog in front of a decision nobody has changed their mind about** is
/// worse than a name with a 2 on it, which is renamed like any other.
#[test]
fn a_second_component_of_the_same_name_is_numbered() {
    let (mut s, _) = card();
    s.make_component();
    let frame = crate::document::page(&s.doc.editor)
        .map(|page| s.doc.editor.children(page)[0])
        .expect("the frame");
    let second = insert(
        &mut s,
        frame,
        &[(client::tree::TAG, "div"), (client::tree::NAME, "Card")],
    );
    s.doc.editor.selection_mut().select(second);
    s.make_component();

    let mut names = client::component::names(&s.doc.editor);
    names.sort();
    assert_eq!(names, vec!["Card".to_owned(), "Card 2".to_owned()]);
}

/// An instance placed from the library resolves to its component.
#[test]
fn an_instance_is_placed_into_the_page() {
    let (mut s, card) = card();
    s.make_component();
    let frame = s.parent_of(card).expect("the frame");

    s.doc.editor.selection_mut().select(frame);
    s.place_component("Card");

    let placed = s.doc.editor.selection().key().expect("the new instance");
    assert_eq!(s.parent_of(placed), Some(frame), "into what was selected");
    let library = client::component::library(&s.doc.editor);
    assert_eq!(
        client::component::component_of(&s.doc.editor, placed, &library).map(|t| t.name.as_str()),
        Some("Card"),
    );
}

/// Detaching gives the layers back.
///
/// **The escape hatch D-26 needs**: a designer who wants one card to differ in
/// a way no variant covers should be able to break the link rather than add an
/// axis nobody else will use.
#[test]
fn detaching_gives_the_layers_back() {
    let (mut s, card) = card();
    s.make_component();
    s.doc.editor.selection_mut().select(card);

    s.detach_selection();

    assert_eq!(
        s.doc.editor.document().get(card, client::tree::TAG),
        Some("div"),
        "it is a frame again, not an instance",
    );
    assert_eq!(
        s.doc.editor.children(card).len(),
        1,
        "and the text layer is a layer again",
    );
    let text = s.doc.editor.children(card)[0];
    assert_eq!(
        s.doc.editor.document().get(text, "text"),
        Some("Hello"),
        "with what it said",
    );
    assert_eq!(
        s.doc
            .editor
            .document()
            .get(card, client::layout::CLASS)
            .unwrap_or_default(),
        "flex flex-col gap-[8px] bg-page",
        "and the classes it was drawn with",
    );
}

/// Detaching something that is not an instance changes nothing.
#[test]
fn detaching_a_plain_frame_does_nothing() {
    let (mut s, card) = card();
    let before = s.doc.editor.children(card);
    s.detach_selection();
    assert_eq!(s.doc.editor.children(card), before);
    assert_eq!(
        s.doc.editor.document().get(card, client::tree::TAG),
        Some("div")
    );
}
