//! D-18's editing loop, headless: begin, type, commit, cancel, remove.
//!
//! The keys land in the field the way the runtime would land them (the
//! focused input owns the keyboard); what these tests drive is everything
//! around that: the double-click, the per-frame sync that turns keystrokes
//! into ops, the click-away commit, and the empty-node removal.

use crate::State;
use crate::live::fixture::empty_file;

/// Where the seed's Logo text node sits, for a pointer test.
fn text_node_under_pointer(s: &mut State) -> crdt::NodeId {
    let page = s.active_page().expect("a page");
    let rows = crate::document_scene::rects(&s.doc.editor, page, s.active());
    let text = rows
        .iter()
        .find(|r| {
            s.doc
                .editor
                .document()
                .get(r.node, client::tree::TAG)
                .is_some_and(|tag| tag == doc::jsx::TEXT_TAG)
        })
        .expect("a text node in the seed");
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    let inset = crate::document_scene::INSET;
    s.pointer = Some((text.x + inset + text.w / 2.0, text.y + inset + text.h / 2.0));
    text.node
}

/// Double-click opens the editor on the node under the pointer, seeded
/// with the document's content, selected whole.
#[test]
fn a_double_click_begins_editing_the_text_under_it() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = text_node_under_pointer(&mut s);

    s.edit_text_under_pointer();
    assert_eq!(s.text_editing, Some(node));
    let content = s
        .doc
        .editor
        .document()
        .get(node, doc::jsx::node::key::TEXT)
        .unwrap_or_default();
    assert_eq!(s.text_field.text, content, "seeded with what is there");
    assert_eq!(
        (s.text_field.anchor, s.text_field.focus),
        (0, content.len()),
        "selected whole, so typing replaces",
    );
    assert_eq!(
        s.focus_field,
        Some("text-edit"),
        "the keyboard was asked for"
    );
}

/// Typing lands in the document as ops on the frame it happens, and undo
/// restores the content that stood before the edit run.
#[test]
fn keystrokes_become_content_ops_and_undo_restores() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = text_node_under_pointer(&mut s);
    s.edit_text_under_pointer();
    let before = s
        .doc
        .editor
        .document()
        .get(node, doc::jsx::node::key::TEXT)
        .unwrap_or_default()
        .to_owned();

    // The focused field owns the keyboard; this is what its edits leave.
    s.text_field.text = "Northwind".to_owned();
    assert!(s.sync_text_edit(), "a changed field writes");
    assert!(!s.sync_text_edit(), "an unchanged one does not");
    assert_eq!(
        s.doc.editor.document().get(node, doc::jsx::node::key::TEXT),
        Some("Northwind"),
    );

    s.end_text_edit();
    s.undo();
    assert_eq!(
        s.doc
            .editor
            .document()
            .get(node, doc::jsx::node::key::TEXT)
            .unwrap_or_default(),
        before,
        "one undo returns the content that stood",
    );
}

/// A click on the canvas away from the field commits and closes.
#[test]
fn a_click_away_commits_the_edit() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = text_node_under_pointer(&mut s);
    s.edit_text_under_pointer();
    s.text_field.text = "Committed".to_owned();

    s.pointer = Some((5.0, 5.0));
    s.press_canvas(&mut rune::Tx::default());
    assert_eq!(s.text_editing, None, "the press closed the editor");
    assert_eq!(
        s.doc.editor.document().get(node, doc::jsx::node::key::TEXT),
        Some("Committed"),
    );
}

/// A text node left empty is removed outright: an invisible zero-height
/// layer is a trap, not a layer.
#[test]
fn an_emptied_text_node_is_removed_on_commit() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = text_node_under_pointer(&mut s);
    s.edit_text_under_pointer();
    s.text_field.text = String::new();
    s.end_text_edit();
    assert!(
        s.doc.editor.document().placement(node).is_none(),
        "the empty node left the tree",
    );
    assert_eq!(
        s.doc.editor.selection().key(),
        None,
        "nothing selected after"
    );
}

/// The Text tool creates and starts typing in one gesture.
#[test]
fn the_text_tool_types_immediately() {
    let mut s = empty_file();
    s.insert_frame(400.0, 300.0);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    s.choose_tool(crate::tools::Tool::Text);
    s.pointer = Some((100.0, 100.0));
    s.press_canvas(&mut rune::Tx::default());

    let node = s.doc.editor.selection().key().expect("the new text node");
    assert_eq!(s.text_editing, Some(node), "the editor opened on creation");
    assert_eq!(
        (s.text_field.anchor == s.text_field.focus),
        s.text_field.text.is_empty(),
        "the placeholder is selected whole, so the first key replaces it",
    );
}
