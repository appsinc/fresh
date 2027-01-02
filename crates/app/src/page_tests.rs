//! Pages in the shell: the list, the one being shown, and the migration.
//!
//! D-100 is normative. Everything here is about the level of the tree the rail
//! and the canvas are rooted at, which is the thing that was a single dimmed
//! row for as long as the editor has existed.

use super::*;

/// A document that arrives without a page gets one, with its layers inside.
///
/// **The migration is the part that has to be right.** A file whose layers
/// vanished because the model changed under it is the worst thing a design
/// tool can do.
#[test]
fn a_document_without_a_page_is_given_one() {
    // A raw document, not the seeded one: this is about the shape a file
    // written before D-100 arrives in.
    let mut s = State {
        doc: client::Live::new(
            client::Editor::new(1),
            crate::host::socket::doc_offline(),
            "offline",
        ),
        ..State::default()
    };
    // The old shape: layers directly under the root.
    let mut layer = |name: &str| {
        s.doc
            .run(client::Command::Insert {
                parent: client::ROOT,
                place: client::Place::Last,
                props: vec![
                    (client::tree::NAME.to_string(), name.to_owned()),
                    (client::tree::TAG.to_string(), "div".to_owned()),
                ],
            })
            .expect("a layer")
            .ops
            .iter()
            .find_map(|op| match op {
                crdt::Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .expect("an id")
    };
    let first = layer("Checkout page");
    let second = layer("Styleguide");
    assert_eq!(client::page::all(&s.doc.editor), Vec::<crdt::NodeId>::new());

    assert!(s.migrate_pages(), "there was something to do");
    let page = s.active_page().expect("a page");
    assert_eq!(
        s.doc.editor.children(page),
        vec![first, second],
        "both layers, in the order they were in",
    );
    assert!(!s.migrate_pages(), "and running it again does nothing");
}

/// The rail lists the document's pages, and lights the one being shown.
#[test]
fn the_rail_lists_the_pages_and_lights_the_open_one() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let first = s.active_page().expect("the seeded page");

    s.new_page();
    let second = s.active_page().expect("the new page");
    assert_ne!(first, second, "a new page, not the old one");

    let rows = s.page_rows();
    assert_eq!(rows.len(), 2, "both pages are listed");
    assert!(rows[1].active, "and the new one is the one being shown");
    assert_eq!(rows[1].name, "Page 2", "named by its position");

    s.choose_page(first);
    let rows = s.page_rows();
    assert!(rows[0].active && !rows[1].active, "the light moved");
}

/// The layer tree shows one page's layers, not every page's.
///
/// **The whole point of a page.** A tree rooted at the document would list
/// both pages' layers at once, which is what a layer panel is for exactly not
/// doing.
#[test]
fn the_layer_tree_shows_one_page() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let seeded = s.visible_rows().len();
    assert!(seeded > 0, "the seeded page has layers");

    s.new_page();
    assert_eq!(
        s.visible_rows().len(),
        0,
        "a new page is empty, and the old page's layers are not in it",
    );

    // And something drawn here lands in this page rather than the other.
    s.insert_frame(400.0, 300.0);
    assert_eq!(s.visible_rows().len(), 1);
    let page = s.active_page().expect("a page");
    assert_eq!(s.doc.editor.children(page).len(), 1);
}

/// Changing page drops the selection, because the inspector would otherwise
/// describe a node nobody can see.
#[test]
fn changing_page_clears_the_selection() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let first = s.active_page().expect("a page");
    assert!(s.doc.editor.selection().key().is_some(), "the seed selects");

    s.new_page();
    assert_eq!(s.doc.editor.selection().key(), None);

    s.doc.editor.selection_mut().clear();
    s.choose_page(first);
    assert_eq!(s.doc.editor.selection().key(), None);
}

/// A page is renamed where its name is, like a layer.
#[test]
fn a_page_is_renamed_in_place() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");

    s.begin_rename(page);
    s.rename_field.text = "Desktop".to_owned();
    s.commit_rename();

    assert_eq!(client::page::name_of(&s.doc.editor, page), "Desktop");
    assert_eq!(s.page_rows()[0].name, "Desktop");
}
